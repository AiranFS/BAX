// 移植自 lastseen-rs/crates/capture/src/d3d.rs，来源与改动见扩展 NOTICE.md。
use anyhow::{Context, Result};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_SHADER_RESOURCE, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext,
    ID3D11Multithread, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Direct3D11::CreateDirect3D11DeviceFromDXGIDevice;
use windows::core::Interface;

/// Shared hardware D3D11 device used across WGC capture and Compute Shader vision zero-copy.
#[derive(Clone)]
pub struct SharedD3DDevice {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    pub dxgi_device: IDXGIDevice,
    pub winrt_device: IDirect3DDevice,
}

impl SharedD3DDevice {
    pub fn new() -> Result<Self> {
        let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
        let mut device: Option<ID3D11Device> = None;
        let mut context: Option<ID3D11DeviceContext> = None;

        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                windows::Win32::Foundation::HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
            .context("创建硬件 D3D11 设备失败")?;
        }

        let device = device.context("D3D11CreateDevice 未返回设备")?;
        let context = context.context("D3D11CreateDevice 未返回设备上下文")?;

        if let Ok(mt) = context.cast::<ID3D11Multithread>() {
            unsafe {
                let _ = mt.SetMultithreadProtected(true);
            }
        }

        let dxgi_device: IDXGIDevice = device.cast().context("获取 IDXGIDevice 失败")?;
        let inspectable = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi_device) }
            .context("创建 WinRT IDirect3DDevice 失败")?;
        let winrt_device: IDirect3DDevice = inspectable
            .cast()
            .context("转换 IDirect3DDevice 接口失败")?;

        Ok(Self {
            device,
            context,
            dxgi_device,
            winrt_device,
        })
    }

    pub fn create_srv_texture_bgra(&self, width: u32, height: u32) -> Result<ID3D11Texture2D> {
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
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut tex: Option<ID3D11Texture2D> = None;
        unsafe {
            self.device
                .CreateTexture2D(&desc, None, Some(&mut tex))
                .context("创建 BGRA SRV 纹理失败")?;
        }
        tex.context("CreateTexture2D 返回空")
    }

    /// On-demand readback of a BGRA GPU texture into RGBA8 CPU pixels (used only for GUI snapshot preview).
    pub fn readback_texture_rgba(&self, src: &ID3D11Texture2D) -> Result<(u32, u32, Vec<u8>)> {
        let mut src_desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { src.GetDesc(&mut src_desc) };
        let w = src_desc.Width;
        let h = src_desc.Height;

        let staging_desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: src_desc.Format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut staging: Option<ID3D11Texture2D> = None;
        unsafe {
            self.device
                .CreateTexture2D(&staging_desc, None, Some(&mut staging))
                .context("创建快照 Staging 纹理失败")?;
        }
        let staging = staging.context("Staging 纹理为空")?;

        unsafe {
            self.context.CopyResource(&staging, src);
        }

        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe {
            self.context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .context("映射快照纹理失败")?;
        }

        let pitch = mapped.RowPitch as usize;
        let mut rgba = vec![0u8; (w as usize) * (h as usize) * 4];
        unsafe {
            let base = mapped.pData as *const u8;
            for y in 0..(h as usize) {
                let row = core::slice::from_raw_parts(base.add(y * pitch), (w as usize) * 4);
                let dst = &mut rgba[y * (w as usize) * 4..(y + 1) * (w as usize) * 4];
                for x in 0..(w as usize) {
                    let i = x * 4;
                    dst[i] = row[i + 2];
                    dst[i + 1] = row[i + 1];
                    dst[i + 2] = row[i];
                    dst[i + 3] = 255;
                }
            }
            self.context.Unmap(&staging, 0);
        }

        Ok((w, h, rgba))
    }
}
