// 移植自 lastseen-rs/crates/capture/src/window.rs，来源与改动见扩展 NOTICE.md。
use crate::common::{WindowConfig, WindowGeometry};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetThreadDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetClientRect, GetForegroundWindow, GetWindowRect, GetWindowTextW,
    IsIconic, IsWindowVisible,
};
use windows::core::BOOL;

struct EnumCtx<'a> {
    cfg: &'a WindowConfig,
    best: Option<(i32, WindowGeometry)>,
}

unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = unsafe { &mut *(lparam.0 as *mut EnumCtx<'_>) };
    if unsafe { !IsWindowVisible(hwnd).as_bool() } {
        return BOOL(1);
    }

    let mut title_buf = [0u16; 256];
    let title_len = unsafe { GetWindowTextW(hwnd, &mut title_buf) };
    let title = if title_len > 0 {
        String::from_utf16_lossy(&title_buf[..title_len as usize])
    } else {
        String::new()
    };

    let mut class_buf = [0u16; 128];
    let class_len = unsafe { GetClassNameW(hwnd, &mut class_buf) };
    let class_name = if class_len > 0 {
        String::from_utf16_lossy(&class_buf[..class_len as usize])
    } else {
        String::new()
    };

    if title.is_empty() && class_name.is_empty() {
        return BOOL(1);
    }

    let title_lower = title.to_ascii_lowercase();
    let title_compact: String = title_lower.chars().filter(|c| !c.is_whitespace()).collect();
    let class_lower = class_name.to_ascii_lowercase();

    let title_hit = ctx.cfg.title_keywords.iter().any(|kw| {
        let kl = kw.to_ascii_lowercase();
        let kc: String = kl.chars().filter(|c| !c.is_whitespace()).collect();
        title_lower.contains(&kl) || (!kc.is_empty() && title_compact.contains(&kc))
    });
    let class_hit = ctx
        .cfg
        .class_keywords
        .iter()
        .any(|kw| class_lower == kw.to_ascii_lowercase());

    if !title_hit || !class_hit || title_compact != "brokenarrow" {
        return BOOL(1);
    }

    // Reject our own control panel / overlay windows if they ever mention Broken Arrow.
    if title_lower.contains("lastseen") {
        return BOOL(1);
    }

    let mut cr = RECT::default();
    if unsafe { GetClientRect(hwnd, &mut cr) }.is_err() {
        return BOOL(1);
    }
    let width = (cr.right - cr.left).max(0) as u32;
    let height = (cr.bottom - cr.top).max(0) as u32;
    if width < 320 || height < 240 {
        return BOOL(1);
    }

    let mut pt = POINT { x: 0, y: 0 };
    let _ = unsafe { ClientToScreen(hwnd, &mut pt) };
    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
    let minimized = unsafe { IsIconic(hwnd).as_bool() };
    let fg = unsafe { GetForegroundWindow() };

    let mut score = 10;
    if class_hit {
        score += 50;
    }
    if title_compact == "brokenarrow" {
        score += 30;
    }
    if fg == hwnd {
        score += 5;
    }

    let geom = WindowGeometry {
        hwnd_raw: hwnd.0 as isize,
        client_x: pt.x,
        client_y: pt.y,
        width,
        height,
        dpi,
        visible: true,
        minimized,
        foreground: fg == hwnd,
        title,
        class_name,
    };

    if ctx.best.as_ref().is_none_or(|(s, _)| score > *s) {
        ctx.best = Some((score, geom));
    }

    BOOL(1)
}

/// 将当前线程设为 Per-Monitor V2 DPI 感知，确保物理像素坐标与 DXGI 输出复制一致。
pub fn ensure_per_monitor_dpi_aware() {
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

/// Pure read-only discovery of the Broken Arrow game window via EnumWindows.
pub fn find_game_window(cfg: &WindowConfig) -> Option<WindowGeometry> {
    ensure_per_monitor_dpi_aware();
    let mut ctx = EnumCtx { cfg, best: None };
    let lparam = LPARAM((&mut ctx as *mut EnumCtx<'_>) as isize);
    let _ = unsafe { EnumWindows(Some(enum_proc), lparam) };
    ctx.best.map(|(_, g)| g)
}

/// Refresh geometry of a known HWND (returns None if closed/invalid/too small).
pub fn query_window_geometry(hwnd_raw: isize) -> Option<WindowGeometry> {
    ensure_per_monitor_dpi_aware();
    if hwnd_raw == 0 {
        return None;
    }
    let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
    let visible = unsafe { IsWindowVisible(hwnd).as_bool() };
    let minimized = unsafe { IsIconic(hwnd).as_bool() };

    let mut wr = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut wr) }.is_err() {
        return None;
    }
    let mut cr = RECT::default();
    if unsafe { GetClientRect(hwnd, &mut cr) }.is_err() {
        return None;
    }
    let width = (cr.right - cr.left).max(0) as u32;
    let height = (cr.bottom - cr.top).max(0) as u32;

    let mut pt = POINT { x: 0, y: 0 };
    let _ = unsafe { ClientToScreen(hwnd, &mut pt) };
    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
    let fg = unsafe { GetForegroundWindow() };

    let mut title_buf = [0u16; 256];
    let title_len = unsafe { GetWindowTextW(hwnd, &mut title_buf) };
    let title = if title_len > 0 {
        String::from_utf16_lossy(&title_buf[..title_len as usize])
    } else {
        String::new()
    };

    let mut class_buf = [0u16; 128];
    let class_len = unsafe { GetClassNameW(hwnd, &mut class_buf) };
    let class_name = if class_len > 0 {
        String::from_utf16_lossy(&class_buf[..class_len as usize])
    } else {
        String::new()
    };

    Some(WindowGeometry {
        hwnd_raw,
        client_x: pt.x,
        client_y: pt.y,
        width,
        height,
        dpi,
        visible,
        minimized,
        foreground: fg == hwnd,
        title,
        class_name,
    })
}
