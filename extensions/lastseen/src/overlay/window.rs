// 移植自 lastseen-rs/crates/overlay/src/window.rs，来源与改动见扩展 NOTICE.md。
use crate::common::{WindowConfig, WindowGeometry};
use windows::{
    Win32::{
        Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::ClientToScreen,
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
    },
    core::{Error, PCWSTR, Result, w},
};

const CLASS: PCWSTR = w!("LastSeen.Overlay.Composition");
const OVERLAY_EX_STYLE: WINDOW_EX_STYLE = WINDOW_EX_STYLE(
    WS_EX_NOREDIRECTIONBITMAP.0
        | WS_EX_LAYERED.0
        | WS_EX_NOACTIVATE.0
        | WS_EX_TOPMOST.0
        | WS_EX_TRANSPARENT.0
        | WS_EX_TOOLWINDOW.0,
);

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct View {
    pub target: isize,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub dpi: u32,
}

impl View {
    /// Use the pipeline's selected HWND, refreshing only its public window geometry.
    pub fn current(g: &WindowGeometry, cfg: &WindowConfig) -> Option<Self> {
        if g.hwnd_raw == 0 || !g.visible || g.minimized {
            return None;
        }
        let hwnd = HWND(g.hwnd_raw as _);
        let mut client = RECT::default();
        let mut origin = POINT::default();
        unsafe {
            if !IsWindowVisible(hwnd).as_bool()
                || IsIconic(hwnd).as_bool()
                || ((cfg.hide_when_unfocused || cfg.require_foreground)
                    && GetForegroundWindow() != hwnd)
            {
                return None;
            }
            GetClientRect(hwnd, &mut client).ok()?;
            if client.right <= 0
                || client.bottom <= 0
                || !ClientToScreen(hwnd, &mut origin).as_bool()
            {
                return None;
            }
            Some(Self {
                target: g.hwnd_raw,
                x: origin.x,
                y: origin.y,
                width: client.right as u32,
                height: client.bottom as u32,
                dpi: GetDpiForWindow(hwnd).max(96),
            })
        }
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => LRESULT(1),
        WM_CLOSE => {
            // Let the render thread release the composition tree before destroying its HWND.
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

pub(crate) struct Window {
    pub hwnd: HWND,
    instance: HINSTANCE,
    view: Option<View>,
}

impl Window {
    pub fn new() -> Result<Self> {
        unsafe {
            let instance: HINSTANCE = GetModuleHandleW(None)?.into();
            let class = WNDCLASSW {
                hInstance: instance,
                lpszClassName: CLASS,
                lpfnWndProc: Some(window_proc),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return Err(Error::from_thread());
            }
            let hwnd = match CreateWindowExW(
                OVERLAY_EX_STYLE,
                CLASS,
                w!("LastSeen HUD"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(instance),
                None,
            ) {
                Ok(hwnd) => hwnd,
                Err(e) => {
                    let _ = UnregisterClassW(CLASS, Some(instance));
                    return Err(e);
                }
            };
            if let Err(e) = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA) {
                let _ = DestroyWindow(hwnd);
                let _ = UnregisterClassW(CLASS, Some(instance));
                return Err(e);
            }
            let window = Self {
                hwnd,
                instance,
                view: None,
            };
            Ok(window)
        }
    }

    pub fn pump(&self) -> bool {
        let mut msg = MSG::default();
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    return false;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        true
    }

    pub fn show(&mut self, view: View) -> Result<()> {
        if self.view != Some(view) || !self.visible() {
            unsafe {
                SetWindowPos(
                    self.hwnd,
                    Some(HWND_TOPMOST),
                    view.x,
                    view.y,
                    view.width as i32,
                    view.height as i32,
                    SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW,
                )?;
            }
            self.view = Some(view);
        }
        Ok(())
    }

    pub fn visible(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd).as_bool() && !IsIconic(self.hwnd).as_bool() }
    }

    pub fn hide(&mut self) {
        if self.view.take().is_some() {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
            let _ = UnregisterClassW(CLASS, Some(self.instance));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_style_enables_cross_process_click_through() {
        let raw = OVERLAY_EX_STYLE.0;
        assert_ne!(raw & WS_EX_NOREDIRECTIONBITMAP.0, 0);
        assert_ne!(raw & WS_EX_LAYERED.0, 0);
        assert_ne!(raw & WS_EX_TRANSPARENT.0, 0);
        assert_ne!(raw & WS_EX_NOACTIVATE.0, 0);
        assert_ne!(raw & WS_EX_TOPMOST.0, 0);
        assert_ne!(raw & WS_EX_TOOLWINDOW.0, 0);
    }
}
