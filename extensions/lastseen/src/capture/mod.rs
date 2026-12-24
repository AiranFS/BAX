// 移植自 lastseen-rs/crates/capture/src/lib.rs，来源与改动见扩展 NOTICE.md。
pub mod d3d;
pub mod dxgi;
pub mod wgc;
pub mod window;

pub use d3d::SharedD3DDevice;
pub use dxgi::DxgiFallbackCapturer;
pub use wgc::WgcWindowCapturer;
pub use window::{ensure_per_monitor_dpi_aware, find_game_window, query_window_geometry};

use crate::common::{CaptureConfig, WindowGeometry};
use anyhow::Result;
use std::time::Duration;
use tracing::{info, warn};
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureBackendKind {
    WgcWindow,
    DxgiFallback,
}

impl CaptureBackendKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::WgcWindow => "WGC",
            Self::DxgiFallback => "DXGI",
        }
    }
}

pub struct CapturedGpuFrame {
    pub lease: Option<windows::Graphics::Capture::Direct3D11CaptureFrame>,
    pub texture: ID3D11Texture2D,
    pub width: u32,
    pub height: u32,
    pub is_new: bool,
    pub capture_ms: f32,
    pub backend: CaptureBackendKind,
    pub wgc_borderless: bool,
}

enum BackendImpl {
    Wgc(WgcWindowCapturer),
    Dxgi(DxgiFallbackCapturer),
}

/// Unified GPU zero-copy capturer: prefers WGC window capture (zero overlay self-capture),
/// automatically falls back to DXGI Desktop Duplication if WGC fails.
pub struct UnifiedCapturer {
    backend: BackendImpl,
    dxgi_timeout_ms: u32,
}

impl UnifiedCapturer {
    pub fn open(d3d: SharedD3DDevice, geom: &WindowGeometry, cfg: &CaptureConfig) -> Result<Self> {
        let prefer_dxgi = cfg.backend.eq_ignore_ascii_case("dxgi");
        if !prefer_dxgi {
            match WgcWindowCapturer::new(d3d.clone(), geom.hwnd_raw, cfg.borderless_wgc) {
                Ok(wgc) => {
                    info!(
                        "窗口捕获已绑定 WGC: hwnd=0x{:X} ({}x{}), borderless={}",
                        geom.hwnd_raw, geom.width, geom.height, wgc.borderless_active
                    );
                    return Ok(Self {
                        backend: BackendImpl::Wgc(wgc),
                        dxgi_timeout_ms: cfg.dxgi_timeout_ms,
                    });
                }
                Err(e) => {
                    if cfg.backend.eq_ignore_ascii_case("wgc") {
                        return Err(e);
                    }
                    warn!("WGC 初始化失败，自动回退至 DXGI Desktop Duplication: {e}");
                }
            }
        }

        let dxgi = DxgiFallbackCapturer::new(d3d, geom)?;
        info!(
            "窗口捕获已回退 DXGI Desktop Duplication: hwnd=0x{:X} ({}x{})",
            geom.hwnd_raw, geom.width, geom.height
        );
        Ok(Self {
            backend: BackendImpl::Dxgi(dxgi),
            dxgi_timeout_ms: cfg.dxgi_timeout_ms,
        })
    }

    #[cfg(test)]
    pub fn backend_kind(&self) -> CaptureBackendKind {
        match self.backend {
            BackendImpl::Wgc(_) => CaptureBackendKind::WgcWindow,
            BackendImpl::Dxgi(_) => CaptureBackendKind::DxgiFallback,
        }
    }

    #[cfg(test)]
    pub fn is_wgc_borderless(&self) -> bool {
        match &self.backend {
            BackendImpl::Wgc(w) => w.borderless_active,
            BackendImpl::Dxgi(_) => false,
        }
    }

    pub fn acquire_gpu_frame(
        &mut self,
        geom: &WindowGeometry,
        timeout: Duration,
    ) -> Result<Option<CapturedGpuFrame>> {
        match &mut self.backend {
            BackendImpl::Wgc(w) => Ok(w.acquire_frame(timeout)?.map(|f| CapturedGpuFrame {
                texture: f.texture,
                width: f.width,
                height: f.height,
                is_new: f.is_new,
                capture_ms: f.capture_ms,
                lease: f.lease,
                backend: CaptureBackendKind::WgcWindow,
                wgc_borderless: w.borderless_active,
            })),
            BackendImpl::Dxgi(d) => {
                Ok(d.acquire_frame(geom, self.dxgi_timeout_ms)?
                    .map(|f| CapturedGpuFrame {
                        texture: f.texture,
                        width: f.width,
                        height: f.height,
                        is_new: f.is_new,
                        capture_ms: f.capture_ms,
                        lease: None,
                        backend: CaptureBackendKind::DxgiFallback,
                        wgc_borderless: false,
                    }))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::WindowConfig;

    #[test]
    #[ignore = "需要本地参考数据或硬件 D3D11 设备"]
    fn shared_d3d_device_initializes() {
        let d3d = SharedD3DDevice::new().expect("Hardware D3D11 device should initialize");
        let tex = d3d
            .create_srv_texture_bgra(64, 64)
            .expect("Should allocate 64x64 BGRA SRV texture");
        let (w, h, rgba) = d3d
            .readback_texture_rgba(&tex)
            .expect("Should read back staging texture");
        assert_eq!((w, h), (64, 64));
        assert_eq!(rgba.len(), 64 * 64 * 4);
    }

    #[test]
    #[ignore = "requires an active game window"]
    fn live_wgc_smoke_if_game_running() {
        let wcfg = WindowConfig::default();
        let geom = find_game_window(&wcfg).expect("BrokenArrow 必须在运行");
        let d3d = SharedD3DDevice::new().expect("D3D11 init");
        let mut cap = UnifiedCapturer::open(
            d3d.clone(),
            &geom,
            &CaptureConfig {
                backend: "wgc".into(),
                ..Default::default()
            },
        )
        .expect("WGC open");
        assert_eq!(cap.backend_kind(), CaptureBackendKind::WgcWindow);
        assert!(
            cap.is_wgc_borderless(),
            "Build 26100 should support borderless WGC"
        );
        let mut got = None;
        for _ in 0..8 {
            if let Some(f) = cap
                .acquire_gpu_frame(&geom, Duration::from_millis(120))
                .expect("acquire frame")
                && f.is_new
            {
                got = Some(f);
                break;
            }
        }
        let frame = got.expect("Should receive live WGC GPU frame from BrokenArrow");
        assert_eq!(frame.width, geom.width);
        assert_eq!(frame.height, geom.height);
        let (rw, rh, rgba) = d3d.readback_texture_rgba(&frame.texture).expect("readback");
        assert_eq!((rw, rh), (geom.width, geom.height));
        let luma_sum: u64 = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .step_by(257)
            .map(|b| b[0] as u64 + b[1] as u64 + b[2] as u64)
            .sum();
        assert!(luma_sum > 0, "Captured WGC frame must be non-black");
    }
}
