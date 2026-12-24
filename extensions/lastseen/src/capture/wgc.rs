// 移植自 lastseen-rs/crates/capture/src/wgc.rs，来源与改动见扩展 NOTICE.md。
use crate::capture::d3d::SharedD3DDevice;
use anyhow::{Context, Result};
use parking_lot::{Condvar, Mutex};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tracing::{debug, info, warn};
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{
    Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D11::{D3D11_BOX, D3D11_TEXTURE2D_DESC, ID3D11Texture2D};
use windows::Win32::System::WinRT::Direct3D11::IDirect3DDxgiInterfaceAccess;
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
use windows::core::{IInspectable, Interface};

pub struct WgcFrame {
    pub lease: Option<windows::Graphics::Capture::Direct3D11CaptureFrame>,
    pub texture: ID3D11Texture2D,
    pub width: u32,
    pub height: u32,
    pub is_new: bool,
    pub capture_ms: f32,
}

pub struct WgcWindowCapturer {
    d3d: SharedD3DDevice,
    _item: GraphicsCaptureItem,
    frame_pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    event_token: i64,
    current_size: SizeInt32,
    notify: Arc<(Mutex<bool>, Condvar)>,
    closed: Arc<AtomicBool>,
    latest_gpu_tex: Option<ID3D11Texture2D>,
    pub borderless_active: bool,
}

impl WgcWindowCapturer {
    pub fn new(d3d: SharedD3DDevice, hwnd_raw: isize, borderless: bool) -> Result<Self> {
        // Initialize WinRT MTA for this thread (ignore already-initialized status).
        unsafe {
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
        }

        let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()
            .context("获取 IGraphicsCaptureItemInterop 工厂失败")?;

        let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
        let item: GraphicsCaptureItem = unsafe { interop.CreateForWindow(hwnd) }
            .context("WGC CreateForWindow 失败（目标窗口可能无效或不可捕获）")?;

        let size = item.Size().context("读取 WGC 窗口尺寸失败")?;
        if size.Width <= 0 || size.Height <= 0 {
            anyhow::bail!("WGC 窗口尺寸无效: {}x{}", size.Width, size.Height);
        }

        let frame_pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &d3d.winrt_device,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            2,
            size,
        )
        .context("创建 WGC FreeThreaded FramePool 失败")?;

        let session = frame_pool
            .CreateCaptureSession(&item)
            .context("创建 GraphicsCaptureSession 失败")?;

        if let Err(e) = session.SetIsCursorCaptureEnabled(false) {
            debug!("WGC SetIsCursorCaptureEnabled(false) 不支持或失败: {e}");
        }

        let mut borderless_active = false;
        if borderless {
            match session.SetIsBorderRequired(false) {
                Ok(()) => {
                    borderless_active = matches!(session.IsBorderRequired(), Ok(false));
                    info!("WGC 已请求无边框窗口捕获 (SetIsBorderRequired=false)");
                }
                Err(e) => {
                    warn!("WGC SetIsBorderRequired(false) 失败: {e}");
                }
            }
        }

        let notify = Arc::new((Mutex::new(false), Condvar::new()));
        let notify_cb = Arc::clone(&notify);
        let event_token = frame_pool
            .FrameArrived(
                &TypedEventHandler::<Direct3D11CaptureFramePool, IInspectable>::new(
                    move |_pool, _args| {
                        let (lock, cv) = &*notify_cb;
                        let mut ready = lock.lock();
                        *ready = true;
                        cv.notify_one();
                        Ok(())
                    },
                ),
            )
            .context("注册 WGC FrameArrived 回调失败")?;

        let closed = Arc::new(AtomicBool::new(false));
        let closed_cb = Arc::clone(&closed);
        let notify_close = Arc::clone(&notify);
        let _ = item.Closed(
            &TypedEventHandler::<GraphicsCaptureItem, IInspectable>::new(move |_item, _args| {
                closed_cb.store(true, Ordering::Release);
                let (lock, cv) = &*notify_close;
                let mut ready = lock.lock();
                *ready = true;
                cv.notify_all();
                Ok(())
            }),
        );

        session
            .StartCapture()
            .context("启动 WGC StartCapture 失败")?;

        let latest_gpu_tex = None;

        Ok(Self {
            d3d,
            _item: item,
            frame_pool,
            session,
            event_token,
            current_size: size,
            notify,
            closed,
            latest_gpu_tex,
            borderless_active,
        })
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    /// Wait up to `timeout` for a fresh WGC GPU frame (zero CPU copy; stays in D3D11 VRAM).
    /// Always drains queued frames so latency stays minimal.
    pub fn acquire_frame(&mut self, timeout: Duration) -> Result<Option<WgcFrame>> {
        if self.is_closed() {
            anyhow::bail!("WGC 目标窗口已关闭");
        }

        let t0 = Instant::now();
        let mut freshest = None;

        // First drain any already queued frames immediately.
        while let Ok(frame) = self.frame_pool.TryGetNextFrame() {
            freshest = Some(frame);
        }

        if freshest.is_none() {
            let (lock, cv) = &*self.notify;
            let mut ready = lock.lock();
            if !*ready {
                let _ = cv.wait_for(&mut ready, timeout);
            }
            *ready = false;
            drop(ready);

            while let Ok(frame) = self.frame_pool.TryGetNextFrame() {
                freshest = Some(frame);
            }
        }

        if let Some(frame) = freshest {
            let content_size = frame.ContentSize().unwrap_or(self.current_size);
            let surface = frame.Surface().context("获取 WGC frame Surface 失败")?;
            let access: IDirect3DDxgiInterfaceAccess = surface
                .cast()
                .context("转换 IDirect3DDxgiInterfaceAccess 失败")?;
            let src_tex: ID3D11Texture2D = unsafe { access.GetInterface() }
                .context("从 WGC Surface 提取 ID3D11Texture2D 失败")?;

            let mut src_desc = D3D11_TEXTURE2D_DESC::default();
            unsafe { src_tex.GetDesc(&mut src_desc) };

            let w = (content_size.Width.max(1) as u32).min(src_desc.Width);
            let h = (content_size.Height.max(1) as u32).min(src_desc.Height);

            if content_size.Width < 1 || content_size.Height < 1 {
                return Ok(None);
            }
            if content_size.Width != self.current_size.Width
                || content_size.Height != self.current_size.Height
            {
                drop(src_tex);
                drop(access);
                drop(surface);
                frame.Close()?;
                drop(frame);
                self.frame_pool.Recreate(
                    &self.d3d.winrt_device,
                    DirectXPixelFormat::B8G8R8A8UIntNormalized,
                    2,
                    content_size,
                )?;
                self.current_size = content_size;
                self.latest_gpu_tex = None;
                return Ok(None);
            }
            if src_desc.BindFlags
                & windows::Win32::Graphics::Direct3D11::D3D11_BIND_SHADER_RESOURCE.0 as u32
                != 0
            {
                return Ok(Some(WgcFrame {
                    lease: Some(frame),
                    texture: src_tex,
                    width: w,
                    height: h,
                    is_new: true,
                    capture_ms: t0.elapsed().as_secs_f32() * 1000.,
                }));
            }
            let dst_tex = match &self.latest_gpu_tex {
                Some(t) => {
                    let mut d = D3D11_TEXTURE2D_DESC::default();
                    unsafe { t.GetDesc(&mut d) };
                    if d.Width == w && d.Height == h {
                        t.clone()
                    } else {
                        let nt = self.d3d.create_srv_texture_bgra(w, h)?;
                        self.latest_gpu_tex = Some(nt.clone());
                        nt
                    }
                }
                None => {
                    let nt = self.d3d.create_srv_texture_bgra(w, h)?;
                    self.latest_gpu_tex = Some(nt.clone());
                    nt
                }
            };

            // Fast GPU-to-GPU VRAM copy into our SRV-bound texture (releases WGC pool buffer immediately).
            let src_box = D3D11_BOX {
                left: 0,
                top: 0,
                front: 0,
                right: w,
                bottom: h,
                back: 1,
            };
            unsafe {
                self.d3d.context.CopySubresourceRegion(
                    &dst_tex,
                    0,
                    0,
                    0,
                    0,
                    &src_tex,
                    0,
                    Some(&src_box),
                );
            }
            drop(frame);

            let capture_ms = t0.elapsed().as_secs_f32() * 1000.0;
            return Ok(Some(WgcFrame {
                lease: None,
                texture: dst_tex,
                width: w,
                height: h,
                is_new: true,
                capture_ms,
            }));
        }

        Ok(None)
    }
}

impl Drop for WgcWindowCapturer {
    fn drop(&mut self) {
        let _ = self.frame_pool.RemoveFrameArrived(self.event_token);
        let _ = self.session.Close();
        let _ = self.frame_pool.Close();
    }
}
