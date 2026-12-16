//! Tauri 没有提供的 Win32 能力。这是整个项目里唯一允许 `unsafe` 的地方。
//!
//! Tauri（tao）对已经创建的窗口调用 `show()` 时用的是 `SW_SHOW`，会激活窗口；
//! 用快捷键显示悬浮窗时，Windows 允许收到快捷键的程序抢前台，于是焦点会从游戏移走。
//! 这里改用 `SW_SHOWNOACTIVATE`。
//!
//! 鼠标穿透也不用 tao 的 `set_ignore_cursor_events`：它改窗口样式时会按 tao 自己记的可见状态
//! 重新显示或隐藏窗口，而悬浮窗是用上面的 `SW_SHOWNOACTIVATE` 显示的，tao 一直以为它是隐藏的，
//! 于是一锁定窗口就被藏起来；它还加上 `WS_EX_LAYERED` 却不设置分层属性，分层窗口不设置属性时不会绘制。
//!
//! 锁定后悬浮窗上的锁按钮仍要能点：外壳轮询鼠标位置，鼠标在按钮上时暂时去掉 `WS_EX_TRANSPARENT`，
//! 离开后再加上（见 `overlay` 模块）。
//!
//! 悬浮窗贴边时要知道拖动是否结束（鼠标键是否松开），并且一次改完位置和大小。

#![allow(unsafe_code)]

use std::ffi::c_void;
use std::io;
use std::os::windows::io::{FromRawHandle, OwnedHandle};

use windows_sys::Win32::Foundation::{CloseHandle, HWND, POINT, RECT};
use windows_sys::Win32::System::Diagnostics::Debug::Beep;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetCursorPos, GetForegroundWindow, GetWindowLongW, GetWindowRect,
    GetWindowThreadProcessId, HWND_TOPMOST, IsIconic, IsWindow, IsWindowVisible, IsZoomed,
    LWA_ALPHA, SW_HIDE, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SetLayeredWindowAttributes, SetWindowLongW,
    SetWindowPos, ShowWindow, WS_EX_LAYERED, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
};

/// 当前进程的驻留工作集。读取失败保留缺失值，不用零代替。
pub fn working_set_kib() -> Option<u64> {
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: size,
        ..Default::default()
    };
    // SAFETY: 伪句柄仅指向自身，无需关闭。缓冲区可写且长度为结构体实际大小。
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) };
    (ok != 0).then_some(counters.WorkingSetSize as u64 / 1024)
}

/// 成功创建者持有句柄直到退出，系统在进程结束时释放它。
pub fn single_watcher(name: &str) -> io::Result<Option<OwnedHandle>> {
    use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    let name: Vec<_> = name.encode_utf16().chain([0]).collect();
    // SAFETY: 名字以 NUL 结尾，成功返回的句柄只移交给 OwnedHandle 一次。
    unsafe {
        let raw = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        let exists = GetLastError() == ERROR_ALREADY_EXISTS;
        let handle = OwnedHandle::from_raw_handle(raw);
        Ok((!exists).then_some(handle))
    }
}

#[derive(Debug, Default)]
pub struct RunningApps {
    pub game: bool,
    pub bax: bool,
}

/// 只匹配当前登录会话的可执行文件名，最小化游戏仍然算运行中。
pub fn running_apps() -> io::Result<RunningApps> {
    use windows_sys::Win32::Foundation::{ERROR_NO_MORE_FILES, INVALID_HANDLE_VALUE};
    // SAFETY: 系统快照由 OwnedHandle 关闭，entry 的大小和输出指针按 ToolHelp 约定初始化。
    unsafe {
        let raw = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if raw == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        let _snapshot = OwnedHandle::from_raw_handle(raw);
        let mut session = 0;
        if ProcessIdToSessionId(std::process::id(), &mut session) == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of_val(&entry) as u32;
        let mut found = RunningApps::default();
        let mut available = Process32FirstW(raw, &mut entry);
        while available != 0 {
            let len = entry
                .szExeFile
                .iter()
                .position(|c| *c == 0)
                .unwrap_or(entry.szExeFile.len());

            let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
            let game = ["BrokenArrow.exe", "Broken_Arrow.exe", "Broken Arrow.exe"]
                .iter()
                .any(|candidate| name.eq_ignore_ascii_case(candidate));
            let bax = name.eq_ignore_ascii_case("bax-app.exe");
            let mut owner = 0;
            if (game || bax)
                && ProcessIdToSessionId(entry.th32ProcessID, &mut owner) != 0
                && owner == session
            {
                found.game |= game;
                found.bax |= bax;
            }
            available = Process32NextW(raw, &mut entry);
        }
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(ERROR_NO_MORE_FILES as i32) {
            Ok(found)
        } else {
            Err(error)
        }
    }
}
/// 在 WM_MOVE 与 WM_SIZE 相继送达时，tao 缓存的最大化标志可能仍是旧值。
pub fn layout_flags(hwnd: HWND) -> (bool, bool) {
    // SAFETY: 调用方传入存活的窗口句柄，两项查询都不修改窗口。
    unsafe { (IsIconic(hwnd) != 0, IsZoomed(hwnd) != 0) }
}

