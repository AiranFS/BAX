// 移植自 lastseen-rs/crates/vision/src/gpu_cs.rs，来源与改动见扩展 NOTICE.md。
use crate::capture::SharedD3DDevice;
use crate::common::AppConfig;
use anyhow::{Context, Result};
use bytemuck::{Pod, Zeroable};
use std::time::Instant;
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::{D3D_SRV_DIMENSION_TEXTURE2D, ID3DBlob};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_SHADER_RESOURCE, D3D11_BIND_UNORDERED_ACCESS, D3D11_BOX,
    D3D11_BUFFER_DESC, D3D11_CPU_ACCESS_READ, D3D11_CPU_ACCESS_WRITE, D3D11_MAP_READ,
    D3D11_MAP_WRITE_DISCARD, D3D11_MAPPED_SUBRESOURCE, D3D11_RESOURCE_MISC_BUFFER_STRUCTURED,
    D3D11_SHADER_RESOURCE_VIEW_DESC, D3D11_SUBRESOURCE_DATA, D3D11_TEX2D_SRV, D3D11_TEXTURE2D_DESC,
    D3D11_UAV_DIMENSION_BUFFER, D3D11_UAV_DIMENSION_TEXTURE2D, D3D11_UNORDERED_ACCESS_VIEW_DESC,
    D3D11_USAGE_DEFAULT, D3D11_USAGE_DYNAMIC, D3D11_USAGE_STAGING, ID3D11Buffer,
    ID3D11ComputeShader, ID3D11ShaderResourceView, ID3D11Texture2D, ID3D11UnorderedAccessView,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R8_UNORM, DXGI_FORMAT_R32_UINT, DXGI_FORMAT_UNKNOWN,
    DXGI_SAMPLE_DESC,
};
use windows::core::PCSTR;

pub const TILE_SIZE: u32 = 16;
pub const MAX_WARM_BANDS: usize = 6;
// 4 个内建区、16 个自定义区、10 个头像和 1 个比分区。信息窗另存于 InfoRect。
pub const MAX_HUD_RECTS: usize = 32;
pub const MAX_OVERLAY_RECTS: usize = 128;

/// Packed R32_UINT layout emitted per pixel by GPU Compute Shader:
/// bits 0..2   : warm_band_id (0=none, 1..=6=active warm band)
/// bit  3      : is_friendly (cold spectrum)
/// bit  4      : is_minimap_frustum (green frustum inside minimap ROI)
/// bit  5      : is_allowed_3d (not in HUD exclusion / top portrait slots)
/// bit  6      : is_minimap_warm (warm band inside minimap ROI ignoring HUD exclusion)
/// bits 8..31 : RGB8，保留原始颜色用于网络图块。
#[inline]
pub fn unpack_warm_band(p: u32) -> u8 {
    (p & 0x7) as u8
}
#[inline]
pub fn unpack_is_friendly(p: u32) -> bool {
    (p & (1 << 3)) != 0
}
#[inline]
pub fn unpack_is_frustum(p: u32) -> bool {
    (p & (1 << 4)) != 0
}
#[inline]
pub fn unpack_is_allowed_3d(p: u32) -> bool {
    (p & (1 << 5)) != 0
}
#[inline]
pub fn unpack_minimap_band(p: u32) -> u8 {
    if (p & (1 << 6)) != 0 {
        (p & 0x7) as u8
    } else {
        0
    }
}
#[inline]
pub fn unpack_rgb(p: u32) -> [u8; 3] {
    let [_, r, g, b] = p.to_le_bytes();
    [r, g, b]
}
#[inline]
fn hsv(p: u32) -> (u8, u8, u8) {
    let [r, g, b] = unpack_rgb(p);
    crate::common::rgb_to_opencv_hsv(r, g, b)
}
#[inline]
pub fn unpack_h(p: u32) -> u8 {
    hsv(p).0
}
#[inline]
pub fn unpack_s(p: u32) -> u8 {
    hsv(p).1
}
#[inline]
pub fn unpack_v(p: u32) -> u8 {
    hsv(p).2
}

#[repr(C)]
#[derive(Clone, Copy, Zeroable, Pod)]
struct GpuBandParam {
    /// [lo0, hi0, lo1, hi1] in OpenCV H [0..179]; hi1 == 255 disables second range.
    ranges: [u32; 4],
    /// [min_s, min_v, enabled, pad]
    sv_flags: [u32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Zeroable, Pod)]
struct GpuVisionParams {
    width: u32,
    height: u32,
    luma_w: u32,
    luma_h: u32,
    tiles_x: u32,
    tiles_y: u32,
    num_bands: u32,
    num_hud_rects: u32,
    num_overlay_rects: u32,
    friendly_h_lo: u32,
    friendly_h_hi: u32,
    friendly_min_sv: u32,           // min_s | (min_v << 16)
    minimap_rect: [u32; 4],         // [x1, y1, x2, y2]
    friendly_topbar_rect: [u32; 4], // [x1, y1, x2, y2] excluded from friendly mask only
    bands: [GpuBandParam; MAX_WARM_BANDS],
    hud_rects: [[u32; 4]; MAX_HUD_RECTS],
    overlay_rects: [[u32; 4]; MAX_OVERLAY_RECTS],
    slots: [[u32; 4]; 11],
    info_rect: [u32; 4],
}

const VISION_HLSL: &str = r#"
Texture2D<float4> SrcTex : register(t0);
RWTexture2D<uint> PackedMask : register(u0);
RWTexture2D<unorm float> LumaDown : register(u1);
RWStructuredBuffer<uint> TileSummary : register(u2);

struct BandParam {
    uint4 ranges;   // lo0, hi0, lo1, hi1 (255 = unused)
    uint4 sv_flags; // min_s, min_v, enabled, pad
};

