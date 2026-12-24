// 移植自 lastseen-rs/crates/overlay/src/graphics.rs，来源与改动见扩展 NOTICE.md。
use crate::common::RenderScene;
use crate::overlay::{paint::Painter, window::View};
use std::time::Instant;
use windows::{
    Win32::{
        Foundation::{E_FAIL, HMODULE, HWND, S_OK},
        Graphics::{
            Direct2D::{Common::*, *},
            Direct3D::{D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP},
            Direct3D11::*,
            DirectComposition::*,
            Dxgi::{Common::*, *},
        },
    },
    core::{Interface, Result},
};

fn device(driver: D3D_DRIVER_TYPE) -> Result<ID3D11Device> {
    let mut device = None;
    unsafe {
        D3D11CreateDevice(
            None,
            driver,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )?;
    }
    device.ok_or_else(|| E_FAIL.into())
}

/// Lives entirely on the thread that owns the HWND and single-threaded D2D factory.
pub(crate) struct Graphics {
    painter: Painter,
    context: ID2D1DeviceContext,
    _target: IDCompositionTarget,
    _composition: IDCompositionDevice,
    swap: IDXGISwapChain1,
    size: (u32, u32),
}

impl Graphics {
    pub fn new(hwnd: HWND, view: View) -> Result<Self> {
        let d3d = device(D3D_DRIVER_TYPE_HARDWARE).or_else(|err| {
            tracing::warn!(%err, "D3D11 硬件设备创建失败，尝试 WARP");
            device(D3D_DRIVER_TYPE_WARP)
        })?;
        unsafe {
            let dxgi: IDXGIDevice = d3d.cast()?;
            dxgi.cast::<IDXGIDevice1>()?.SetMaximumFrameLatency(1)?;
            let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: view.width,
                Height: view.height,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                ..Default::default()
            };
            let swap = factory.CreateSwapChainForComposition(&d3d, &desc, None)?;
            let d2d: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let context = d2d
                .CreateDevice(&dxgi)?
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            context.SetDpi(96.0, 96.0);
            context.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            context.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            Self::bind(&context, &swap)?;
            let painter = Painter::new(&context, &d2d)?;

            let composition: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
            let target = composition.CreateTargetForHwnd(hwnd, true)?;
            let root = composition.CreateVisual()?;
            root.SetContent(&swap)?;
            target.SetRoot(&root)?;
            composition.Commit()?;
            Ok(Self {
                painter,
                context,
                _target: target,
                _composition: composition,
                swap,
                size: (view.width, view.height),
            })
        }
    }

    fn bind(context: &ID2D1DeviceContext, swap: &IDXGISwapChain1) -> Result<()> {
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            ..Default::default()
        };
        unsafe {
            let surface: IDXGISurface = swap.GetBuffer(0)?;
            let bitmap = context.CreateBitmapFromDxgiSurface(&surface, Some(&props))?;
            context.SetTarget(&bitmap);
        }
        Ok(())
    }

    pub fn draw(&mut self, scene: &RenderScene, view: View, elapsed: f32) -> Result<Vec<[f32; 4]>> {
        unsafe {
            if self.size != (view.width, view.height) {
                // The target is the only outstanding reference to buffer zero.
                self.context.SetTarget(None);
                self.swap.ResizeBuffers(
                    0,
                    view.width,
                    view.height,
                    DXGI_FORMAT_UNKNOWN,
                    DXGI_SWAP_CHAIN_FLAG(0),
                )?;
                Self::bind(&self.context, &self.swap)?;
                self.size = (view.width, view.height);
            }
            self.context.BeginDraw();
            self.context.Clear(Some(&D2D1_COLOR_F::default()));
            let result = self.painter.paint(&self.context, scene, view, elapsed);
            // Always pair BeginDraw and EndDraw, including a failed path or text layout.
            self.context.EndDraw(None, None)?;
            result
        }
    }

    pub fn present(&self) -> Result<Option<f32>> {
        let start = Instant::now();
        let status = unsafe { self.swap.Present(0, DXGI_PRESENT(0)) };
        let ms = start.elapsed().as_secs_f32() * 1000.0;
        status.ok()?;
        // Non-error DXGI statuses (e.g. DXGI_STATUS_OCCLUDED) are not submissions.
        Ok((status == S_OK).then_some(ms))
    }
}