#[derive(Debug, Clone, Copy)]
pub struct WindowState {
    pub visible: bool,
    pub minimized: bool,
    pub topmost: bool,
}

impl WindowState {
    pub fn shown(self) -> bool {
        self.visible && !self.minimized
    }

    pub fn healthy(self) -> bool {
        self.shown() && self.topmost
    }
}

/// 直接读取系统状态，不能用 tao 内部缓存的可见标志；不代表窗口未被遮挡。
pub fn window_state(hwnd: *mut c_void) -> Option<WindowState> {
    // SAFETY: 只读系统窗口状态；无效句柄返回 None。
    unsafe {
        (IsWindow(hwnd) != 0).then(|| WindowState {
            visible: IsWindowVisible(hwnd) != 0,
            minimized: IsIconic(hwnd) != 0,
            topmost: GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0,
        })
    }
}

/// 只为前台的断箭窗口恢复 Z 顺序，桌面应用和输入法候选窗出现时让系统管理层叠。
pub fn foreground_game_context() -> Option<(usize, [i32; 4])> {
    let hwnd = foreground_game()?;
    let mut rect = RECT::default();
    // SAFETY: RECT 在栈上，只查询游戏窗口。
    (unsafe { GetWindowRect(hwnd, &mut rect) } != 0).then_some((
        hwnd as usize,
        [rect.left, rect.top, rect.right, rect.bottom],
    ))
}

fn game_window() -> Option<HWND> {
    use windows::core::w;
    use windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW;
    // SAFETY: 两个参数都是以 NUL 结尾的常量，只查找目标窗口。
    let hwnd = unsafe { FindWindowW(w!("UnityWndClass").as_ptr(), w!("BrokenArrow").as_ptr()) };
    (!hwnd.is_null()).then_some(hwnd)
}

/// 自适应布局只关心客户区，不依赖输入焦点。最小化时沿用最近一次可用坐标。
pub fn overlay_game_rect(previous: Option<crate::snap::Rect>) -> Option<crate::snap::Rect> {
    let hwnd = game_window()?;
    let Some((x, y, width, height)) = client_screen_rect(hwnd) else {
        return previous;
    };
    Some(crate::snap::Rect {
        x,
        y,
        width,
        height,
    })
}

fn foreground_game() -> Option<HWND> {
    use windows::core::w;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetClassNameW;
    // 先按前台窗口类过滤，桌面输入时不枚举其它窗口，也不读取正在输入的标题。
    // SAFETY: 类名缓冲区大小以 UTF-16 单元计；常量字符串以 NUL 结尾。
    unsafe {
        let hwnd = GetForegroundWindow();
        let mut class = [0u16; 32];
        if hwnd.is_null() {
            return None;
        }
        let n = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
        if class[..n as usize] != *w!("UnityWndClass").as_wide() {
            return None;
        }
        game_window().filter(|&game| game == hwnd)
    }
}

/// 显示或恢复窗口并重新置顶，不激活它。已经显示时只调整 Z 顺序。
pub fn show_without_activating(hwnd: *mut c_void) -> bool {
    let hwnd = hwnd as HWND;
    let Some(before) = window_state(hwnd) else {
        return false;
    };
    // SAFETY: 句柄来自 Tauri 窗口，窗口存活期间有效。即使句柄失效，这两个函数也只返回失败，不会访问无效内存。
    unsafe {
        if !before.shown() {
            // ShowWindow 返回的是此前是否可见，不是操作是否成功。
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        let placed = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER,
        ) != 0;
        placed && window_state(hwnd).is_some_and(WindowState::healthy)
    }
}

pub fn hide(hwnd: *mut c_void) -> bool {
    // SAFETY: 同上。
    unsafe {
        ShowWindow(hwnd as HWND, SW_HIDE);
    }
    window_state(hwnd).is_some_and(|state| !state.visible)
}