cbuffer VisionParams : register(b0) {
    uint Width;
    uint Height;
    uint LumaW;
    uint LumaH;
    uint TilesX;
    uint TilesY;
    uint NumBands;
    uint NumHudRects;
    uint NumOverlayRects;
    uint FriendlyHLo;
    uint FriendlyHHi;
    uint FriendlyMinSV;
    uint4 MinimapRect;
    uint4 FriendlyTopbarRect;
    BandParam Bands[6];
    uint4 HudRects[32];
    uint4 OverlayRects[128];
    uint4 Slots[11];
    uint4 InfoRect;
};

groupshared uint s_tile_warm_count;
groupshared uint s_tile_band_bits;

uint3 rgb_to_opencv_hsv(float r, float g, float b) {
    float cmax = max(r, max(g, b));
    float cmin = min(r, min(g, b));
    float delta = cmax - cmin;
    uint v = (uint)clamp(round(cmax * 255.0), 0.0, 255.0);
    uint s = (cmax > 1e-6) ? (uint)clamp(round((delta / cmax) * 255.0), 0.0, 255.0) : 0u;
    float h_deg = 0.0;
    if (delta > 1e-6) {
        if (abs(cmax - r) < 1e-6) {
            h_deg = 60.0 * fmod((g - b) / delta + 6.0, 6.0);
        } else if (abs(cmax - g) < 1e-6) {
            h_deg = 60.0 * (((b - r) / delta) + 2.0);
        } else {
            h_deg = 60.0 * (((r - g) / delta) + 4.0);
        }
    }
    uint h = (uint)clamp(round(h_deg * 0.5), 0.0, 179.0);
    return uint3(h, s, v);
}

[numthreads(16, 16, 1)]
void CSMain(uint3 dtid : SV_DispatchThreadID, uint3 gtid : SV_GroupThreadID, uint3 gid : SV_GroupID) {
    if (gtid.x == 0 && gtid.y == 0) {
        s_tile_warm_count = 0u;
        s_tile_band_bits = 0u;
    }
    GroupMemoryBarrierWithGroupSync();

    uint px = dtid.x;
    uint py = dtid.y;

    if (px < Width && py < Height) {
        float4 c = SrcTex.Load(int3(px, py, 0));
        // BGRA_UNORM reads as (r, g, b, a) in HLSL.
        uint3 hsv = rgb_to_opencv_hsv(c.r, c.g, c.b);
        uint h = hsv.x;
        uint s = hsv.y;
        uint v = hsv.z;

        bool info = px >= InfoRect.x && px < InfoRect.z && py >= InfoRect.y && py < InfoRect.w;
        bool allowed_3d = !info;
        [loop]
        for (uint i = 0; i < NumHudRects; ++i) {
            uint4 r = HudRects[i];
            if (px >= r.x && px < r.z && py >= r.y && py < r.w) {
                allowed_3d = false;
                break;
            }
        }

        bool in_minimap = !info && (px >= MinimapRect.x && px < MinimapRect.z && py >= MinimapRect.y && py < MinimapRect.w);

        uint3 original = (uint3)round(saturate(c.rgb)*255.0);
        uint best = 9217u;
        uint winner = 11u;
        [unroll] for (uint slot = 0; slot < 11u; ++slot) {
            int3 delta = int3(original) - int3(Slots[slot].xyz);
            uint dist = (uint)(delta.x*delta.x + delta.y*delta.y + delta.z*delta.z);
            if (dist < best) { best = dist; winner = slot; }
        }
        uint warm_band = winner >= 6u && winner < 11u ? winner - 5u : 0u;
        bool in_f_top = px >= FriendlyTopbarRect.x && px < FriendlyTopbarRect.z && py >= FriendlyTopbarRect.y && py < FriendlyTopbarRect.w;
        bool is_friendly = allowed_3d && !in_f_top && winner < 6u;
        bool is_frustum = in_minimap && (h >= 40u && h <= 58u && s >= 135u && v >= 145u);
        bool is_minimap_warm = in_minimap && (warm_band > 0u);

        uint effective_warm = (allowed_3d || is_minimap_warm) ? warm_band : 0u;
        uint packed = (effective_warm & 0x7u)
            | (is_friendly ? (1u << 3) : 0u)
            | (is_frustum ? (1u << 4) : 0u)
            | (allowed_3d ? (1u << 5) : 0u)
            | (is_minimap_warm ? (1u << 6) : 0u)
            | (original.r << 8)
            | (original.g << 16)
            | (original.b << 24);

        PackedMask[uint2(px, py)] = packed;

        if (allowed_3d && warm_band > 0u) {
            InterlockedAdd(s_tile_warm_count, 1u);
            InterlockedOr(s_tile_band_bits, (1u << (warm_band - 1u)));
        }
    }

    // Single-pass 640x360 box-averaged luma downsample (works for any resolution >= LumaW x LumaH).
    if (px < LumaW && py < LumaH) {
        float sx0 = ((float)px * (float)Width) / (float)LumaW;
        float sy0 = ((float)py * (float)Height) / (float)LumaH;
        float step_x = (float)Width / (float)LumaW;
        float step_y = (float)Height / (float)LumaH;

        // 2x2 stratified tap inside source footprint for crisp anti-aliased luma.
        uint x1 = min((uint)(sx0 + step_x * 0.25), Width - 1u);
        uint x2 = min((uint)(sx0 + step_x * 0.75), Width - 1u);
        uint y1 = min((uint)(sy0 + step_y * 0.25), Height - 1u);
        uint y2 = min((uint)(sy0 + step_y * 0.75), Height - 1u);

        // Zero out overlay dirty rects in DXGI fallback mode so overlay never pollutes optical flow.
        bool masked_overlay = x2 >= InfoRect.x && x1 < InfoRect.z && y2 >= InfoRect.y && y1 < InfoRect.w;

        [loop]
        for (uint k = 0; k < NumOverlayRects; ++k) {
            uint4 orct = OverlayRects[k];
            if (x2 >= orct.x && x1 < orct.z && y2 >= orct.y && y1 < orct.w) {
                masked_overlay = true;
                break;
            }
        }

        if (masked_overlay) {
            LumaDown[uint2(px, py)] = 0.0;
        } else {
            float3 c00 = SrcTex.Load(int3(x1, y1, 0)).rgb;
            float3 c10 = SrcTex.Load(int3(x2, y1, 0)).rgb;
            float3 c01 = SrcTex.Load(int3(x1, y2, 0)).rgb;
            float3 c11 = SrcTex.Load(int3(x2, y2, 0)).rgb;
            float3 avg = (c00 + c10 + c01 + c11) * 0.25;
            float luma = dot(avg, float3(0.299, 0.587, 0.114));
            LumaDown[uint2(px, py)] = saturate(luma);
        }
    }

    GroupMemoryBarrierWithGroupSync();

    if (gtid.x == 0 && gtid.y == 0 && gid.x < TilesX && gid.y < TilesY) {
        uint tile_idx = gid.y * TilesX + gid.x;
        TileSummary[tile_idx] = (s_tile_warm_count & 0xFFFFu) | ((s_tile_band_bits & 0xFFu) << 16);
    }
}
"#;

