// 移植自 lastseen-rs/crates/capture/src/dxgi.rs，来源与改动见扩展 NOTICE.md。
use crate::capture::d3d::SharedD3DDevice;
use crate::capture::window::ensure_per_monitor_dpi_aware;
use crate::common::WindowGeometry;
use anyhow::{Context, Result};
use std::time::Instant;
use windows::Win32::Graphics::Direct3D11::{D3D11_BOX, D3D11_TEXTURE2D_DESC, ID3D11Texture2D};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::{
    DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO, DXGI_OUTPUT_DESC, IDXGIAdapter, IDXGIOutput,
    IDXGIOutput1, IDXGIOutput5, IDXGIOutputDuplication, IDXGIResource,
};
use windows::core::Interface;

pub struct DxgiFrame {
    pub texture: ID3D11Texture2D,
    pub width: u32,
    pub height: u32,
    pub is_new: bool,
    pub capture_ms: f32,
}

/// DXGI Desktop Duplication capturer.
/// Caller MUST supply previous frame overlay dirty rects to motion estimation exclusion mask!
pub struct DxgiFallbackCapturer {
    d3d: SharedD3DDevice,
    duplication: IDXGIOutputDuplication,
    output_left: i32,
    output_top: i32,
    output_width: u32,
    output_height: u32,
    crop_tex: Option<ID3D11Texture2D>,
}

fn overlap_area([ax1, ay1, ax2, ay2]: [i32; 4], [bx1, by1, bx2, by2]: [i32; 4]) -> i64 {
    let w = (ax2.min(bx2) - ax1.max(bx1)).max(0) as i64;
    let h = (ay2.min(by2) - ay1.max(by1)).max(0) as i64;
    w * h
}

fn open_duplication(output: &IDXGIOutput, d3d: &SharedD3DDevice) -> Result<IDXGIOutputDuplication> {
    let formats = [DXGI_FORMAT_B8G8R8A8_UNORM];
    let err1 = if let Ok(out5) = output.cast::<IDXGIOutput5>() {
        match unsafe { out5.DuplicateOutput1(&d3d.device, 0, &formats) } {
            Ok(dup) => return Ok(dup),
            Err(e) => Some(e),
        }
    } else {
        None
    };

    let out1: IDXGIOutput1 = output.cast().context("转换 IDXGIOutput1 失败")?;
    match unsafe { out1.DuplicateOutput(&d3d.device) } {
        Ok(dup) => Ok(dup),
        Err(err0) => {
            if let Some(e1) = err1 {
                Err(anyhow::anyhow!(
                    "DuplicateOutput1 失败 ({e1}); 回退 DuplicateOutput 失败 ({err0})"
                ))
            } else {
                Err(anyhow::anyhow!("DuplicateOutput 失败 ({err0})"))
            }
        }
    }
}

impl DxgiFallbackCapturer {
    pub fn new(d3d: SharedD3DDevice, geom: &WindowGeometry) -> Result<Self> {
        ensure_per_monitor_dpi_aware();

        let adapter: IDXGIAdapter =
            unsafe { d3d.dxgi_device.GetAdapter() }.context("获取 IDXGIAdapter 失败")?;
        let adapter_name = unsafe { adapter.GetDesc() }
            .map(|d| {
                let len = d
                    .Description
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(d.Description.len());
                String::from_utf16_lossy(&d.Description[..len])
            })
            .unwrap_or_else(|_| "unknown".into());

        let wx1 = geom.client_x;
        let wy1 = geom.client_y;
        let wx2 = geom.client_x.saturating_add(geom.width as i32);
        let wy2 = geom.client_y.saturating_add(geom.height as i32);
        let cx = wx1 + (geom.width as i32) / 2;
        let cy = wy1 + (geom.height as i32) / 2;

        let mut chosen: Option<(u32, IDXGIOutput, DXGI_OUTPUT_DESC)> = None;
        let mut best_overlap: Option<(i64, u32, IDXGIOutput, DXGI_OUTPUT_DESC)> = None;
        let mut idx = 0u32;
        while let Ok(output) = unsafe { adapter.EnumOutputs(idx) } {
            let desc = unsafe { output.GetDesc() }.context("GetDesc 失败")?;
            if desc.AttachedToDesktop.as_bool() {
                let r = desc.DesktopCoordinates;
                if cx >= r.left && cx < r.right && cy >= r.top && cy < r.bottom {
                    chosen = Some((idx, output, desc));
                    break;
                }
                let area = overlap_area([wx1, wy1, wx2, wy2], [r.left, r.top, r.right, r.bottom]);
                if area > 0 && best_overlap.as_ref().is_none_or(|b| area > b.0) {
                    best_overlap = Some((area, idx, output, desc));
                }
            }
            idx += 1;
        }

        let (out_idx, output, desc) = chosen
            .or_else(|| best_overlap.map(|(_, i, o, d)| (i, o, d)))
            .with_context(|| {
                format!(
                    "未找到包含客户区 ({wx1},{wy1})-({wx2},{wy2}) 的 DXGI 显示输出 (adapter={adapter_name}, scanned={idx})"
                )
            })?;

        let duplication = open_duplication(&output, &d3d).with_context(|| {
            format!(
                "DXGI 输出复制失败，adapter={adapter_name}，输出 {out_idx}，桌面 {:?}，客户区 ({}, {}) {}×{}，D3D {:?}",
                desc.DesktopCoordinates,
                geom.client_x,
                geom.client_y,
                geom.width,
                geom.height,
                unsafe { d3d.device.GetFeatureLevel() }
            )
        })?;

        let r = desc.DesktopCoordinates;
        let ow = (r.right - r.left).max(1) as u32;
        let oh = (r.bottom - r.top).max(1) as u32;

        Ok(Self {
            d3d,
            duplication,
            output_left: r.left,
            output_top: r.top,
            output_width: ow,
            output_height: oh,
            crop_tex: None,
        })
    }