/// 只在游戏确实盖过悬浮窗时，把悬浮窗插到紧邻游戏的上一层。更上面的输入法候选窗保留原位。
/// 返回检查时是否发现游戏在上方；只读复查时不改变层级。
pub fn keep_above_game(overlay: HWND, game: HWND, inspect_only: bool) -> io::Result<bool> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GW_HWNDPREV, GetWindow};
    // SAFETY: 仅沿 Z 顺序查询系统句柄；遍历设上限，避免其他线程重排窗口时重复访问。
    unsafe {
        let mut current = GetWindow(overlay, GW_HWNDPREV);
        for _ in 0..512 {
            if current.is_null() {
                break;
            }
            if current == game {
                if inspect_only {
                    return Ok(true);
                }
                let previous = GetWindow(game, GW_HWNDPREV);
                if SetWindowPos(
                    overlay,
                    if previous.is_null() {
                        HWND_TOPMOST
                    } else {
                        previous
                    },
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER,
                ) == 0
                {
                    return Err(io::Error::last_os_error());
                }
                return Ok(true);
            }
            current = GetWindow(current, GW_HWNDPREV);
        }
        Ok(false)
    }
}

/// 打开或关闭鼠标穿透。打开时窗口成为不透明度 100% 的分层窗口，点击落到下面的窗口上；
/// 不改变窗口是否可见。返回是否成功。
pub fn set_click_through(hwnd: *mut c_void, enabled: bool) -> bool {
    let hwnd = hwnd as HWND;
    // SAFETY: 句柄来自 Tauri 窗口，窗口存活期间有效。这几个函数只读写窗口样式，句柄失效时返回失败。
    unsafe {
        let old = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let bits = WS_EX_LAYERED | WS_EX_TRANSPARENT;
        let new = if enabled { old | bits } else { old & !bits };
        if new != old {
            SetWindowLongW(hwnd, GWL_EXSTYLE, new as i32);
        }
        let layered_ok = !enabled || SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA) != 0;
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
        let applied = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & bits;
        layered_ok && applied == if enabled { bits } else { 0 }
    }
}

/// 只切换 `WS_EX_TRANSPARENT`：`true` 时点击穿透，`false` 时窗口接收鼠标。
/// 用于锁定期间鼠标经过锁按钮的那一小会儿，分层属性保持不变，窗口不重绘。
/// 会给窗口发样式变化的消息，要在窗口所在的线程（主线程）上调用。
pub fn set_passthrough(hwnd: *mut c_void, enabled: bool) {
    let hwnd = hwnd as HWND;
    // SAFETY: 同 `set_click_through`。
    unsafe {
        let old = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let new = if enabled {
            old | WS_EX_TRANSPARENT
        } else {
            old & !WS_EX_TRANSPARENT
        };
        if new != old {
            SetWindowLongW(hwnd, GWL_EXSTYLE, new as i32);
        }
    }
}

/// 鼠标相对窗口左上角的位置，物理像素。悬浮窗没有边框，窗口左上角就是页面左上角。
/// 只读取系统状态，可以在任何线程调用。
pub fn cursor_in_window(hwnd: *mut c_void) -> Option<(i32, i32)> {
    let hwnd = hwnd as HWND;
    // SAFETY: 两个结构体都在栈上，指针只在调用期间使用；句柄失效时函数返回失败。
    unsafe {
        let mut cursor = POINT { x: 0, y: 0 };
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if GetCursorPos(&mut cursor) == 0 || GetWindowRect(hwnd, &mut rect) == 0 {
            return None;
        }
        Some((cursor.x - rect.left, cursor.y - rect.top))
    }
}

/// 游戏内按着鼠标时也可能切换阶段或分辨率，只接受 Windows 正在拖动本窗口的移动。
pub fn dragging(hwnd: HWND) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GUITHREADINFO, GetGUIThreadInfo};
    let mut info = GUITHREADINFO {
        cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
        ..GUITHREADINFO::default()
    };
    // SAFETY: 只读窗口所属线程状态，输出结构在栈上并按 Win32 约定初始化。
    unsafe {
        let thread = GetWindowThreadProcessId(hwnd, std::ptr::null_mut());
        thread != 0 && GetGUIThreadInfo(thread, &mut info) != 0 && info.hwndMoveSize == hwnd
    }
}