/// Top bar 10 player portrait slots (normalized [x1, y1, x2, y2]).
pub const TOP_PORTRAIT_SLOTS_NORM: [[f32; 4]; 10] = [
    [864.0 / 2560.0, 10.0 / 1440.0, 920.0 / 2560.0, 65.0 / 1440.0],
    [928.0 / 2560.0, 10.0 / 1440.0, 984.0 / 2560.0, 65.0 / 1440.0],
    [
        992.0 / 2560.0,
        10.0 / 1440.0,
        1048.0 / 2560.0,
        65.0 / 1440.0,
    ],
    [
        1056.0 / 2560.0,
        10.0 / 1440.0,
        1112.0 / 2560.0,
        65.0 / 1440.0,
    ],
    [
        1120.0 / 2560.0,
        10.0 / 1440.0,
        1176.0 / 2560.0,
        65.0 / 1440.0,
    ],
    [
        1384.0 / 2560.0,
        10.0 / 1440.0,
        1440.0 / 2560.0,
        65.0 / 1440.0,
    ],
    [
        1448.0 / 2560.0,
        10.0 / 1440.0,
        1504.0 / 2560.0,
        65.0 / 1440.0,
    ],
    [
        1512.0 / 2560.0,
        10.0 / 1440.0,
        1568.0 / 2560.0,
        65.0 / 1440.0,
    ],
    [
        1576.0 / 2560.0,
        10.0 / 1440.0,
        1632.0 / 2560.0,
        65.0 / 1440.0,
    ],
    [
        1640.0 / 2560.0,
        10.0 / 1440.0,
        1696.0 / 2560.0,
        65.0 / 1440.0,
    ],
];

/// Selective ROI patch read back from GPU PackedMask.
#[derive(Debug, Clone)]
pub struct PackedRoiPatch {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub data: Vec<u32>,
}

/// Lightweight GPU Compute Shader output read back to CPU.
#[derive(Debug, Clone)]
pub struct GpuVisionFrame {
    pub width: u32,
    pub height: u32,
    pub luma_w: u32,
    pub luma_h: u32,
    pub luma_640: Vec<u8>,
    pub tiles_x: u32,
    pub tiles_y: u32,
    pub tile_summary: Vec<u32>,
    pub roi_patches: Vec<PackedRoiPatch>,
    pub minimap_patch: Option<PackedRoiPatch>,
    pub gpu_cs_ms: f32,
    pub gpu_wall_ms: f32,
    pub readback_bytes: usize,
}

use windows::Win32::Graphics::Direct3D11::{
    D3D11_QUERY, D3D11_QUERY_DATA_TIMESTAMP_DISJOINT, D3D11_QUERY_DESC, D3D11_QUERY_TIMESTAMP,
    D3D11_QUERY_TIMESTAMP_DISJOINT, ID3D11DeviceContext, ID3D11Query,
};
struct Clock {
    disjoint: ID3D11Query,
    start: ID3D11Query,
    end: ID3D11Query,
}
impl Clock {
    fn create(d: &SharedD3DDevice) -> Result<Self> {
        let query = |kind: D3D11_QUERY| -> Result<ID3D11Query> {
            let mut q = None;
            unsafe {
                d.device.CreateQuery(
                    &D3D11_QUERY_DESC {
                        Query: kind,
                        MiscFlags: 0,
                    },
                    Some(&mut q),
                )?
            };
            q.context("缺少时间戳查询对象")
        };
        Ok(Self {
            disjoint: query(D3D11_QUERY_TIMESTAMP_DISJOINT)?,
            start: query(D3D11_QUERY_TIMESTAMP)?,
            end: query(D3D11_QUERY_TIMESTAMP)?,
        })
    }
    fn elapsed_ms(&self, c: &ID3D11DeviceContext) -> Option<f32> {
        let mut clock = D3D11_QUERY_DATA_TIMESTAMP_DISJOINT::default();
        let (mut a, mut b) = (0u64, 0u64);
        unsafe {
            c.GetData(
                &self.disjoint,
                Some(std::ptr::from_mut(&mut clock).cast()),
                std::mem::size_of_val(&clock) as u32,
                1,
            )
            .ok()?;
            c.GetData(&self.start, Some(std::ptr::from_mut(&mut a).cast()), 8, 1)
                .ok()?;
            c.GetData(&self.end, Some(std::ptr::from_mut(&mut b).cast()), 8, 1)
                .ok()?;
        }
        if clock.Disjoint.as_bool() || clock.Frequency == 0 || a == 0 || b <= a {
            return None;
        }
        Some(((b - a) as f64 * 1000. / clock.Frequency as f64) as f32)
    }
}
pub struct GpuVisionPipeline {
    clock: Clock,
    d3d: SharedD3DDevice,
    shader: ID3D11ComputeShader,
    cbuffer: ID3D11Buffer,
    width: u32,
    height: u32,
    luma_w: u32,
    luma_h: u32,
    tiles_x: u32,
    tiles_y: u32,
    packed_tex: Option<ID3D11Texture2D>,
    packed_uav: Option<ID3D11UnorderedAccessView>,
    packed_staging: Option<ID3D11Texture2D>,
    luma_tex: Option<ID3D11Texture2D>,
    luma_uav: Option<ID3D11UnorderedAccessView>,
    luma_staging: Option<ID3D11Texture2D>,
    tile_buf: Option<ID3D11Buffer>,
    tile_uav: Option<ID3D11UnorderedAccessView>,
    tile_staging: Option<ID3D11Buffer>,
}