    pub fn acquire_frame(
        &mut self,
        geom: &WindowGeometry,
        timeout_ms: u32,
    ) -> Result<Option<DxgiFrame>> {
        let t0 = Instant::now();
        let available = geom.client_x >= self.output_left
            && geom.client_y >= self.output_top
            && geom.client_x as i64 + geom.width as i64
                <= self.output_left as i64 + self.output_width as i64
            && geom.client_y as i64 + geom.height as i64
                <= self.output_top as i64 + self.output_height as i64;
        anyhow::ensure!(available, "客户区离开选定显示输出，等待重新选择");
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource: Option<IDXGIResource> = None;

        match unsafe {
            self.duplication
                .AcquireNextFrame(timeout_ms, &mut info, &mut resource)
        } {
            Ok(()) => {
                struct Release<'a>(&'a IDXGIOutputDuplication);
                impl Drop for Release<'_> {
                    fn drop(&mut self) {
                        unsafe {
                            let _ = self.0.ReleaseFrame();
                        }
                    }
                }
                let _release = Release(&self.duplication);

                let res = resource.context("DXGI AcquireNextFrame 未返回资源")?;
                let desktop_tex: ID3D11Texture2D =
                    res.cast().context("DXGI 资源转 Texture2D 失败")?;
                let mut desk_desc = D3D11_TEXTURE2D_DESC::default();
                unsafe { desktop_tex.GetDesc(&mut desk_desc) };
                let avail_w = self.output_width.min(desk_desc.Width).max(1);
                let avail_h = self.output_height.min(desk_desc.Height).max(1);

                let rel_x = (geom.client_x - self.output_left).clamp(0, avail_w as i32 - 1) as u32;
                let rel_y = (geom.client_y - self.output_top).clamp(0, avail_h as i32 - 1) as u32;
                let w = geom.width.min(avail_w.saturating_sub(rel_x)).max(1);
                let h = geom.height.min(avail_h.saturating_sub(rel_y)).max(1);

                let dst = match &self.crop_tex {
                    Some(t) => {
                        let mut d = D3D11_TEXTURE2D_DESC::default();
                        unsafe { t.GetDesc(&mut d) };
                        if d.Width == w && d.Height == h {
                            t.clone()
                        } else {
                            let nt = self.d3d.create_srv_texture_bgra(w, h)?;
                            self.crop_tex = Some(nt.clone());
                            nt
                        }
                    }
                    None => {
                        let nt = self.d3d.create_srv_texture_bgra(w, h)?;
                        self.crop_tex = Some(nt.clone());
                        nt
                    }
                };

                let src_box = D3D11_BOX {
                    left: rel_x,
                    top: rel_y,
                    front: 0,
                    right: rel_x + w,
                    bottom: rel_y + h,
                    back: 1,
                };
                unsafe {
                    self.d3d.context.CopySubresourceRegion(
                        &dst,
                        0,
                        0,
                        0,
                        0,
                        &desktop_tex,
                        0,
                        Some(&src_box),
                    );
                }

                Ok(Some(DxgiFrame {
                    texture: dst,
                    width: w,
                    height: h,
                    is_new: true,
                    capture_ms: t0.elapsed().as_secs_f32() * 1000.0,
                }))
            }
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => Ok(None),
            Err(e) => Err(anyhow::anyhow!("DXGI AcquireNextFrame 异常: {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "需要本机交互桌面与硬件 D3D11 设备"]
    fn dxgi_desktop_duplication_smoke() {
        ensure_per_monitor_dpi_aware();
        let d3d = SharedD3DDevice::new().expect("SharedD3DDevice::new");
        let adapter: IDXGIAdapter = unsafe { d3d.dxgi_device.GetAdapter() }.expect("GetAdapter");
        let mut idx = 0u32;
        while let Ok(out) = unsafe { adapter.EnumOutputs(idx) } {
            let desc = unsafe { out.GetDesc() }.expect("GetDesc");
            let r = desc.DesktopCoordinates;
            eprintln!(
                "output[{idx}]: attached={} rect=({},{})-({},{})",
                desc.AttachedToDesktop.as_bool(),
                r.left,
                r.top,
                r.right,
                r.bottom
            );
            if desc.AttachedToDesktop.as_bool() {
                let geom = WindowGeometry {
                    client_x: r.left,
                    client_y: r.top,
                    width: (r.right - r.left).max(1) as u32,
                    height: (r.bottom - r.top).max(1) as u32,
                    ..Default::default()
                };
                let mut cap = DxgiFallbackCapturer::new(d3d.clone(), &geom)
                    .expect("DxgiFallbackCapturer::new");
                let frame = cap.acquire_frame(&geom, 100).expect("acquire_frame");
                eprintln!("acquire_frame result: has_frame={}", frame.is_some());
                return;
            }
            idx += 1;
        }
        panic!("未找到 AttachedToDesktop 输出");
    }
}