/// 鼠标左键或右键是否按着。看的是物理按键：左右键对调后，系统拖动窗口用的是物理右键。
/// 只读取系统状态，可以在任何线程调用。
pub fn mouse_button_down() -> bool {
    // SAFETY: 只接受一个整数参数，没有指针。
    unsafe {
        [VK_LBUTTON, VK_RBUTTON]
            .into_iter()
            .any(|key| GetAsyncKeyState(i32::from(key)) as u16 & 0x8000 != 0)
    }
}

/// 一次改窗口的位置和大小，物理像素；不激活窗口，不改层次。返回是否成功。
/// 会给窗口发消息，要在主线程上调用。
pub fn set_bounds(hwnd: *mut c_void, x: i32, y: i32, width: i32, height: i32) -> bool {
    // SAFETY: 句柄来自 Tauri 窗口，窗口存活期间有效；句柄失效时函数返回失败，没有指针参数。
    unsafe {
        SetWindowPos(
            hwnd as HWND,
            std::ptr::null_mut(),
            x,
            y,
            width,
            height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        ) != 0
    }
}

/// 前台窗口所属程序的文件名，例如 `BrokenArrow.exe`。取不到时为 `None`。只用于诊断日志。
pub fn foreground_process_name() -> Option<String> {
    // SAFETY: 这几个函数只读取系统状态。缓冲区的长度如实传给 QueryFullProcessImageNameW，
    // 它写入不超过这个长度；打开的进程句柄在返回前关闭。
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok =
            QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len);
        CloseHandle(process);
        if ok == 0 {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        // 只要文件名：完整路径里有用户目录
        path.rsplit(['\\', '/']).next().map(str::to_owned)
    }
}

/// 响一声。会阻塞到响完，不要在界面线程上调用。
pub fn beep(frequency: u32, duration_ms: u32) {
    // SAFETY: 只接受两个整数参数，没有指针。
    unsafe {
        Beep(frequency, duration_ms);
    }
}

/// 游戏窗口客户区顶部的一条画面：自上而下，每像素 BGRA 四字节。
pub struct GameStrip {
    pub width: usize,
    pub height: usize,
    /// 整个客户区的高度。
    pub client_height: usize,
    pub bgra: Vec<u8>,
}

/// 游戏窗口客户区在屏幕上的物理坐标。
pub fn game_client_screen_rect() -> Option<(i32, i32, i32, i32)> {
    client_screen_rect(foreground_game()?)
}

fn client_screen_rect(hwnd: HWND) -> Option<(i32, i32, i32, i32)> {
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;
    let mut client = RECT::default();
    let mut origin = POINT::default();
    // SAFETY: 只查询游戏窗口几何坐标，两个输出结构都在栈上。
    unsafe {
        (IsIconic(hwnd) == 0
            && GetClientRect(hwnd, &mut client) != 0
            && client.right >= 640
            && client.bottom >= 360
            && ClientToScreen(hwnd, &mut origin) != 0)
            .then_some((origin.x, origin.y, client.right, client.bottom))
    }
}

// Default builds contain no WGC session implementation. Keep the old reader interface
// so the legacy HUD/air algorithms remain available for an intentional opt-in build.
#[cfg(feature = "legacy-window-capture")]
pub use capture::GameCapture;
#[cfg(not(feature = "legacy-window-capture"))]
#[derive(Debug, Default)]
pub struct GameCapture {
    _private: (),
}
#[cfg(not(feature = "legacy-window-capture"))]
impl GameCapture {
    pub fn read(&mut self, _rows: f32) -> anyhow::Result<Option<GameStrip>> {
        Ok(None)
    }
    pub fn reset(&mut self) {}
}