fn minimap_readback(detect: bool, enabled: bool, rect: [u32; 4]) -> Option<[u32; 4]> {
    let [l, t, r, b] = rect;
    (detect && enabled && r > l + 32 && b > t + 32).then_some(rect)
}

impl GpuVisionPipeline {
    pub fn new(d3d: SharedD3DDevice) -> Result<Self> {
        let mut code_blob: Option<ID3DBlob> = None;
        let mut err_blob: Option<ID3DBlob> = None;

        unsafe {
            let hr = D3DCompile(
                VISION_HLSL.as_ptr() as *const core::ffi::c_void,
                VISION_HLSL.len(),
                PCSTR::null(),
                None,
                None,
                windows::core::s!("CSMain"),
                windows::core::s!("cs_5_0"),
                0,
                0,
                &mut code_blob,
                Some(&mut err_blob),
            );
            if let Err(e) = hr {
                let msg = err_blob
                    .as_ref()
                    .map(|b| {
                        let ptr = b.GetBufferPointer() as *const u8;
                        let len = b.GetBufferSize();
                        String::from_utf8_lossy(core::slice::from_raw_parts(ptr, len)).into_owned()
                    })
                    .unwrap_or_default();
                anyhow::bail!("D3DCompile HLSL Compute Shader 失败: {e} | {msg}");
            }
        }

        let blob = code_blob.context("HLSL 编译字节码为空")?;
        let bytecode = unsafe {
            core::slice::from_raw_parts(blob.GetBufferPointer() as *const u8, blob.GetBufferSize())
        };

        let mut shader: Option<ID3D11ComputeShader> = None;
        unsafe {
            d3d.device
                .CreateComputeShader(bytecode, None, Some(&mut shader))
                .context("CreateComputeShader 失败")?;
        }
        let shader = shader.context("CreateComputeShader 返回空")?;

        let cb_size = core::mem::size_of::<GpuVisionParams>().div_ceil(16) * 16;
        let cb_desc = D3D11_BUFFER_DESC {
            ByteWidth: cb_size as u32,
            Usage: D3D11_USAGE_DYNAMIC,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
            MiscFlags: 0,
            StructureByteStride: 0,
        };
        let mut cbuffer: Option<ID3D11Buffer> = None;
        unsafe {
            d3d.device
                .CreateBuffer(&cb_desc, None, Some(&mut cbuffer))
                .context("创建 CS ConstantBuffer 失败")?;
        }
        let cbuffer = cbuffer.context("ConstantBuffer 为空")?;

        Ok(Self {
            clock: Clock::create(&d3d)?,
            d3d,
            shader,
            cbuffer,
            width: 0,
            height: 0,
            luma_w: 640,
            luma_h: 360,
            tiles_x: 0,
            tiles_y: 0,
            packed_tex: None,
            packed_uav: None,
            packed_staging: None,
            luma_tex: None,
            luma_uav: None,
            luma_staging: None,
            tile_buf: None,
            tile_uav: None,
            tile_staging: None,
        })
    }

