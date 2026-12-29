// 移植自 lastseen-rs/crates/vision/src/detector.rs，来源与改动见扩展 NOTICE.md。
#![forbid(unsafe_code)]
use crate::common::{AppConfig, Detection, DetectionSource, WarmBandConfig, rgb_to_opencv_hsv};
use crate::vision::classifier::CandidateClassifier;
use crate::vision::gpu_cs::{
    GpuVisionFrame, PackedRoiPatch, TOP_PORTRAIT_SLOTS_NORM, unpack_h, unpack_is_allowed_3d,
    unpack_is_friendly, unpack_s, unpack_v, unpack_warm_band,
};
use rayon::prelude::*;

const BASE_HEIGHT: f32 = 1440.0;
const BASE_BADGE_W: f32 = 73.0;
const BASE_BADGE_H: f32 = 60.0;
const BASE_HBAR_W: f32 = 66.0;

/// Build Broken Arrow's downward-pointing home-plate pentagon mask (row-major bool).
fn build_pentagon_mask(bw: usize, bh: usize) -> Vec<bool> {
    let mut mask = vec![false; bw * bh];
    let side_y = (bh as f32 * 0.635).round() as usize;
    let half_w = (bw as f32) * 0.5;
    let tip_h = (bh.saturating_sub(side_y)).max(1) as f32;
    for y in 0..bh {
        if y <= side_y {
            for x in 0..bw {
                mask[y * bw + x] = true;
            }
        } else {
            let t = ((y - side_y) as f32 / tip_h).clamp(0.0, 1.0);
            let inset = (t * half_w).floor() as usize;
            let x_start = inset.min(bw / 2);
            let x_end = bw.saturating_sub(inset).max(x_start + 1).min(bw);
            for x in x_start..x_end {
                mask[y * bw + x] = true;
            }
        }
    }
    mask
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ChromeTone {
    None,
    PaleYellow,
    RedMagenta,
}

fn chrome_tone([r, g, b]: [u8; 3]) -> ChromeTone {
    let (r, g, b) = (i16::from(r), i16::from(g), i16::from(b));
    if r > 200 && g > 150 && b < 130 && r - b > 90 {
        return ChromeTone::PaleYellow;
    }
    if r > 180 && g < 100 && r - g > 90 {
        return ChromeTone::RedMagenta;
    }
    ChromeTone::None
}

fn is_topbar_hud_chrome(
    cx: f32,
    cy: f32,
    w: u32,
    h: u32,
    dark_hard: f32,
    tone: ChromeTone,
) -> bool {
    let nx = cx / w as f32;
    let ny = cy / h as f32;
    if tone == ChromeTone::PaleYellow
        && (0.320..=0.440).contains(&nx)
        && (0.048..=0.100).contains(&ny)
        && dark_hard < 0.25
    {
        return true;
    }
    if tone == ChromeTone::PaleYellow
        && (0.485..=0.506).contains(&nx)
        && (0.055..=0.088).contains(&ny)
        && dark_hard < 0.30
    {
        return true;
    }
    if tone == ChromeTone::RedMagenta
        && (0.495..=0.620).contains(&nx)
        && (0.050..=0.105).contains(&ny)
        && dark_hard < 0.35
    {
        return true;
    }
    if tone == ChromeTone::RedMagenta
        && (0.430..=0.585).contains(&nx)
        && (0.094..=0.125).contains(&ny)
        && dark_hard < 0.22
    {
        return true;
    }
    false
}

/// Extract normalized 12x16 silhouette descriptor (192 dims) for conservative re-association.
fn extract_patch_desc(mask: &[bool], pw: usize, ph: usize) -> Vec<f32> {
    let mut vec = vec![0.0f32; 12 * 16];
    if pw == 0 || ph == 0 {
        return vec;
    }
    for dy in 0..12 {
        let y0 = (dy * ph) / 12;
        let y1 = (((dy + 1) * ph) / 12).max(y0 + 1).min(ph);
        for dx in 0..16 {
            let x0 = (dx * pw) / 16;
            let x1 = (((dx + 1) * pw) / 16).max(x0 + 1).min(pw);
            let mut sum = 0u32;
            let mut cnt = 0u32;
            for y in y0..y1 {
                let row = y * pw;
                for x in x0..x1 {
                    if mask[row + x] {
                        sum += 1;
                    }
                    cnt += 1;
                }
            }
            vec[dy * 16 + dx] = if cnt > 0 {
                sum as f32 / cnt as f32
            } else {
                0.0
            };
        }
    }
    let norm = vec.iter().map(|v| v * v).sum::<f32>().sqrt();
    if norm > 1e-6 {
        for v in &mut vec {
            *v /= norm;
        }
    }
    vec
}

pub struct EnemyBadgeDetector {
    cached_pent_dim: (usize, usize),
    cached_pent: Vec<bool>,
}

impl Default for EnemyBadgeDetector {
    fn default() -> Self {
        Self::new()
    }
}

impl EnemyBadgeDetector {
    pub fn new() -> Self {
        Self {
            cached_pent_dim: (0, 0),
            cached_pent: Vec::new(),
        }
    }

    fn pentagon(&mut self, bw: usize, bh: usize) -> &[bool] {
        if self.cached_pent_dim != (bw, bh) {
            self.cached_pent = build_pentagon_mask(bw, bh);
            self.cached_pent_dim = (bw, bh);
        }
        &self.cached_pent
    }

    /// Detect enemy badges from GPU Compute Shader selective ROI patches (zero full-frame CPU HSV!).
    pub fn detect_from_gpu(
        &mut self,
        gpu: &GpuVisionFrame,
        cfg: &AppConfig,
        classifier: Option<&mut CandidateClassifier>,
    ) -> Vec<Detection> {
        debug_assert_eq!(gpu.tile_summary.len(), (gpu.tiles_x * gpu.tiles_y) as usize);
        let scale = gpu.height as f32 / BASE_HEIGHT;
        let bw = ((BASE_BADGE_W * scale).round() as usize).max(20);
        let bh = ((BASE_BADGE_H * scale).round() as usize).max(16);
        let pent = self.pentagon(bw, bh);

        let bands: Vec<(u8, &WarmBandConfig)> = cfg
            .detector
            .warm_bands
            .iter()
            .enumerate()
            .take(6)
            .filter(|(_, b)| b.enabled && !b.ranges.is_empty())
            .map(|(idx, b)| ((idx + 1) as u8, b))
            .collect();

        let active_jobs: Vec<(&PackedRoiPatch, u8, &WarmBandConfig)> = gpu
            .roi_patches
            .iter()
            .flat_map(|patch| {
                let mut counts = [0usize; 7];
                for &p in &patch.data {
                    if unpack_is_allowed_3d(p) {
                        let bid = unpack_warm_band(p) as usize;
                        if bid < counts.len() {
                            counts[bid] += 1;
                        }
                    }
                }
                bands
                    .iter()
                    .copied()
                    .filter(move |&(band_id, _)| counts[band_id as usize] >= 18)
                    .map(move |(band_id, band_cfg)| (patch, band_id, band_cfg))
            })
            .collect();
        let all_candidates: Vec<Detection> = active_jobs
            .par_iter()
            .flat_map(|&(patch, band_id, band_cfg)| {
                let mut local = Vec::new();
                detect_band_in_patch(
                    patch, band_id, band_cfg, gpu.width, gpu.height, bw, bh, scale, pent, cfg,
                    &mut local,
                );
                local
            })
            .collect();

        let mut detections = nms_detections(all_candidates, bw as f32, bh as f32, scale, cfg);
        if let Some(model) = classifier {
            model.filter(&mut detections, &gpu.roi_patches, gpu.height);
        }
        detections
    }

    /// Pure CPU reference detector on RGBA8 buffer (used for offline static/dynamic eval & GPU parity tests).
    /// Encodes the exact same R32_UINT packed format as the HLSL Compute Shader!
    pub fn detect_from_rgba_cpu(
        &mut self,
        rgba: &[u8],
        width: u32,
        height: u32,
        cfg: &AppConfig,
        classifier: Option<&mut CandidateClassifier>,
    ) -> (Vec<Detection>, PackedRoiPatch) {
        let packed = encode_rgba_to_packed_cpu(rgba, width, height, cfg);
        let gpu_equiv = GpuVisionFrame {
            width,
            height,
            luma_w: 0,
            luma_h: 0,
            luma_640: Vec::new(),
            tiles_x: 0,
            tiles_y: 0,
            tile_summary: Vec::new(),
            roi_patches: vec![packed.clone()],
            minimap_patch: None,
            gpu_cs_ms: 0.0,
            gpu_wall_ms: 0.,
            readback_bytes: 0,
        };
        let dets = self.detect_from_gpu(&gpu_equiv, cfg, classifier);
        (dets, packed)
    }
}

/// CPU bit-exact mirror of HLSL CSMain encoding (used for offline tests & parity verification).
pub fn encode_rgba_to_packed_cpu(
    rgba: &[u8],
    width: u32,
    height: u32,
    cfg: &AppConfig,
) -> PackedRoiPatch {
    let w = width as usize;
    let h = height as usize;
    let wf = width as f32;
    let hf = height as f32;

    let mut hud_rects: Vec<[u32; 4]> = Vec::new();
    for ez in &cfg.detector.hud_exclusions_norm {
        if ez.enabled {
            hud_rects.push([
                (ez.rect[0] * wf).round().clamp(0.0, wf) as u32,
                (ez.rect[1] * hf).round().clamp(0.0, hf) as u32,
                (ez.rect[2] * wf).round().clamp(0.0, wf) as u32,
                (ez.rect[3] * hf).round().clamp(0.0, hf) as u32,
            ]);
        }
    }
    for slot in TOP_PORTRAIT_SLOTS_NORM {
        hud_rects.push([
            (slot[0] * wf).round().clamp(0.0, wf) as u32,
            (slot[1] * hf).round().clamp(0.0, hf) as u32,
            (slot[2] * wf).round().clamp(0.0, wf) as u32,
            (slot[3] * hf).round().clamp(0.0, hf) as u32,
        ]);
    }
    hud_rects.push([
        (0.464 * wf).round() as u32,
        (0.032 * hf).round() as u32,
        (0.540 * wf).round() as u32,
        (0.056 * hf).round() as u32,
    ]);

    let mr = cfg.minimap.roi_norm;
    let mm = [
        (mr[0] * wf).round().clamp(0.0, wf) as u32,
        (mr[1] * hf).round().clamp(0.0, hf) as u32,
        (mr[2] * wf).round().clamp(0.0, wf) as u32,
        (mr[3] * hf).round().clamp(0.0, hf) as u32,
    ];
    let f_top = [
        (0.320 * wf).round() as u32,
        (0.050 * hf).round() as u32,
        (0.620 * wf).round() as u32,
        (0.120 * hf).round() as u32,
    ];

    let mut data = vec![0u32; w * h];
    data.par_chunks_mut(w)
        .enumerate()
        .for_each(|(py, row_out)| {
            let py_u = py as u32;
            let row_rgba = &rgba[py * w * 4..(py + 1) * w * 4];
            for (px, slot) in row_out.iter_mut().enumerate() {
                let px_u = px as u32;
                let base = px * 4;
                let (hv, sv, vv) =
                    rgb_to_opencv_hsv(row_rgba[base], row_rgba[base + 1], row_rgba[base + 2]);

                let info = cfg.exclude_screen.is_some_and(|[x1, y1, x2, y2]| {
                    (x1..x2).contains(&(px as i32)) && (y1..y2).contains(&(py as i32))
                });
                let mut allowed_3d = !info;
                for r in &hud_rects {
                    if px_u >= r[0] && px_u < r[2] && py_u >= r[1] && py_u < r[3] {
                        allowed_3d = false;
                        break;
                    }
                }
                let in_mm = !info && px_u >= mm[0] && px_u < mm[2] && py_u >= mm[1] && py_u < mm[3];

                let rgb = [row_rgba[base], row_rgba[base + 1], row_rgba[base + 2]];
                let winner = crate::common::nearest_slot(rgb, &cfg.slots).unwrap_or(11);
                let warm_band = if (6..11).contains(&winner) {
                    winner as u8 - 5
                } else {
                    0
                };
                let in_f_top =
                    px_u >= f_top[0] && px_u < f_top[2] && py_u >= f_top[1] && py_u < f_top[3];
                let is_friendly = allowed_3d && !in_f_top && winner < 6;
                let is_frustum = in_mm && (40..=58).contains(&hv) && sv >= 135 && vv >= 145;
                let is_mm_warm = in_mm && warm_band > 0;
                let eff_warm = if allowed_3d || is_mm_warm {
                    warm_band
                } else {
                    0
                };

                *slot = (eff_warm as u32 & 0x7)
                    | (u32::from(is_friendly) << 3)
                    | (u32::from(is_frustum) << 4)
                    | (u32::from(allowed_3d) << 5)
                    | (u32::from(is_mm_warm) << 6)
                    | ((rgb[0] as u32) << 8)
                    | ((rgb[1] as u32) << 16)
                    | ((rgb[2] as u32) << 24);
            }
        });

    PackedRoiPatch {
        x: 0,
        y: 0,
        w: width,
        h: height,
        data,
    }
}

#[allow(clippy::too_many_arguments)]
fn detect_band_in_patch(
    patch: &PackedRoiPatch,
    band_id: u8,
    band_cfg: &WarmBandConfig,
    full_w: u32,
    full_h: u32,
    bw: usize,
    bh: usize,
    scale: f32,
    pent: &[bool],
    cfg: &AppConfig,
    out: &mut Vec<Detection>,
) {
    let pw = patch.w as usize;
    let ph = patch.h as usize;
    if pw < 8 || ph < 8 {
        return;
    }

    // Build binary mask for this band inside the local ROI patch
    let mut bmask = vec![0u8; pw * ph];
    let mut total_warm = 0usize;
    for (i, &p) in patch.data.iter().enumerate() {
        if unpack_is_allowed_3d(p) && unpack_warm_band(p) == band_id {
            bmask[i] = 1;
            total_warm += 1;
        }
    }
    if total_warm < 18 {
        return;
    }

    // 1. Crisp horizontal health-bar proposals (splits stacked overlapping enemy badges)
    if cfg.detector.enable_healthbar_stack_split {
        let hbar_props = detect_healthbar_proposals(patch, &bmask, pw, ph, bw, bh, scale);
        for (lx, ly, hscore) in hbar_props {
            if let Some(det) = score_candidate(
                patch, &bmask, lx, ly, bw, bh, band_cfg, full_w, full_h, true, hscore, scale, pent,
                cfg,
            ) {
                out.push(det);
            }
        }
    }

    // 半透明遮罩会压暗图标。仅从原槽位已有的像素扩展相邻轮廓，保留全色血条判定。
    extend_shaded_icon(patch, &mut bmask, band_id, cfg, scale);
    // 2. Connected-component proposals (dilated slightly to link unit icon parts inside a shield)
    let cc_props = detect_cc_proposals(&bmask, pw, ph, bw, bh, scale, patch.y);
    for (lx, ly) in cc_props {
        if let Some(det) = score_candidate(
            patch, &bmask, lx, ly, bw, bh, band_cfg, full_w, full_h, false, 0.0, scale, pent, cfg,
        ) {
            out.push(det);
        }
    }

    // 3. Top-bar edge clipped badge recovery (badges partially clipped at top y=0 between portraits)
    if cfg.detector.enable_topbar_edge_recovery && patch.y < (24.0 * scale) as u32 {
        let top_h = ((24.0 * scale).round() as usize).min(ph);
        let mut x = 0usize;
        while x < pw {
            let mut col_hit = false;
            for y in 0..top_h {
                if bmask[y * pw + x] != 0 {
                    col_hit = true;
                    break;
                }
            }
            if col_hit {
                let x0 = x;
                let mut gap = 0usize;
                while x < pw {
                    let mut hit = false;
                    for y in 0..top_h {
                        if bmask[y * pw + x] != 0 {
                            hit = true;
                            break;
                        }
                    }
                    if hit {
                        gap = 0;
                    } else {
                        gap += 1;
                        if gap > (8.0 * scale).round() as usize {
                            break;
                        }
                    }
                    x += 1;
                }
                let x1 = x.saturating_sub(gap);
                if x1 > x0 + ((14.0 * scale) as usize) {
                    let cx = (x0 + x1) / 2;
                    let lx = cx.saturating_sub(bw / 2);
                    if let Some(det) = score_candidate(
                        patch, &bmask, lx as i32, 0, bw, bh, band_cfg, full_w, full_h, false, 0.0,
                        scale, pent, cfg,
                    ) {
                        out.push(det);
                    }
                }
            } else {
                x += 1;
            }
        }
    }
}

/// Horizontal top health-bar detector matching Broken Arrow's crisp badge header bar.
/// Uses exact 1D horizontal morphological closing per row + interior transition check + vertical strip grouping
/// to cleanly split vertically stacked same-color combat icons (e.g. E08/E09).
fn detect_healthbar_proposals(
    patch: &PackedRoiPatch,
    bmask: &[u8],
    pw: usize,
    ph: usize,
    bw: usize,
    bh: usize,
    scale: f32,
) -> Vec<(i32, i32, f32)> {
    let hbar_w = BASE_HBAR_W * scale;
    let min_w = (hbar_w * 0.74).round() as usize;
    let max_w = (hbar_w * 1.12).round() as usize;
    let max_h = ((8.5 * scale).round() as usize).max(3);
    let close_len = ((3.0 * scale).round() as usize).max(2);
    let dil_l = close_len / 2;
    let dil_r = close_len - 1 - dil_l;

    let mut row_segs: Vec<(usize, usize, usize, f32)> = Vec::new();
    let mut dil_buf = vec![0u8; pw];
    let mut closed = vec![0u8; pw];

    for y in 0..ph {
        let row = &bmask[y * pw..(y + 1) * pw];
        let raw_sum: usize = row.iter().map(|&v| v as usize).sum();
        if raw_sum * 10 < min_w * 6 {
            continue;
        }

        // Exact 1D horizontal morphological closing: dilate then erode with kernel width close_len
        for (x, slot) in dil_buf.iter_mut().enumerate() {
            let x0 = x.saturating_sub(dil_l);
            let x1 = (x + dil_r).min(pw - 1);
            *slot = u8::from(row[x0..=x1].iter().any(|&v| v != 0));
        }
        for (x, slot) in closed.iter_mut().enumerate() {
            let x0 = x.saturating_sub(dil_r);
            let x1 = (x + dil_l).min(pw - 1);
            *slot = u8::from(dil_buf[x0..=x1].iter().all(|&v| v != 0));
        }

        let mut x = 0usize;
        while x < pw {
            if closed[x] == 0 {
                x += 1;
                continue;
            }
            let s = x;
            while x < pw && closed[x] != 0 {
                x += 1;
            }
            let e = x;
            let seg_w = e - s;
            if seg_w >= min_w && seg_w <= max_w {
                let slice = &row[s..e];
                let on_cnt = slice.iter().filter(|&&v| v != 0).count();
                let raw_fill = on_cnt as f32 / seg_w as f32;
                if raw_fill < 0.70 {
                    continue;
                }
                let transitions = slice
                    .windows(2)
                    .filter(|w| (w[0] != 0) != (w[1] != 0))
                    .count();
                if transitions > 4 {
                    continue;
                }
                row_segs.push((y, s, e, raw_fill));
            }
        }
    }

    if row_segs.is_empty() {
        return Vec::new();
    }

    struct Bar {
        x1: usize,
        x2: usize,
        y1: usize,
        y2: usize,
        rows: usize,
        fill: f32,
    }
    let mut bars: Vec<Bar> = Vec::new();
    let max_vgap = ((5.0 * scale).round() as usize).max(2);
    let max_xshift = ((4.0 * scale).round() as usize).max(2);

    for (y, s, e, fill) in row_segs {
        let mut matched = false;
        for b in &mut bars {
            if y >= b.y2
                && (y - b.y2) <= max_vgap
                && s.abs_diff(b.x1) <= max_xshift
                && e.abs_diff(b.x2) <= max_xshift
            {
                b.y2 = y;
                b.x1 = (b.x1 + s).div_ceil(2);
                b.x2 = (b.x2 + e).div_ceil(2);
                b.rows += 1;
                b.fill = b.fill.max(fill);
                matched = true;
                break;
            }
        }
        if !matched {
            bars.push(Bar {
                x1: s,
                x2: e,
                y1: y,
                y2: y,
                rows: 1,
                fill,
            });
        }
    }

    let mut props = Vec::new();
    let pad_x = (3.5 * scale).round() as i32;
    let guard_h = ((4.0 * scale).round() as usize).max(2);

    let min_hull_dy = (13.0 * scale).round() as usize;
    let max_hull_dy = (34.0 * scale).round() as usize;
    let max_hull_dx = (18.0 * scale).round() as usize;

    for (bi, b) in bars.iter().enumerate() {
        let bar_w = b.x2.saturating_sub(b.x1);
        let bar_h = b.y2 - b.y1 + 1;
        if bar_h > max_h || bar_w < min_w || bar_w > max_w {
            continue;
        }

        // Guard against firing inside solid uniform warm regions
        let below_y1 = (b.y2 + 1).min(ph);
        let below_y2 = (b.y2 + guard_h + 1).min(ph);
        if below_y2 >= below_y1 + 2 {
            let mut on = 0usize;
            let total = (below_y2 - below_y1) * bar_w;
            for yy in below_y1..below_y2 {
                on += bmask[yy * pw + b.x1..yy * pw + b.x2]
                    .iter()
                    .filter(|&&v| v != 0)
                    .count();
            }
            if on as f32 / total.max(1) as f32 > 0.58 {
                continue;
            }
        }
        let above_y1 = b.y1.saturating_sub(guard_h);
        let above_y2 = b.y1;
        if above_y2 >= above_y1 + 2 {
            let mut on = 0usize;
            let total = (above_y2 - above_y1) * bar_w;
            for yy in above_y1..above_y2 {
                on += bmask[yy * pw + b.x1..yy * pw + b.x2]
                    .iter()
                    .filter(|&&v| v != 0)
                    .count();
            }
            if on as f32 / total.max(1) as f32 > 0.65 {
                continue;
            }
        }
        if b.rows < 2 && b.fill < 0.86 {
            continue;
        }

        let bx = (b.x1 as i32 - pad_x).clamp(0, (pw as i32 - bw as i32).max(0));
        let by = (b.y1 as i32 - (2.0 * scale).round() as i32).max(0);

        // Verify dark shield body sits directly below a real top healthbar
        let sub_y1 = (b.y2 + 1).min(ph);
        let sub_y2 = (b.y2 + (bh as f32 * 0.72).round() as usize).min(ph);
        if sub_y2 < sub_y1 + 5 {
            continue;
        }
        let sub_x1 = bx as usize;
        let sub_x2 = (sub_x1 + bw).min(pw);
        let mut dark_cnt = 0usize;
        let mut sub_tot = 0usize;
        for yy in sub_y1..sub_y2 {
            let row_off = yy * pw;
            for xx in sub_x1..sub_x2 {
                if unpack_v(patch.data[row_off + xx]) <= 78 {
                    dark_cnt += 1;
                }
                sub_tot += 1;
            }
        }
        let dark_below = dark_cnt as f32 / sub_tot.max(1) as f32;
        if dark_below < 0.28 {
            continue;
        }

        // Reject horizontal vehicle chassis/weapon bars sitting 13..34*scale directly below a real top healthbar
        // (keeps stacked units like E08/E09 whose healthbars are ~10px apart)
        let dup_below = bars.iter().enumerate().any(|(oi, ob)| {
            oi != bi
                && b.y1 >= ob.y1
                && (b.y1 - ob.y1) >= min_hull_dy
                && (b.y1 - ob.y1) <= max_hull_dy
                && b.x1.abs_diff(ob.x1) <= max_hull_dx
                && ob.fill >= 0.75
        });
        if dup_below {
            continue;
        }

        let hscore = (0.58 + 0.27 * b.fill + 0.15 * (dark_below / 0.5).min(1.0)).min(1.0);
        props.push((bx, by, hscore));
    }

    props
}

/// Connected-component badge proposals on a lightly dilated mask (handles zoomed-out badges with no healthbar).
fn detect_cc_proposals(
    bmask: &[u8],
    pw: usize,
    ph: usize,
    bw: usize,
    bh: usize,
    scale: f32,
    patch_y_offset: u32,
) -> Vec<(i32, i32)> {
    // Downsample 2x2 for ultra-fast connected components (16x faster, still 2px exact!)
    let dw = pw.div_ceil(2);
    let dh = ph.div_ceil(2);
    let mut small = vec![0u8; dw * dh];
    for y in 0..ph {
        let dy = y / 2;
        let src_row = &bmask[y * pw..(y + 1) * pw];
        let dst_row = &mut small[dy * dw..(dy + 1) * dw];
        for x in 0..pw {
            if src_row[x] != 0 {
                dst_row[x / 2] = 1;
            }
        }
    }

    // 3x3 morphological dilation on 2x-downsampled grid bridges small gaps inside unit icons
    let mut dil = vec![0u8; dw * dh];
    for y in 0..dh {
        let y0 = y.saturating_sub(1);
        let y1 = (y + 1).min(dh - 1);
        for x in 0..dw {
            if small[y * dw + x] != 0 {
                let x0 = x.saturating_sub(1);
                let x1 = (x + 1).min(dw - 1);
                for ny in y0..=y1 {
                    for nx in x0..=x1 {
                        dil[ny * dw + nx] = 1;
                    }
                }
            }
        }
    }

    let mut visited = vec![false; dw * dh];
    let mut queue = Vec::with_capacity(128);
    let mut props = Vec::new();
    let min_area_small = ((12.0 * scale * scale).round() as usize).max(5);

    for sy in 0..dh {
        for sx in 0..dw {
            let idx = sy * dw + sx;
            if dil[idx] == 0 || visited[idx] {
                continue;
            }
            visited[idx] = true;
            queue.clear();
            queue.push((sx, sy));
            let mut head = 0usize;
            let (mut min_x, mut max_x, mut min_y, mut max_y) = (sx, sx, sy, sy);
            let mut sum_x = 0usize;
            let mut sum_y = 0usize;
            let mut area = 0usize;

            while head < queue.len() {
                let (cx, cy) = queue[head];
                head += 1;
                min_x = min_x.min(cx);
                max_x = max_x.max(cx);
                min_y = min_y.min(cy);
                max_y = max_y.max(cy);
                if small[cy * dw + cx] != 0 {
                    sum_x += cx;
                    sum_y += cy;
                    area += 1;
                }
                let ny0 = cy.saturating_sub(1);
                let ny1 = (cy + 1).min(dh - 1);
                let nx0 = cx.saturating_sub(1);
                let nx1 = (cx + 1).min(dw - 1);
                for ny in ny0..=ny1 {
                    for nx in nx0..=nx1 {
                        let nidx = ny * dw + nx;
                        if dil[nidx] != 0 && !visited[nidx] {
                            visited[nidx] = true;
                            queue.push((nx, ny));
                        }
                    }
                }
            }

            if area < min_area_small {
                continue;
            }

            let box_w = (max_x - min_x + 1) * 2;
            let box_h = (max_y - min_y + 1) * 2;
            // Reject huge terrain/capture-zone blobs (e.g. pink capture polygon borders!)
            if box_w > (bw * 3) || box_h > (bh * 3) {
                continue;
            }

            let cx = (sum_x as f32 / area as f32) * 2.0;
            let cy = (sum_y as f32 / area as f32) * 2.0;
            let bx = (cx - bw as f32 * 0.5).round() as i32;
            let by = (cy - bh as f32 * 0.48).round() as i32;
            props.push((bx, by));

            // If component is taller than 1.35x badge height (stacked units), emit top & bottom proposals too
            if box_h as f32 > bh as f32 * 1.35 && patch_y_offset == 0
                || box_h as f32 > bh as f32 * 1.4
            {
                props.push((bx, (min_y * 2) as i32));
                props.push((bx, ((max_y * 2) as i32).saturating_sub(bh as i32)));
            }
        }
    }

    props
}

fn can_bridge_dark_gap(
    patch: &PackedRoiPatch,
    mask: &[u8],
    w: usize,
    x: usize,
    y: usize,
    xx: usize,
    yy: usize,
) -> bool {
    let steps = x.abs_diff(xx).max(y.abs_diff(yy));
    (1..steps).all(|k| {
        let mx = (x * (steps - k) + xx * k + steps / 2) / steps;
        let my = (y * (steps - k) + yy * k + steps / 2) / steps;
        let mid = my * w + mx;
        let word = patch.data[mid];
        mask[mid] != 0
            || (unpack_is_allowed_3d(word)
                && !unpack_is_friendly(word)
                && unpack_warm_band(word) == 0
                && unpack_v(word) <= 48)
    })
}

fn extend_shaded_icon(
    patch: &PackedRoiPatch,
    mask: &mut [u8],
    band_id: u8,
    cfg: &AppConfig,
    scale: f32,
) {
    let w = patch.w as usize;
    let h = patch.h as usize;
    let target = cfg.slots[band_id as usize + 5];
    let peak = *target.iter().max().unwrap_or(&0) as u32;
    if peak < 128 {
        return;
    }
    // 只传播到饱和度高，亮度降低且色度与配置色近似的未分类像素。
    let radius = if scale >= 1.0 { 3usize } else { 2usize };
    let mut stack = Vec::new();
    for (i, &word) in patch.data.iter().enumerate() {
        if mask[i] != 0
            || !unpack_is_allowed_3d(word)
            || unpack_is_friendly(word)
            || unpack_warm_band(word) != 0
        {
            continue;
        }
        let [r, g, b] = super::gpu_cs::unpack_rgb(word);
        let value = r.max(g).max(b) as u32;
        if value < peak * 2 / 5 || value >= peak * 4 / 5 || r.min(g).min(b) as u32 * 5 > value {
            continue;
        }
        let scaled = [r, g, b].map(|c| ((c as u32 * peak + value / 2) / value) as u8);
        if scaled.iter().zip(target).any(|(&a, b)| a.abs_diff(b) > 32)
            || crate::common::nearest_slot(scaled, &cfg.slots) != Some(band_id as usize + 5)
        {
            continue;
        }
        mask[i] = 2;
        let x = i % w;
        let y = i / w;
        // 种子像素和被遮暗的剪影也可能隔着极窄的暗色间隙；起点与传播都须校验中间像素。
        if (y.saturating_sub(radius)..=(y + radius).min(h - 1)).any(|v| {
            (x.saturating_sub(radius)..=(x + radius).min(w - 1))
                .any(|u| mask[v * w + u] == 1 && can_bridge_dark_gap(patch, mask, w, x, y, u, v))
        }) {
            stack.push(i);
        }
    }
    // 同一剪影可能被半透明界面分成两段。仅跨过极窄的暗色空隙，空隙本身始终不计入面积。
    while let Some(i) = stack.pop() {
        if mask[i] != 2 {
            continue;
        }
        mask[i] = 1;
        let x = i % w;
        let y = i / w;
        for yy in y.saturating_sub(radius)..=(y + radius).min(h - 1) {
            for xx in x.saturating_sub(radius)..=(x + radius).min(w - 1) {
                let j = yy * w + xx;
                if mask[j] == 2 && can_bridge_dark_gap(patch, mask, w, x, y, xx, yy) {
                    stack.push(j);
                }
            }
        }
    }
    for value in mask {
        if *value == 2 {
            *value = 0
        }
    }
}

fn is_inside_uniform_black_ui_box(
    patch: &PackedRoiPatch,
    lx1: usize,
    ly1: usize,
    lx2: usize,
    ly2: usize,
    scale: f32,
) -> bool {
    let pw = patch.w as usize;
    let margin = ((28.0 * scale).round() as usize).max(10);
    let ph = ly2 - ly1;
    let mid_y1 = ly1 + ((ph as f32) * 0.22) as usize;
    let mid_y2 = ly1 + ((ph as f32) * 0.78) as usize;
    if mid_y2 <= mid_y1 + 3 {
        return false;
    }
    let rx1 = lx2;
    let rx2 = (lx2 + margin).min(pw);
    let flx1 = lx1.saturating_sub(margin);
    let flx2 = lx1;
    if flx2 < flx1 + 6 || rx2 < rx1 + 6 {
        return false;
    }

    let mut left_vals = Vec::with_capacity((mid_y2 - mid_y1) * (flx2 - flx1));
    let mut right_vals = Vec::with_capacity((mid_y2 - mid_y1) * (rx2 - rx1));
    for y in mid_y1..mid_y2 {
        let row = y * pw;
        for x in flx1..flx2 {
            left_vals.push(unpack_v(patch.data[row + x]));
        }
        for x in rx1..rx2 {
            right_vals.push(unpack_v(patch.data[row + x]));
        }
    }
    if left_vals.is_empty() || right_vals.is_empty() {
        return false;
    }
    let lmid = left_vals.len() / 2;
    let rmid = right_vals.len() / 2;
    let (_, lmed, _) = left_vals.select_nth_unstable(lmid);
    let (_, rmed, _) = right_vals.select_nth_unstable(rmid);
    *lmed <= 26 && *rmed <= 26
}

#[allow(clippy::too_many_arguments)]
fn score_candidate(
    patch: &PackedRoiPatch,
    bmask: &[u8],
    lx: i32,
    ly: i32,
    bw: usize,
    bh: usize,
    band_cfg: &WarmBandConfig,
    full_w: u32,
    full_h: u32,
    has_hbar: bool,
    hbar_score: f32,
    scale: f32,
    pent: &[bool],
    cfg: &AppConfig,
) -> Option<Detection> {
    let roi_w = patch.w as usize;
    let roi_h = patch.h as usize;

    let lx1 = lx.max(0) as usize;
    let ly1 = ly.max(0) as usize;
    let lx2 = (lx + bw as i32).min(roi_w as i32).max(0) as usize;
    let ly2 = (ly + bh as i32).min(roi_h as i32).max(0) as usize;
    if lx2 <= lx1 || ly2 <= ly1 {
        return None;
    }

    let pw = lx2 - lx1;
    let mut ph = ly2 - ly1;
    if pw < (bw as f32 * 0.70) as usize || ph < (bh as f32 * 0.45) as usize {
        return None;
    }

    let abs_x1 = patch.x as usize + lx1;
    let abs_y1 = patch.y as usize + ly1;

    // Clipped top edge check
    let top_strip = ((6.0 * scale).round() as usize).max(3).min(ph);
    let mut top_warm = 0usize;
    if abs_y1 == 0 {
        for y in 0..top_strip {
            for x in lx1..lx2 {
                if bmask[(ly1 + y) * roi_w + x] != 0 {
                    top_warm += 1;
                }
            }
        }
    }
    // 计分条可能沿整个屏幕上缘延伸。带状色块必须有离开上缘的图标主体。
    if abs_y1 == 0 && top_warm > 0 {
        let body = (top_strip..ph)
            .map(|y| {
                bmask[(ly1 + y) * roi_w + lx1..(ly1 + y) * roi_w + lx2]
                    .iter()
                    .filter(|&&v| v != 0)
                    .count()
            })
            .sum::<usize>();
        if body == 0 || body * 4 < top_warm {
            return None;
        }
    }
    let clipped_top = abs_y1 == 0 && top_warm > 8;
    let pent_y_off = if clipped_top {
        let eff_h = ph.min((bh as f32 * 0.65).round() as usize);
        ph = eff_h;
        bh.saturating_sub(eff_h)
    } else {
        0
    };
    let ly2 = ly1 + ph;

    let cx = abs_x1 as f32 + pw as f32 * 0.5;
    let cy = abs_y1 as f32 + ph as f32 * 0.5;
    let in_portrait_gap = cfg.detector.enable_topbar_edge_recovery
        && !has_hbar
        && (abs_y1 as f32) < 20.0 * scale
        && cx >= 0.33 * full_w as f32
        && cx <= 0.67 * full_w as f32;

    let mut sub_band_mask = vec![false; pw * ph];
    let mut warm_px = 0usize;
    let mut pent_area = 0usize;
    let mut dark_deep_cnt = 0usize;
    let mut dark_hard_cnt = 0usize;
    let mut dark_soft_cnt = 0usize;
    let mut lower_dark_cnt = 0usize;
    let mut lower_area = 0usize;
    let mut f_total = 0usize;
    let mut top_f = 0usize;
    let mut top_w = 0usize;
    let mut min_wx = pw;
    let mut max_wx = 0usize;
    let mut min_wy = ph;
    let mut max_wy = 0usize;
    let mut sat_vals = Vec::with_capacity(256);
    let mut hue_hist = [0u32; 180];

    let top_f_h = if has_hbar {
        ((14.0 * scale).round() as usize).max(4).min(ph)
    } else {
        ((ph as f32 * 0.45).round() as usize).max(4).min(ph)
    };
    let lower_y_start = ((ph as f32) * 0.45) as usize;

    for dy in 0..ph {
        let py = ly1 + dy;
        let p_row = (pent_y_off + dy) * bw;
        let roi_row = py * roi_w;
        for dx in 0..pw {
            if !pent[p_row + dx] {
                continue;
            }
            pent_area += 1;
            let px = lx1 + dx;
            let word = patch.data[roi_row + px];
            let v = unpack_v(word);
            if v <= 48 {
                dark_deep_cnt += 1;
            }
            if v <= 72 {
                dark_hard_cnt += 1;
            }
            if v <= 105 {
                dark_soft_cnt += 1;
            }
            if dy >= lower_y_start {
                lower_area += 1;
                if v <= 68 {
                    lower_dark_cnt += 1;
                }
            }
            if unpack_is_friendly(word) {
                f_total += 1;
                if dy < top_f_h {
                    top_f += 1;
                }
            }
            if bmask[roi_row + px] != 0 {
                warm_px += 1;
                sub_band_mask[dy * pw + dx] = true;
                min_wx = min_wx.min(dx);
                max_wx = max_wx.max(dx);
                min_wy = min_wy.min(dy);
                max_wy = max_wy.max(dy);
                if dy < top_f_h {
                    top_w += 1;
                }
                sat_vals.push(unpack_s(word));
                let hv = (unpack_h(word) as usize).min(179);
                hue_hist[hv] += 1;
            }
        }
    }

    let min_warm = if has_hbar {
        ((65.0 * scale * scale).round() as usize).max(24)
    } else if in_portrait_gap {
        ((64.0 * scale * scale).round() as usize).max(22)
    } else {
        ((135.0 * scale * scale).round() as usize).max(45)
    };
    if warm_px < min_warm {
        return None;
    }

    if !has_hbar && is_inside_uniform_black_ui_box(patch, lx1, ly1, lx2, ly2, scale) {
        return None;
    }

    let pent_area_f = pent_area.max(1) as f32;
    let dark_hard = dark_hard_cnt as f32 / pent_area_f;
    let dark_soft = dark_soft_cnt as f32 / pent_area_f;
    let in_topbar = cy < full_h as f32 * 0.135;
    let eff_dark = if in_topbar { dark_soft } else { dark_hard };
    let min_dark = if in_topbar || has_hbar {
        0.16
    } else {
        cfg.detector.min_dark_ratio
    };
    if eff_dark < min_dark {
        return None;
    }

    let span_w = max_wx.saturating_sub(min_wx) + 1;
    let span_h = max_wy.saturating_sub(min_wy) + 1;
    if !has_hbar && !in_portrait_gap {
        if span_w.max(span_h) < (27.0 * scale).round() as usize {
            return None;
        }
        // Reject circular/pin capture-zone objective markers (e.g., pink 'F'/'H' circles in Broken Arrow):
        // True unit badges have a dark translucent pentagonal shield filling the lower half;
        // floating objective pins are small bright rings over bright/textured terrain with low lower-half dark ratio.
        let lower_dark = lower_dark_cnt as f32 / lower_area.max(1) as f32;
        if chrome_tone(band_cfg.display_rgb) == ChromeTone::RedMagenta
            && span_h <= (20.0 * scale).round() as usize
            && span_w >= (46.0 * scale).round() as usize
            && lower_dark < 0.28
        {
            return None;
        }
        let dark_deep = dark_deep_cnt as f32 / pent_area_f;
        // Real Broken Arrow unit badges sit on a near-black UI shield (V<=48), whereas neon-pink capture
        // rings/borders over dark forest trees have V~55-72 shadows and low deep-black UI backing.
        if chrome_tone(band_cfg.display_rgb) == ChromeTone::RedMagenta
            && (((lower_dark < 0.24 || dark_hard < 0.24) && dark_hard < 0.28)
                || (!in_topbar && dark_deep < 0.16))
        {
            return None;
        }
    }

    // Friendly-core dominance veto
    if !has_hbar {
        if f_total > (220.0 * scale * scale) as usize
            && (f_total as f32) > cfg.detector.friendly_veto_ratio * warm_px as f32
        {
            return None;
        }
        if top_f > (130.0 * scale * scale) as usize && (top_f as f32) > 0.9 * warm_px as f32 {
            return None;
        }
    } else if (top_f as f32) > 1.2 * top_w as f32 {
        return None;
    }

    if is_topbar_hud_chrome(
        cx,
        cy,
        full_w,
        full_h,
        dark_hard,
        chrome_tone(band_cfg.display_rgb),
    ) {
        return None;
    }

    let smid = sat_vals.len() / 2;
    let med_s = if sat_vals.is_empty() {
        0.0
    } else {
        *sat_vals.select_nth_unstable(smid).1 as f32
    };
    let peak_hue = hue_hist
        .iter()
        .enumerate()
        .max_by_key(|(_, c)| **c)
        .map(|(h, _)| h as f32)
        .unwrap_or(0.0);

    let sat_term = ((med_s - 140.0) / 100.0).clamp(0.0, 1.0);
    let dark_term = (eff_dark / 0.55).clamp(0.0, 1.0);
    let area_term = (warm_px as f32 / (340.0 * scale * scale)).clamp(0.0, 1.0);

    let conf = if has_hbar {
        0.35 * hbar_score + 0.25 * dark_term + 0.20 * sat_term + 0.20 * area_term
    } else if in_portrait_gap {
        0.45 * dark_term
            + 0.35 * sat_term
            + 0.20 * (warm_px as f32 / (90.0 * scale * scale)).clamp(0.0, 1.0)
    } else {
        0.40 * dark_term + 0.30 * sat_term + 0.30 * area_term
    };

    if conf < cfg.detector.min_confidence {
        return None;
    }

    let band_idx = cfg
        .detector
        .warm_bands
        .iter()
        .position(|b| b.name == band_cfg.name)
        .unwrap_or(0) as u8;

    let patch_desc = extract_patch_desc(&sub_band_mask, pw, ph);

    Some(Detection {
        x: abs_x1 as f32,
        y: abs_y1 as f32,
        w: pw as f32,
        h: ph as f32,
        cx,
        cy,
        color_band_idx: band_idx,
        color_band: band_cfg.name.clone(),
        display_rgb: band_cfg.display_rgb,
        peak_hue,
        classification: None,
        confidence: conf,
        has_healthbar: has_hbar,
        dark_ratio: eff_dark,
        warm_pixels: warm_px as u32,
        source_tag: if has_hbar {
            DetectionSource::HealthBar
        } else if clipped_top || in_portrait_gap {
            DetectionSource::TopEdge
        } else {
            DetectionSource::Badge
        },
        patch_desc,
    })
}

fn nms_detections(
    mut dets: Vec<Detection>,
    bw: f32,
    bh: f32,
    scale: f32,
    cfg: &AppConfig,
) -> Vec<Detection> {
    if dets.is_empty() {
        return dets;
    }
    dets.sort_by(|a, b| {
        b.has_healthbar
            .cmp(&a.has_healthbar)
            .then_with(|| b.confidence.total_cmp(&a.confidence))
            .then_with(|| b.warm_pixels.cmp(&a.warm_pixels))
    });

    let same_rx = bw * cfg.detector.nms_same_band_radius_ratio;
    let same_ry = bh * cfg.detector.nms_same_band_radius_ratio;
    let cross_rx = bw * cfg.detector.nms_cross_band_radius_ratio;
    let cross_ry = bh * cfg.detector.nms_cross_band_radius_ratio;
    let stack_min_dy = 6.5 * scale;

    let mut kept: Vec<Detection> = Vec::with_capacity(dets.len());
    for cand in dets {
        let mut suppress = false;
        for prev in &kept {
            let dx = (cand.cx - prev.cx).abs();
            let dy = (cand.cy - prev.cy).abs();
            if cand.color_band == prev.color_band {
                if cand.has_healthbar
                    && prev.has_healthbar
                    && (cand.y - prev.y).abs() >= stack_min_dy
                {
                    continue;
                }
                let ry = if cand.has_healthbar != prev.has_healthbar {
                    same_ry.max(0.58 * bh)
                } else {
                    same_ry
                };
                if dx < same_rx && dy < ry {
                    suppress = true;
                    break;
                }
            } else if dx < cross_rx && dy < cross_ry {
                suppress = true;
                break;
            }
        }
        if !suppress {
            kept.push(cand);
        }
    }
    kept
}
#[test]
fn shade_extension_requires_connected_same_color_seed() {
    let cfg = AppConfig::default();
    let color = cfg.slots[10];
    let word = |[r, g, b]: [u8; 3], flags: u8| u32::from_le_bytes([32 | flags, r, g, b]);
    let shade = word(color.map(|c| c / 2), 0);
    let friend = word(cfg.slots[3], 8);
    let patch = PackedRoiPatch {
        x: 0,
        y: 0,
        w: 5,
        h: 1,
        data: vec![word(color, 5), shade, shade, friend, shade],
    };
    let mut mask = [1, 0, 0, 0, 0];
    extend_shaded_icon(&patch, &mut mask, 5, &cfg, 1.0);
    assert_eq!(mask, [1, 1, 1, 0, 0]);
}
#[test]
fn shaded_icon_bridges_narrow_dark_ui_gap_but_not_enemy_or_friend_pixels() {
    let cfg = AppConfig::default();
    let color = cfg.slots[10];
    let word = |[r, g, b]: [u8; 3], flags: u8| u32::from_le_bytes([32 | flags, r, g, b]);
    let shade = word(color.map(|c| c / 2), 0);
    let dark = word([16, 16, 16], 0);
    let friend = word(cfg.slots[3], 8);
    let other_enemy = word(cfg.slots[6], 1);
    let patch = |mid| PackedRoiPatch {
        x: 0,
        y: 0,
        w: 6,
        h: 1,
        data: vec![word(color, 5), shade, mid, dark, shade, shade],
    };
    let mut bridged = [1, 0, 0, 0, 0, 0];
    extend_shaded_icon(&patch(dark), &mut bridged, 5, &cfg, 1.0);
    assert_eq!(bridged, [1, 1, 0, 0, 1, 1]);
    for blocker in [friend, other_enemy] {
        let mut blocked = [1, 0, 0, 0, 0, 0];
        extend_shaded_icon(&patch(blocker), &mut blocked, 5, &cfg, 1.0);
        assert_eq!(blocked, [1, 1, 0, 0, 0, 0]);
        let seed_patch = PackedRoiPatch {
            x: 0,
            y: 0,
            w: 4,
            h: 1,
            data: vec![word(color, 5), blocker, dark, shade],
        };
        let mut seed_blocked = [1, 0, 0, 0];
        extend_shaded_icon(&seed_patch, &mut seed_blocked, 5, &cfg, 1.0);
        assert_eq!(seed_blocked, [1, 0, 0, 0]);
    }
}