#[cfg(feature = "legacy-window-capture")]
mod capture {
    use super::{GameStrip, HWND, client_screen_rect, foreground_game};
    use anyhow::{Context, Result, ensure};
    use windows::Foundation::TimeSpan;
    use windows::Graphics::{
        Capture::*,
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    };
    use windows::Win32::{
        Foundation::{HMODULE, HWND as Window, RECT},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::*,
            Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
            Dxgi::{Common::*, IDXGIDevice},
        },
        System::WinRT::{
            Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
            Graphics::Capture::IGraphicsCaptureItemInterop,
            RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize,
        },
    };
    use windows::core::{Interface, factory};

    // 会话与 WinRT apartment 由同一战况线程创建、销毁。session 必须先于 apartment 释放。
    #[derive(Default)]
    pub struct GameCapture {
        session: Option<Session>,
        apartment: Option<Apartment>,
    }
    struct Apartment(std::marker::PhantomData<std::rc::Rc<()>>);
    impl Apartment {
        fn new() -> Result<Self> {
            // SAFETY: 仅初始化当前线程，成功（含 S_FALSE）配对一次 RoUninitialize。
            unsafe {
                RoInitialize(RO_INIT_MULTITHREADED)?;
            }
            Ok(Self(std::marker::PhantomData))
        }
    }
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe {
                RoUninitialize();
            }
        }
    }

    impl GameCapture {
        pub fn reset(&mut self) {
            self.session = None;
        }

        pub fn read(&mut self, rows_per_1600: f32) -> Result<Option<GameStrip>> {
            let Some((hwnd, rect)) =
                foreground_game().and_then(|h| Some((h, client_screen_rect(h)?)))
            else {
                self.reset();
                return Ok(None);
            };
            if self.apartment.is_none() {
                self.apartment = Some(Apartment::new()?);
            }
            if self.session.as_ref().is_none_or(|s| s.hwnd != hwnd) {
                self.reset();
                self.session = Some(Session::open(hwnd)?);
                tracing::info!("Windows Graphics Capture 游戏窗口会话已启动");
                return Ok(None); // 首帧异步到达，设备初始化不计入慢帧退避。
            }
            self.session
                .as_mut()
                .context("缺少窗口采集会话")?
                .read(rect, rows_per_1600)
        }
    }

    struct Session {
        hwnd: HWND,
        session: GraphicsCaptureSession,
        pool: Direct3D11CaptureFramePool,
        size: SizeInt32,
        direct: IDirect3DDevice,
        device: ID3D11Device,
        ctx: ID3D11DeviceContext,
        staging: Option<(u32, u32, ID3D11Texture2D)>,
    }
    impl Drop for Session {
        fn drop(&mut self) {
            let _ = self.session.Close();
            let _ = self.pool.Close();
        }
    }

    const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;

    impl Session {
        fn open(hwnd: HWND) -> Result<Self> {
            ensure!(
                GraphicsCaptureSession::IsSupported()?,
                "系统未提供 Windows 窗口采集"
            );
            let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
            let (mut device, mut ctx) = (None, None);
            // SAFETY: 目标是调用者选中的窗口，COM 输出由 windows-rs 管理；不访问目标进程内存。
            let item: GraphicsCaptureItem = unsafe { interop.CreateForWindow(Window(hwnd))? };
            unsafe {
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_HARDWARE,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut ctx),
                )?;
            }
            let device = device.context("缺少 D3D11 设备")?;
            let direct: IDirect3DDevice =
                unsafe { CreateDirect3D11DeviceFromDXGIDevice(&device.cast::<IDXGIDevice>()?)? }
                    .cast()?;
            let size = item.Size()?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&direct, FORMAT, 2, size)?;
            let session = pool.CreateCaptureSession(&item)?;
            let _ = session.SetIsCursorCaptureEnabled(false);
            // 新系统支持生产端限帧；旧系统仍按战况线程的轮询间隔读回。
            let _ = session.SetMinUpdateInterval(TimeSpan {
                Duration: 5_000_000,
            });
            session.StartCapture()?;
            Ok(Self {
                hwnd,
                session,
                pool,
                size,
                direct,
                device,
                ctx: ctx.context("缺少 D3D11 上下文")?,
                staging: None,
            })
        }

        fn read(
            &mut self,
            rect: (i32, i32, i32, i32),
            rows_per_1600: f32,
        ) -> Result<Option<GameStrip>> {
            // 没有帧立即返回。windows-rs 将成功返回的空 COM 指针表示为 Error::empty（HRESULT 0）。
            let mut latest = None;
            for _ in 0..2 {
                match self.pool.TryGetNextFrame() {
                    Ok(frame) => latest = Some(frame),
                    Err(e) if e.code().0 == 0 => break,
                    Err(e) => return Err(e.into()),
                }
            }
            let Some(frame) = latest else {
                return Ok(None);
            };
            let size = frame.ContentSize()?;
            if size.Width <= 0 || size.Height <= 0 {
                return Ok(None);
            }
            if size != self.size {
                drop(frame);
                self.pool.Recreate(&self.direct, FORMAT, 2, size)?;
                self.size = size;
                return Ok(None);
            }
            let (x, y, w, h) = rect;
            let rows = ((rows_per_1600 * h as f32 / 1600.).ceil() as i32).clamp(1, h);
            let (left, top) = if (w, h) == (size.Width, size.Height) {
                (0, 0)
            } else {
                let mut bounds = RECT::default();
                // SAFETY: 扩展边框和客户区均为物理屏幕坐标，避开标题栏与不可见的缩放边框。
                unsafe {
                    DwmGetWindowAttribute(
                        Window(self.hwnd),
                        DWMWA_EXTENDED_FRAME_BOUNDS,
                        (&raw mut bounds).cast(),
                        size_of::<RECT>() as u32,
                    )?;
                }
                if (bounds.right - bounds.left, bounds.bottom - bounds.top)
                    != (size.Width, size.Height)
                {
                    return Ok(None);
                }
                (x - bounds.left, y - bounds.top)
            };
            if left < 0 || top < 0 || w > size.Width - left || h > size.Height - top {
                return Ok(None);
            }
            let surface = frame.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?;
            let texture: ID3D11Texture2D = unsafe { surface.GetInterface()? };
            let (width, height) = (w as u32, rows as u32);
            let region = D3D11_BOX {
                left: left as u32,
                top: top as u32,
                front: 0,
                right: left as u32 + width,
                bottom: top as u32 + height,
                back: 1,
            };
            // SAFETY: 只读回上面校验过的窗口矩形。Map 的行距可大于像素宽度，逐行拷贝后立即解除映射。
            unsafe {
                if self
                    .staging
                    .as_ref()
                    .is_none_or(|(w, h, _)| (*w, *h) != (width, height))
                {
                    let desc = D3D11_TEXTURE2D_DESC {
                        Width: width,
                        Height: height,
                        MipLevels: 1,
                        ArraySize: 1,
                        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        SampleDesc: DXGI_SAMPLE_DESC {
                            Count: 1,
                            Quality: 0,
                        },
                        Usage: D3D11_USAGE_STAGING,
                        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                        ..Default::default()
                    };
                    let mut staging = None;
                    self.device
                        .CreateTexture2D(&desc, None, Some(&mut staging))?;
                    self.staging = Some((width, height, staging.context("缺少截图读回纹理")?));
                }
                let staging = &self.staging.as_ref().context("缺少截图读回纹理")?.2;
                self.ctx
                    .CopySubresourceRegion(staging, 0, 0, 0, 0, &texture, 0, Some(&region));
                let stride = width as usize * 4;
                let mut bgra = Vec::with_capacity(stride * height as usize);
                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                self.ctx
                    .Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
                for row in 0..height as usize {
                    bgra.extend_from_slice(std::slice::from_raw_parts(
                        mapped
                            .pData
                            .cast::<u8>()
                            .add(row * mapped.RowPitch as usize),
                        stride,
                    ));
                }
                self.ctx.Unmap(staging, 0);
                Ok(Some(GameStrip {
                    width: width as usize,
                    height: height as usize,
                    client_height: h as usize,
                    bgra,
                }))
            }
        }
    }

    #[cfg(test)]
    pub(super) fn smoke_read(
        hwnd: HWND,
        test: impl FnOnce(&mut dyn FnMut(f32) -> Result<Option<GameStrip>>),
    ) -> Result<()> {
        let _apartment = Apartment::new()?;
        let mut session = Session::open(hwnd)?;
        test(&mut |rows| session.read(client_screen_rect(hwnd).context("缺少测试客户区")?, rows));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::StationsAndDesktops::{
        CloseDesktop, CreateDesktopW, GetThreadDesktop, HDESK, SetThreadDesktop,
    };
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, GW_HWNDPREV, GetWindow, HWND_NOTOPMOST, SW_SHOWMINNOACTIVE,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
    };

    struct Desktop {
        handle: HDESK,
        original: HDESK,
    }

    impl Drop for Desktop {
        fn drop(&mut self) {
            // SAFETY: 所有测试窗口先销毁；original 是系统借出的句柄，不关闭它。
            unsafe {
                SetThreadDesktop(self.original);
                CloseDesktop(self.handle);
            }
        }
    }

    struct TestWindow(HWND);

    impl Drop for TestWindow {
        fn drop(&mut self) {
            // SAFETY: 窗口由本线程创建，RAII 保证只销毁一次。
            unsafe {
                DestroyWindow(self.0);
            }
        }
    }

    #[test]
    #[cfg(feature = "legacy-window-capture")]
    #[ignore = "需要带 DWM 和 D3D11 的交互式 Windows 桌面"]
    fn hud_capture_matches_the_top_rows_of_a_full_capture() {
        use windows::core::w;
        use windows_sys::Win32::Graphics::Gdi::{
            CreateSolidBrush, DeleteObject, FillRect, GetDC, GetMonitorInfoW,
            MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, ReleaseDC,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, GWL_STYLE, GetSystemMetrics, HWND_BOTTOM, MSG, PM_REMOVE,
            PeekMessageW, SM_XVIRTUALSCREEN, SWP_SHOWWINDOW, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
        };
        // 完全离屏时 DWM 可能不生产帧。仅在虚拟屏幕留一小条，放在 Z 顺序底部，不激活。
        let (edge, y) = unsafe {
            let monitor = MonitorFromPoint(
                POINT {
                    x: GetSystemMetrics(SM_XVIRTUALSCREEN),
                    y: 0,
                },
                MONITOR_DEFAULTTONEAREST,
            );
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            assert_ne!(GetMonitorInfoW(monitor, &mut info), 0);
            (info.rcMonitor.left, info.rcMonitor.top + 32)
        };
        let window = TestWindow(unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                w!("STATIC").as_ptr(),
                w!("BAX HUD capture").as_ptr(),
                WS_POPUP,
                edge - 576,
                y,
                640,
                360,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        });
        assert!(!window.0.is_null());
        unsafe {
            SetWindowPos(
                window.0,
                HWND_BOTTOM,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        capture::smoke_read(window.0, |read| {
            let mut get = |rows| {
                let (_, _, w, _) = client_screen_rect(window.0).expect("客户区");
                let mark = RECT {
                    left: w - 32,
                    right: w - 22,
                    top: 12,
                    bottom: 19,
                };
                let start = std::time::Instant::now();
                let mut frames = 0;
                loop {
                    // 合成器只在内容有变化时提供新帧；显式刷新本线程的测试控件。
                    unsafe {
                        let mut msg = MSG::default();
                        while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                            DispatchMessageW(&msg);
                        }
                        windows_sys::Win32::Graphics::Gdi::InvalidateRect(
                            window.0,
                            std::ptr::null(),
                            1,
                        );
                        windows_sys::Win32::Graphics::Gdi::UpdateWindow(window.0);
                        let dc = GetDC(window.0);
                        let red = CreateSolidBrush(0x0000ff);
                        assert_ne!(FillRect(dc, &mark, red), 0);
                        DeleteObject(red);
                        ReleaseDC(window.0, dc);
                    }
                    if let Some(frame) = read(rows).expect("WGC 读回") {
                        frames += 1;
                        // 标记紧贴两条已知的客户区边界，标题栏或边框偏移一个像素都会失败。
                        let red = |x: i32, y: i32| {
                            let offset = (frame.width * y as usize + x as usize) * 4;
                            let p = &frame.bgra[offset..offset + 3];
                            p[2] > 180 && p[0] < 60 && p[1] < 60
                        };
                        if red(mark.left, mark.top)
                            && red(mark.right - 1, mark.bottom - 1)
                            && !red(mark.left - 1, mark.top)
                            && !red(mark.left, mark.top - 1)
                        {
                            break frame.bgra;
                        }
                    }
                    assert!(
                        start.elapsed().as_secs() < 5,
                        "未收到标记位置正确的合成帧：width={w}, rows={rows}，已读 {frames} 帧"
                    );
                    std::thread::sleep(std::time::Duration::from_millis(30));
                }
            };
            let full = get(1600.);
            let top = get(170.);
            assert_eq!(full.len(), 640 * 360 * 4);
            assert_eq!(top.len(), 640 * 39 * 4);
            assert_eq!(top, full[..top.len()]);
            // 同一会话从无边框切为带标题栏并改变尺寸，标记仍须精确落在客户区坐标。
            unsafe {
                SetWindowLongW(
                    window.0,
                    GWL_STYLE,
                    (WS_OVERLAPPEDWINDOW | WS_VISIBLE) as i32,
                );
                assert_ne!(
                    SetWindowPos(
                        window.0,
                        HWND_BOTTOM,
                        edge - 700,
                        y,
                        800,
                        500,
                        SWP_NOACTIVATE | SWP_FRAMECHANGED
                    ),
                    0
                );
            }
            let (_, _, width, height) = client_screen_rect(window.0).expect("调整后的窗口客户区");
            let resized = get(1600.);
            assert_eq!(resized.len(), (width * height * 4) as usize);
        })
        .expect("启动窗口合成采集");
    }

    fn above(first: HWND, second: HWND) -> bool {
        // SAFETY: 只遍历本测试桌面的窗口顺序，遇到空句柄终止。
        unsafe {
            let mut current = GetWindow(second, GW_HWNDPREV);
            while !current.is_null() {
                if current == first {
                    return true;
                }
                current = GetWindow(current, GW_HWNDPREV);
            }
            false
        }
    }

    #[test]
    fn native_recovery_preserves_focus_geometry_and_click_through() {
        // 新线程绑定到未切换显示的私有桌面，不在用户游戏画面上创建测试窗口。
        std::thread::spawn(|| {
            // SAFETY: 句柄都由本线程创建；桌面从不调用 SwitchDesktop，窗口由 RAII 先于桌面释放。
            unsafe {
                let name: Vec<u16> = format!(
                    "BAX-overlay-test-{}-{}\0",
                    std::process::id(),
                    GetCurrentThreadId()
                )
                .encode_utf16()
                .collect();
                let desktop = Desktop {
                    original: GetThreadDesktop(GetCurrentThreadId()),
                    handle: CreateDesktopW(
                        name.as_ptr(),
                        std::ptr::null(),
                        std::ptr::null(),
                        0,
                        0x01ff,
                        std::ptr::null(),
                    ),
                };
                assert!(
                    !desktop.handle.is_null(),
                    "{}",
                    std::io::Error::last_os_error()
                );
                assert_ne!(SetThreadDesktop(desktop.handle), 0);
                let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
                let create = || {
                    let hwnd = CreateWindowExW(
                        WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                        class.as_ptr(),
                        class.as_ptr(),
                        WS_POPUP,
                        100,
                        100,
                        340,
                        120,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null(),
                    );
                    assert!(!hwnd.is_null());
                    TestWindow(hwnd)
                };
                let overlay = create();
                let blocker = create();
                let foreground = GetForegroundWindow();
                let active = GetActiveWindow();
                let mut rect: RECT = std::mem::zeroed();
                assert_ne!(GetWindowRect(overlay.0, &mut rect), 0);

                assert!(!window_state(overlay.0).expect("window").shown());
                assert!(show_without_activating(overlay.0));
                assert!(show_without_activating(blocker.0));
                assert!(above(blocker.0, overlay.0));
                assert!(window_state(overlay.0).expect("window").topmost);
                let candidate = create();
                assert!(show_without_activating(candidate.0));
                assert!(
                    keep_above_game(overlay.0, blocker.0, true).expect("initial overlay placement")
                );
                assert!(above(blocker.0, overlay.0));
                assert!(
                    keep_above_game(overlay.0, blocker.0, false)
                        .expect("recheck overlay placement")
                );
                assert!(above(overlay.0, blocker.0));
                assert!(above(candidate.0, overlay.0));
                assert!(
                    !keep_above_game(overlay.0, blocker.0, false)
                        .expect("check unobstructed overlay")
                );
                assert!(
                    above(candidate.0, overlay.0),
                    "无需恢复时也应保持候选窗在前"
                );
                assert!(show_without_activating(overlay.0));
                assert!(
                    above(overlay.0, blocker.0),
                    "置顶标志不变时也必须恢复 Z 顺序"
                );

                assert_ne!(
                    SetWindowPos(
                        overlay.0,
                        HWND_NOTOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE
                    ),
                    0
                );
                assert!(!window_state(overlay.0).expect("window").topmost);
                assert!(show_without_activating(overlay.0));
                ShowWindow(overlay.0, SW_SHOWMINNOACTIVE);
                assert!(window_state(overlay.0).expect("window").minimized);
                assert!(show_without_activating(overlay.0));

                assert!(set_click_through(overlay.0, true));
                assert!(hide(overlay.0));
                assert!(!window_state(overlay.0).expect("window").shown());
                assert!(show_without_activating(overlay.0));
                let style = GetWindowLongW(overlay.0, GWL_EXSTYLE) as u32;
                assert_eq!(
                    style & (WS_EX_LAYERED | WS_EX_TRANSPARENT),
                    WS_EX_LAYERED | WS_EX_TRANSPARENT
                );
                assert_eq!(GetForegroundWindow(), foreground);
                assert_eq!(GetActiveWindow(), active);
                let mut after: RECT = std::mem::zeroed();
                assert_ne!(GetWindowRect(overlay.0, &mut after), 0);
                assert_eq!(
                    [after.left, after.top, after.right, after.bottom],
                    [rect.left, rect.top, rect.right, rect.bottom]
                );
                assert!(!show_without_activating(std::ptr::null_mut()));
                assert!(!hide(std::ptr::null_mut()));
            }
        })
        .join()
        .expect("私有桌面原生窗口回归");
    }
}