    fn ensure_resources(
        &mut self,
        width: u32,
        height: u32,
        luma_w: u32,
        luma_h: u32,
    ) -> Result<()> {
        if self.width == width
            && self.height == height
            && self.luma_w == luma_w
            && self.luma_h == luma_h
            && self.packed_tex.is_some()
        {
            return Ok(());
        }

        let tiles_x = width.div_ceil(TILE_SIZE);
        let tiles_y = height.div_ceil(TILE_SIZE);
        let tile_count = tiles_x * tiles_y;

        // 1. PackedMask R32_UINT GPU + staging
        let packed_desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R32_UINT,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_UNORDERED_ACCESS.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut packed_tex: Option<ID3D11Texture2D> = None;
        unsafe {
            self.d3d
                .device
                .CreateTexture2D(&packed_desc, None, Some(&mut packed_tex))
                .context("创建 PackedMask GPU 纹理失败")?;
        }
        let packed_tex = packed_tex.context("PackedMask 为空")?;

        let uav_desc = D3D11_UNORDERED_ACCESS_VIEW_DESC {
            Format: DXGI_FORMAT_R32_UINT,
            ViewDimension: D3D11_UAV_DIMENSION_TEXTURE2D,
            Anonymous: Default::default(),
        };
        let mut packed_uav: Option<ID3D11UnorderedAccessView> = None;
        unsafe {
            self.d3d
                .device
                .CreateUnorderedAccessView(&packed_tex, Some(&uav_desc), Some(&mut packed_uav))
                .context("创建 PackedMask UAV 失败")?;
        }

        let mut packed_stage_desc = packed_desc;
        packed_stage_desc.Usage = D3D11_USAGE_STAGING;
        packed_stage_desc.BindFlags = 0;
        packed_stage_desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        let mut packed_staging: Option<ID3D11Texture2D> = None;
        unsafe {
            self.d3d
                .device
                .CreateTexture2D(&packed_stage_desc, None, Some(&mut packed_staging))
                .context("创建 PackedMask Staging 失败")?;
        }

        // 2. LumaDown 640x360 R8_UNORM GPU + staging
        let luma_desc = D3D11_TEXTURE2D_DESC {
            Width: luma_w,
            Height: luma_h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_UNORDERED_ACCESS.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut luma_tex: Option<ID3D11Texture2D> = None;
        unsafe {
            self.d3d
                .device
                .CreateTexture2D(&luma_desc, None, Some(&mut luma_tex))
                .context("创建 LumaDown GPU 纹理失败")?;
        }
        let luma_tex = luma_tex.context("LumaDown 为空")?;

        let luma_uav_desc = D3D11_UNORDERED_ACCESS_VIEW_DESC {
            Format: DXGI_FORMAT_R8_UNORM,
            ViewDimension: D3D11_UAV_DIMENSION_TEXTURE2D,
            Anonymous: Default::default(),
        };
        let mut luma_uav: Option<ID3D11UnorderedAccessView> = None;
        unsafe {
            self.d3d
                .device
                .CreateUnorderedAccessView(&luma_tex, Some(&luma_uav_desc), Some(&mut luma_uav))
                .context("创建 LumaDown UAV 失败")?;
        }

        let mut luma_stage_desc = luma_desc;
        luma_stage_desc.Usage = D3D11_USAGE_STAGING;
        luma_stage_desc.BindFlags = 0;
        luma_stage_desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        let mut luma_staging: Option<ID3D11Texture2D> = None;
        unsafe {
            self.d3d
                .device
                .CreateTexture2D(&luma_stage_desc, None, Some(&mut luma_staging))
                .context("创建 LumaDown Staging 失败")?;
        }

        // 3. TileSummary StructuredBuffer GPU + staging
        let tb_desc = D3D11_BUFFER_DESC {
            ByteWidth: tile_count * 4,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_UNORDERED_ACCESS.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: D3D11_RESOURCE_MISC_BUFFER_STRUCTURED.0 as u32,
            StructureByteStride: 4,
        };
        let mut tile_buf: Option<ID3D11Buffer> = None;
        unsafe {
            self.d3d
                .device
                .CreateBuffer(&tb_desc, None, Some(&mut tile_buf))
                .context("创建 TileSummary Buffer 失败")?;
        }
        let tile_buf = tile_buf.context("TileSummary Buffer 为空")?;

        let mut tile_uav_desc = D3D11_UNORDERED_ACCESS_VIEW_DESC {
            Format: DXGI_FORMAT_UNKNOWN,
            ViewDimension: D3D11_UAV_DIMENSION_BUFFER,
            Anonymous: Default::default(),
        };
        tile_uav_desc.Anonymous.Buffer.FirstElement = 0;
        tile_uav_desc.Anonymous.Buffer.NumElements = tile_count;
        tile_uav_desc.Anonymous.Buffer.Flags = 0;

        let mut tile_uav: Option<ID3D11UnorderedAccessView> = None;
        unsafe {
            self.d3d
                .device
                .CreateUnorderedAccessView(&tile_buf, Some(&tile_uav_desc), Some(&mut tile_uav))
                .context("创建 TileSummary UAV 失败")?;
        }

        let mut tile_stage_desc = tb_desc;
        tile_stage_desc.Usage = D3D11_USAGE_STAGING;
        tile_stage_desc.BindFlags = 0;
        tile_stage_desc.MiscFlags = 0;
        tile_stage_desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        let mut tile_staging: Option<ID3D11Buffer> = None;
        unsafe {
            self.d3d
                .device
                .CreateBuffer(&tile_stage_desc, None, Some(&mut tile_staging))
                .context("创建 TileSummary Staging 失败")?;
        }

        self.width = width;
        self.height = height;
        self.luma_w = luma_w;
        self.luma_h = luma_h;
        self.tiles_x = tiles_x;
        self.tiles_y = tiles_y;
        self.packed_tex = Some(packed_tex);
        self.packed_uav = packed_uav;
        self.packed_staging = packed_staging;
        self.luma_tex = Some(luma_tex);
        self.luma_uav = luma_uav;
        self.luma_staging = luma_staging;
        self.tile_buf = Some(tile_buf);
        self.tile_uav = tile_uav;
        self.tile_staging = tile_staging;
        Ok(())
    }

    /// Upload an RGBA8 CPU image to a BGRA8 GPU texture (used for offline benchmarks & GPU-vs-CPU parity tests).
    pub fn upload_rgba_texture(
        &self,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<ID3D11Texture2D> {
        anyhow::ensure!(
            width > 0
                && height > 0
                && width <= 16384
                && height <= 16384
                && rgba.len() == width as usize * height as usize * 4,
            "非法离线纹理尺寸"
        );
        let mut bgra = vec![0u8; (width as usize) * (height as usize) * 4];
        for (src, dst) in rgba
            .as_chunks::<4>()
            .0
            .iter()
            .zip(bgra.as_chunks_mut::<4>().0.iter_mut())
        {
            dst[0] = src[2];
            dst[1] = src[1];
            dst[2] = src[0];
            dst[3] = src[3];
        }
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
        let init = D3D11_SUBRESOURCE_DATA {
            pSysMem: bgra.as_ptr() as *const core::ffi::c_void,
            SysMemPitch: width * 4,
            SysMemSlicePitch: 0,
        };
        let mut tex: Option<ID3D11Texture2D> = None;
        unsafe {
            self.d3d
                .device
                .CreateTexture2D(&desc, Some(&init), Some(&mut tex))
                .context("上传测试 RGBA 纹理到 GPU 失败")?;
        }
        tex.context("上传纹理返回空")
    }

    fn build_params(
        cfg: &AppConfig,
        width: u32,
        height: u32,
        luma_w: u32,
        luma_h: u32,
        overlay_dirty_rects: &[[f32; 4]],
    ) -> GpuVisionParams {
        let wf = width as f32;
        let hf = height as f32;
        let tiles_x = width.div_ceil(TILE_SIZE);
        let tiles_y = height.div_ceil(TILE_SIZE);

        let mut bands = [GpuBandParam::zeroed(); MAX_WARM_BANDS];
        let mut num_bands = 0usize;
        for b in cfg.detector.warm_bands.iter().take(MAX_WARM_BANDS) {
            let r0 = b.ranges.first().copied().unwrap_or([255, 255]);
            let r1 = b.ranges.get(1).copied().unwrap_or([255, 255]);
            bands[num_bands] = GpuBandParam {
                ranges: [r0[0] as u32, r0[1] as u32, r1[0] as u32, r1[1] as u32],
                sv_flags: [b.min_s as u32, b.min_v as u32, u32::from(b.enabled), 0],
            };
            num_bands += 1;
        }

        let mut hud_rects = [[0u32; 4]; MAX_HUD_RECTS];
        let mut num_hud = 0usize;
        for ez in &cfg.detector.hud_exclusions_norm {
            if !ez.enabled || num_hud >= MAX_HUD_RECTS {
                continue;
            }
            hud_rects[num_hud] = [
                (ez.rect[0] * wf).round().clamp(0.0, wf) as u32,
                (ez.rect[1] * hf).round().clamp(0.0, hf) as u32,
                (ez.rect[2] * wf).round().clamp(0.0, wf) as u32,
                (ez.rect[3] * hf).round().clamp(0.0, hf) as u32,
            ];
            num_hud += 1;
        }
        for slot in TOP_PORTRAIT_SLOTS_NORM {
            if num_hud >= MAX_HUD_RECTS {
                break;
            }
            hud_rects[num_hud] = [
                (slot[0] * wf).round().clamp(0.0, wf) as u32,
                (slot[1] * hf).round().clamp(0.0, hf) as u32,
                (slot[2] * wf).round().clamp(0.0, wf) as u32,
                (slot[3] * hf).round().clamp(0.0, hf) as u32,
            ];
            num_hud += 1;
        }
        if num_hud < MAX_HUD_RECTS {
            hud_rects[num_hud] = [
                (0.464 * wf).round() as u32,
                (0.032 * hf).round() as u32,
                (0.540 * wf).round() as u32,
                (0.056 * hf).round() as u32,
            ];
            num_hud += 1;
        }

        let mut overlay_rects = [[0u32; 4]; MAX_OVERLAY_RECTS];
        let mut num_overlay = 0usize;
        for r in overlay_dirty_rects.iter().take(MAX_OVERLAY_RECTS) {
            overlay_rects[num_overlay] = [
                r[0].floor().clamp(0.0, wf) as u32,
                r[1].floor().clamp(0.0, hf) as u32,
                r[2].ceil().clamp(0.0, wf) as u32,
                r[3].ceil().clamp(0.0, hf) as u32,
            ];
            num_overlay += 1;
        }

        let mr = cfg.minimap.roi_norm;
        let minimap_rect = [
            (mr[0] * wf).round().clamp(0.0, wf) as u32,
            (mr[1] * hf).round().clamp(0.0, hf) as u32,
            (mr[2] * wf).round().clamp(0.0, wf) as u32,
            (mr[3] * hf).round().clamp(0.0, hf) as u32,
        ];

        let friendly_topbar_rect = [
            (0.320 * wf).round() as u32,
            (0.050 * hf).round() as u32,
            (0.620 * wf).round() as u32,
            (0.120 * hf).round() as u32,
        ];

        GpuVisionParams {
            width,
            height,
            luma_w,
            luma_h,
            tiles_x,
            tiles_y,
            num_bands: num_bands as u32,
            num_hud_rects: num_hud as u32,
            num_overlay_rects: num_overlay as u32,
            friendly_h_lo: cfg.detector.friendly_hue_range[0] as u32,
            friendly_h_hi: cfg.detector.friendly_hue_range[1] as u32,
            friendly_min_sv: (cfg.detector.friendly_min_s as u32)
                | ((cfg.detector.friendly_min_v as u32) << 16),
            minimap_rect,
            friendly_topbar_rect,
            bands,
            hud_rects,
            overlay_rects,
            info_rect: cfg
                .exclude_screen
                .unwrap_or_default()
                .map(|v| v.max(0) as u32),
            slots: cfg.slots.map(|[r, g, b]| [r.into(), g.into(), b.into(), 0]),
        }
    }

    /// Execute single-pass Compute Shader on GPU-resident WGC texture.
    /// If `read_detection_rois` is false (high-rate motion-only tick), only reads back 640x360 luma (230 KB).
    /// If true, also reads back tile summary (57 KB) + selective ROI patches + minimap ROI via CopySubresourceRegion.
    pub fn process_gpu_texture(
        &mut self,
        src_tex: &ID3D11Texture2D,
        width: u32,
        height: u32,
        cfg: &AppConfig,
        overlay_dirty_rects: &[[f32; 4]],
        read_detection_rois: bool,
    ) -> Result<GpuVisionFrame> {
        let luma_w = cfg.motion.downscale_width.clamp(160, 1280).min(width);
        let luma_h = cfg.motion.downscale_height.clamp(90, 720).min(height);
        self.ensure_resources(width, height, luma_w, luma_h)?;

        let t0 = Instant::now();
        let params = Self::build_params(cfg, width, height, luma_w, luma_h, overlay_dirty_rects);

        let srv_desc = D3D11_SHADER_RESOURCE_VIEW_DESC {
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            ViewDimension: D3D_SRV_DIMENSION_TEXTURE2D,
            Anonymous: windows::Win32::Graphics::Direct3D11::D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_SRV {
                    MostDetailedMip: 0,
                    MipLevels: 1,
                },
            },
        };
        let mut srv: Option<ID3D11ShaderResourceView> = None;
        unsafe {
            self.d3d
                .device
                .CreateShaderResourceView(src_tex, Some(&srv_desc), Some(&mut srv))
                .context("创建源纹理 SRV 失败")?;
        }

        // Update constant buffer
        unsafe {
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.d3d
                .context
                .Map(
                    &self.cbuffer,
                    0,
                    D3D11_MAP_WRITE_DISCARD,
                    0,
                    Some(&mut mapped),
                )
                .context("映射 ConstantBuffer 失败")?;
            let bytes = bytemuck::bytes_of(&params);
            core::ptr::copy_nonoverlapping(bytes.as_ptr(), mapped.pData as *mut u8, bytes.len());
            self.d3d.context.Unmap(&self.cbuffer, 0);
        }

        let uavs = [
            self.packed_uav.clone(),
            self.luma_uav.clone(),
            self.tile_uav.clone(),
        ];
        let srvs = [srv];
        let cbs = [Some(self.cbuffer.clone())];

        unsafe {
            self.d3d.context.CSSetShader(&self.shader, None);
            self.d3d.context.CSSetConstantBuffers(0, Some(&cbs));
            self.d3d.context.CSSetShaderResources(0, Some(&srvs));
            self.d3d
                .context
                .CSSetUnorderedAccessViews(0, 3, Some(uavs.as_ptr()), None);
            self.d3d.context.Begin(&self.clock.disjoint);
            self.d3d.context.End(&self.clock.start);
            self.d3d.context.Dispatch(self.tiles_x, self.tiles_y, 1);
            self.d3d.context.End(&self.clock.end);
            self.d3d.context.End(&self.clock.disjoint);

            // Unbind SRV/UAV cleanly
            let null_srvs: [Option<ID3D11ShaderResourceView>; 1] = [None];
            let null_uavs: [Option<ID3D11UnorderedAccessView>; 3] = [None, None, None];
            self.d3d.context.CSSetShaderResources(0, Some(&null_srvs));
            self.d3d
                .context
                .CSSetUnorderedAccessViews(0, 3, Some(null_uavs.as_ptr()), None);
        }

        // 摘要决定动态 ROI，优先入队；亮度和固定小地图无需等待 CPU 聚类。
        let mut readback_bytes = (luma_w * luma_h) as usize;
        let mut tile_summary = Vec::new();
        if read_detection_rois {
            let tile_buf = self.tile_buf.as_ref().unwrap();
            let tile_staging = self.tile_staging.as_ref().unwrap();
            unsafe {
                self.d3d.context.CopyResource(tile_staging, tile_buf);
            }
            readback_bytes += (self.tiles_x * self.tiles_y * 4) as usize;
        }
        let luma_tex = self.luma_tex.as_ref().unwrap();
        let luma_staging = self.luma_staging.as_ref().unwrap();
        unsafe {
            self.d3d.context.CopyResource(luma_staging, luma_tex);
        }
        let mm_rect = minimap_readback(
            read_detection_rois,
            cfg.minimap.enabled,
            params.minimap_rect,
        );
        let queue_patch = |[left, top, right, bottom]: [u32; 4]| {
            let src_box = D3D11_BOX {
                left,
                top,
                front: 0,
                right,
                bottom,
                back: 1,
            };
            unsafe {
                self.d3d.context.CopySubresourceRegion(
                    self.packed_staging.as_ref().unwrap(),
                    0,
                    left,
                    top,
                    0,
                    self.packed_tex.as_ref().unwrap(),
                    0,
                    Some(&src_box),
                );
            }
        };
        if let Some(rect) = mm_rect {
            queue_patch(rect);
        }

        // 第一阶段等待本帧 Dispatch 和摘要复制。仅运动帧直接在亮度 Map 同步。
        let clusters = if read_detection_rois {
            let tile_staging = self.tile_staging.as_ref().unwrap();
            let ntiles = (self.tiles_x * self.tiles_y) as usize;
            tile_summary.reserve_exact(ntiles);
            unsafe {
                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                self.d3d
                    .context
                    .Map(tile_staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                    .context("映射 TileSummary Staging 失败")?;
                let src = core::slice::from_raw_parts(mapped.pData as *const u32, ntiles);
                tile_summary.extend_from_slice(src);
                self.d3d.context.Unmap(tile_staging, 0);
            }
            let clusters =
                cluster_active_tiles(&tile_summary, self.tiles_x, self.tiles_y, width, height);
            for &rect in &clusters {
                queue_patch(rect);
            }
            clusters
        } else {
            Vec::new()
        };

        // 动态区域已入队，在等待 PackedMask 前处理亮度，所有 Map 均计入 gpu_wall_ms。
        let mut luma_640 = Vec::with_capacity((luma_w * luma_h) as usize);
        unsafe {
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.d3d
                .context
                .Map(luma_staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .context("映射 LumaDown Staging 失败")?;
            let pitch = mapped.RowPitch as usize;
            let base = mapped.pData as *const u8;
            for y in 0..(luma_h as usize) {
                let src_row = core::slice::from_raw_parts(base.add(y * pitch), luma_w as usize);
                luma_640.extend_from_slice(src_row);
            }
            self.d3d.context.Unmap(luma_staging, 0);
        }

        let mut roi_patches = Vec::with_capacity(clusters.len());
        let mut minimap_patch = None;
        if !clusters.is_empty() || mm_rect.is_some() {
            let packed_staging = self.packed_staging.as_ref().unwrap();
            unsafe {
                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                self.d3d
                    .context
                    .Map(packed_staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                    .context("映射 PackedMask Staging 失败")?;
                let pitch_u32 = (mapped.RowPitch as usize) / 4;
                let base = mapped.pData as *const u32;

                let mut read_patch = |[x, y, right, bottom]: [u32; 4]| {
                    let w = right - x;
                    let h = bottom - y;
                    let mut data = Vec::with_capacity(w as usize * h as usize);
                    for row in y..bottom {
                        let src = base.add(row as usize * pitch_u32 + x as usize);
                        data.extend_from_slice(core::slice::from_raw_parts(src, w as usize));
                    }
                    readback_bytes += data.len() * 4;
                    PackedRoiPatch { x, y, w, h, data }
                };
                roi_patches.extend(clusters.into_iter().map(&mut read_patch));
                minimap_patch = mm_rect.map(read_patch);
                self.d3d.context.Unmap(packed_staging, 0);
            }
        }

        let gpu_cs_ms = self.clock.elapsed_ms(&self.d3d.context).unwrap_or_default();
        let gpu_wall_ms = t0.elapsed().as_secs_f32() * 1000.;
        Ok(GpuVisionFrame {
            width,
            height,
            luma_w,
            luma_h,
            luma_640,
            tiles_x: self.tiles_x,
            tiles_y: self.tiles_y,
            tile_summary,
            roi_patches,
            minimap_patch,
            gpu_cs_ms,
            gpu_wall_ms,
            readback_bytes,
        })
    }
}

/// Groups active warm 16x16 tiles into merged padded pixel bounding boxes (avoiding full-frame readback).
pub fn cluster_active_tiles(
    tile_summary: &[u32],
    tiles_x: u32,
    tiles_y: u32,
    width: u32,
    height: u32,
) -> Vec<[u32; 4]> {
    let tx = tiles_x as usize;
    let ty = tiles_y as usize;
    let mut visited = vec![false; tx * ty];
    let scale = (height as f32 / 1440.0).max(0.5);
    let pad_x = (62.0 * scale).round() as u32;
    let pad_y = (45.0 * scale).round() as u32;
    let mut rects: Vec<[u32; 4]> = Vec::new();
    let mut stack = Vec::with_capacity(64);

    for y in 0..ty {
        for x in 0..tx {
            let idx = y * tx + x;
            if visited[idx] || (tile_summary[idx] & 0xFFFF) < 2 {
                continue;
            }
            visited[idx] = true;
            stack.push((x, y));
            let (mut min_x, mut max_x, mut min_y, mut max_y) = (x, x, y, y);

            while let Some((cx, cy)) = stack.pop() {
                min_x = min_x.min(cx);
                max_x = max_x.max(cx);
                min_y = min_y.min(cy);
                max_y = max_y.max(cy);

                // Connect tiles within 2-tile Chebyshev distance so one badge stays in a single ROI.
                let y0 = cy.saturating_sub(2);
                let y1 = (cy + 2).min(ty - 1);
                let x0 = cx.saturating_sub(2);
                let x1 = (cx + 2).min(tx - 1);
                for ny in y0..=y1 {
                    for nx in x0..=x1 {
                        let nidx = ny * tx + nx;
                        if !visited[nidx] && (tile_summary[nidx] & 0xFFFF) >= 2 {
                            visited[nidx] = true;
                            stack.push((nx, ny));
                        }
                    }
                }
            }

            let rx1 = ((min_x as u32) * TILE_SIZE).saturating_sub(pad_x);
            let ry1 = ((min_y as u32) * TILE_SIZE).saturating_sub(pad_y);
            let rx2 = (((max_x as u32) + 1) * TILE_SIZE + pad_x).min(width);
            let ry2 = (((max_y as u32) + 1) * TILE_SIZE + pad_y).min(height);
            rects.push([rx1, ry1, rx2, ry2]);
        }
    }

    // Merge overlapping rects to avoid duplicate readback or duplicate proposals
    let mut merged: Vec<[u32; 4]> = Vec::new();
    for r in rects {
        let mut cur = r;
        let mut changed = true;
        while changed {
            changed = false;
            let mut i = 0;
            while i < merged.len() {
                let m = merged[i];
                let overlaps = cur[0] <= m[2] && cur[2] >= m[0] && cur[1] <= m[3] && cur[3] >= m[1];
                if overlaps {
                    cur = [
                        cur[0].min(m[0]),
                        cur[1].min(m[1]),
                        cur[2].max(m[2]),
                        cur[3].max(m[3]),
                    ];
                    merged.swap_remove(i);
                    changed = true;
                } else {
                    i += 1;
                }
            }
        }
        merged.push(cur);
    }

    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_hud_keeps_portraits_and_score_with_independent_motion_mask() {
        let mut cfg = AppConfig::default();
        let zones = &mut cfg.detector.hud_exclusions_norm;
        let builtins = zones.len();
        for zone in zones.iter_mut() {
            zone.enabled = true;
        }
        zones.extend((0..16).map(|i| crate::common::ExclusionZone {
            name: format!("test_{i}"),
            enabled: true,
            rect: [i as f32 / 32., 0.25, 0.75, 0.5],
        }));
        cfg.exclude_screen = Some([1, 2, 3, 4]);
        let dirty = [[0., 0., 2560., 1440.]; 129];
        let p = GpuVisionPipeline::build_params(&cfg, 2560, 1440, 640, 360, &dirty);
        let clean = GpuVisionPipeline::build_params(&cfg, 2560, 1440, 640, 360, &[]);
        let first_slot = builtins + 16;
        assert_eq!(p.num_hud_rects as usize, first_slot + 11);
        assert_eq!(p.hud_rects[first_slot - 1], [1200, 360, 1920, 720]);
        assert_eq!(p.hud_rects[first_slot], [864, 10, 920, 65]);
        assert_eq!(p.hud_rects[first_slot + 9], [1640, 10, 1696, 65]);
        assert_eq!(p.hud_rects[first_slot + 10], [1188, 46, 1382, 81]);
        assert_eq!(p.info_rect, [1, 2, 3, 4]);
        assert_eq!(p.hud_rects, clean.hud_rects);
        assert_eq!(p.num_hud_rects, clean.num_hud_rects);
        assert_eq!(p.num_overlay_rects, 128);
        assert_eq!(clean.num_overlay_rects, 0);
        assert_eq!(p.overlay_rects[127], [0, 0, 2560, 1440]);
        assert_eq!(MAX_OVERLAY_RECTS, 128);
        assert!(VISION_HLSL.contains(&format!("uint4 HudRects[{MAX_HUD_RECTS}];")));
        assert!(VISION_HLSL.contains("uint4 OverlayRects[128];"));
        let (detect, motion) = VISION_HLSL
            .split_once("void CSMain")
            .unwrap()
            .1
            .split_once("if (px < LumaW")
            .unwrap();
        assert!(!detect.contains("OverlayRects"));
        assert!(motion.contains("OverlayRects[k]"));
    }

    #[test]
    fn minimap_copy_requires_detection_and_both_dimensions_over_32() {
        let rect = [5, 8, 38, 41];
        assert_eq!(minimap_readback(true, true, rect), Some(rect));
        assert_eq!(minimap_readback(false, true, rect), None);
        assert_eq!(minimap_readback(true, false, rect), None);
        assert_eq!(minimap_readback(true, true, [5, 8, 37, 41]), None);
        assert_eq!(minimap_readback(true, true, [5, 8, 38, 40]), None);
    }
}
