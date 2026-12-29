// 移植自 lastseen-rs/crates/app/src/eval_static.rs，来源与改动见扩展 NOTICE.md。
#![forbid(unsafe_code)]
use crate::capture::SharedD3DDevice;
use crate::common::{AppConfig, Detection, builtin_presets};
use crate::vision::{EnemyBadgeDetector, GpuVisionPipeline, MinimapAuxTracker};
use anyhow::Result;
use fast_image_resize::images::Image;
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::Instant;

#[derive(Debug, Deserialize)]
struct GtUnit {
    id: String,
    bbox: [f32; 4],
    color_band: String,
    #[serde(default)]
    overlay_buried: bool,
}

#[derive(Debug, Deserialize)]
struct GtMinimapDot {
    #[allow(dead_code)]
    id: String,
    cx: f32,
    cy: f32,
}

#[derive(Debug, Deserialize)]
struct GtFile {
    enemy_units: Vec<GtUnit>,
    #[serde(default)]
    minimap_enemy_dots: Vec<GtMinimapDot>,
}

#[derive(Debug, Serialize)]
struct ResolutionReport {
    model: String,
    batches: u64,
    inference_median_ms: Option<f32>,
    inference_p95_ms: Option<f32>,
    batch_size: usize,
    input_batch_size: usize,
    warmup_frames: usize,
    warmup_ms: f32,
    candidates: Vec<serde_json::Value>,
    detections: Vec<serde_json::Value>,
    resolution: [u32; 2],
    gt_total: usize,
    gt_non_buried: usize,
    predicted: usize,
    tp: usize,
    fp: usize,
    fn_total: usize,
    missed_ids: Vec<String>,
    fp_coords: Vec<[f32; 2]>,
    recall_total: f32,
    recall_non_buried: f32,
    precision: f32,
    f1: f32,
    mean_center_err_px: f32,
    max_center_err_px: f32,
    gpu_cs_median_ms: f32,
    gpu_cs_p95_ms: f32,
    gpu_wall_median_ms: f32,
    detect_cpu_median_ms: f32,
    total_static_median_ms: f32,
    readback_kb: usize,
    minimap_gt: usize,
    minimap_detected: usize,
    minimap_matched: usize,
    frustum_detected: bool,
}

#[derive(Debug, Serialize)]
struct OrthogonalityReport {
    markers_drawn_3d: usize,
    markers_drawn_minimap: usize,
    dets_before: usize,
    dets_after: usize,
    minimap_before: usize,
    minimap_after: usize,
    added_fp_near_markers: usize,
    passed: bool,
}

#[derive(Debug, Serialize)]
struct LiveSampleReport {
    name: String,
    resolution: [u32; 2],
    preset: String,
    gpu_cs_ms: f32,
    gpu_wall_ms: f32,
    detect_cpu_ms: f32,
    readback_kb: usize,
    detections: usize,
    minimap_dots: usize,
    frustum_detected: bool,
    det_summary: Vec<String>,
}

#[derive(Debug, Serialize)]
struct StaticEvalReport {
    model_startup_ms: f32,
    shot1_2560x1440: ResolutionReport,
    shot1_1920x1080: ResolutionReport,
    static_self_capture_orthogonality: OrthogonalityReport,
    live_multi_terrain_samples: Vec<LiveSampleReport>,
}

fn percentile(sorted: &[f32], p: f32) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f32 * p).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

fn match_gt(
    dets: &[Detection],
    gt: &[GtUnit],
    sx: f32,
    sy: f32,
) -> (usize, usize, Vec<String>, Vec<[f32; 2]>, f32, f32) {
    let gate = 46.0 * sy;
    let mut pairs: Vec<(f32, usize, usize)> = Vec::new();
    for (gi, g) in gt.iter().enumerate() {
        let gcx = 0.5 * (g.bbox[0] + g.bbox[2]) * sx;
        let gcy = 0.5 * (g.bbox[1] + g.bbox[3]) * sy;
        for (di, d) in dets.iter().enumerate() {
            let dist = (d.cx - gcx).hypot(d.cy - gcy);
            if dist <= gate {
                // Slight bonus for exact color-band agreement
                let cost = dist
                    + if d.color_band == g.color_band {
                        0.0
                    } else {
                        8.0
                    };
                pairs.push((cost, gi, di));
            }
        }
    }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut matched_g = vec![false; gt.len()];
    let mut matched_d = vec![false; dets.len()];
    let mut errs = Vec::new();
    for (_, gi, di) in pairs {
        if matched_g[gi] || matched_d[di] {
            continue;
        }
        matched_g[gi] = true;
        matched_d[di] = true;
        let g = &gt[gi];
        let gcx = 0.5 * (g.bbox[0] + g.bbox[2]) * sx;
        let gcy = 0.5 * (g.bbox[1] + g.bbox[3]) * sy;
        errs.push((dets[di].cx - gcx).hypot(dets[di].cy - gcy));
    }

    let tp = errs.len();
    let fp = dets.len().saturating_sub(tp);
    let missed_ids: Vec<String> = gt
        .iter()
        .enumerate()
        .filter(|(i, _)| !matched_g[*i])
        .map(|(_, g)| g.id.clone())
        .collect();
    let fp_coords: Vec<[f32; 2]> = dets
        .iter()
        .enumerate()
        .filter(|(i, _)| !matched_d[*i])
        .map(|(_, d)| [d.cx, d.cy])
        .collect();
    let mean_err = if errs.is_empty() {
        0.0
    } else {
        errs.iter().sum::<f32>() / errs.len() as f32
    };
    let max_err = errs.iter().copied().fold(0.0f32, f32::max);
    (tp, fp, missed_ids, fp_coords, mean_err, max_err)
}

#[allow(clippy::too_many_arguments)]
fn eval_one_res(
    gpu: &mut GpuVisionPipeline,
    rgba: &[u8],
    w: u32,
    h: u32,
    gt: &GtFile,
    cfg: &AppConfig,
    original: (u32, u32),
    model: &mut crate::vision::CandidateClassifier,
) -> Result<(ResolutionReport, Vec<Detection>, usize)> {
    let tex = gpu.upload_rgba_texture(w, h, rgba)?;
    let mut det = EnemyBadgeDetector::new();
    let mut mm = MinimapAuxTracker::new();

    // Warmup GPU & CPU caches
    model.verdicts = None;
    let warmup = Instant::now();
    for _ in 0..8 {
        let g = gpu.process_gpu_texture(&tex, w, h, cfg, &[], true)?;
        let _ = det.detect_from_gpu(&g, cfg, Some(model));
    }

    let warmup_ms = warmup.elapsed().as_secs_f32() * 1000.;
    let mut inference = Vec::new();
    let start_batches = model.batches;
    let mut cs_ms = Vec::with_capacity(20);
    let mut wall_ms = Vec::with_capacity(20);
    let mut det_ms = Vec::with_capacity(20);
    let mut tot_ms = Vec::with_capacity(20);
    let mut last_dets = Vec::new();
    let mut last_rb = 0usize;
    let mut last_mm_dots = Vec::new();
    let mut frustum_ok = false;

    for i in 0..20 {
        if i == 19 {
            model.verdicts = Some(Vec::new());
        }
        let g = gpu.process_gpu_texture(&tex, w, h, cfg, &[], true)?;
        let t0 = Instant::now();
        let d = det.detect_from_gpu(&g, cfg, Some(model));
        if model.last_ms > 0. && model.backend() != "geometry" {
            inference.push(model.last_ms);
        }
        let d_ms = t0.elapsed().as_secs_f32() * 1000.0;
        if let Some(mmp) = &g.minimap_patch
            && let Some(st) = mm.update_from_packed(mmp, h, i as f64 * 0.05, cfg)
        {
            last_mm_dots = st.active_dots;
            frustum_ok = st.frustum_centroid.is_some();
        }
        cs_ms.push(g.gpu_cs_ms);
        wall_ms.push(g.gpu_wall_ms);
        det_ms.push(d_ms);
        tot_ms.push(g.gpu_wall_ms + d_ms);
        last_rb = g.readback_bytes;
        if i == 19
            && let Some(dir) = std::env::var_os("BAX_EVAL_TILES")
        {
            let dir = Path::new(&dir).join(format!("{w}x{h}"));
            std::fs::create_dir_all(&dir)?;
            let tiles = crate::vision::classifier::crops(
                model.verdicts.as_deref().unwrap_or_default(),
                &g.roi_patches,
            );
            for (index, chunk) in tiles.as_chunks::<6912>().0.iter().enumerate() {
                let rgb: Vec<u8> = (0..2304)
                    .flat_map(|px| (0..3).map(move |c| (chunk[px + c * 2304] * 255.).round() as u8))
                    .collect();
                image::save_buffer(
                    dir.join(format!("{index}.png")),
                    &rgb,
                    48,
                    48,
                    image::ColorType::Rgb8,
                )?;
            }
        }
        last_dets = d;
    }

    inference.sort_by(f32::total_cmp);
    cs_ms.sort_by(f32::total_cmp);
    wall_ms.sort_by(f32::total_cmp);
    det_ms.sort_by(f32::total_cmp);
    tot_ms.sort_by(f32::total_cmp);

    let sx = w as f32 / original.0 as f32;
    let sy = h as f32 / original.1 as f32;
    let (tp, fp, missed_ids, fp_coords, mean_err, max_err) =
        match_gt(&last_dets, &gt.enemy_units, sx, sy);

    let gt_total = gt.enemy_units.len();
    let gt_non_buried = gt.enemy_units.iter().filter(|u| !u.overlay_buried).count();
    let recall_total = tp as f32 / gt_total.max(1) as f32;
    let non_buried_missed = gt
        .enemy_units
        .iter()
        .filter(|u| !u.overlay_buried && missed_ids.contains(&u.id))
        .count();
    let recall_non_buried =
        (gt_non_buried.saturating_sub(non_buried_missed)) as f32 / gt_non_buried.max(1) as f32;
    let precision = tp as f32 / (tp + fp).max(1) as f32;
    let f1 = if precision + recall_total > 0.0 {
        2.0 * precision * recall_total / (precision + recall_total)
    } else {
        0.0
    };

    let mut mm_matched = 0usize;
    let mut used_mm = vec![false; last_mm_dots.len()];
    for gdot in &gt.minimap_enemy_dots {
        let gx = gdot.cx * sx;
        let gy = gdot.cy * sy;
        if let Some((idx, _)) = last_mm_dots
            .iter()
            .enumerate()
            .filter(|(i, _)| !used_mm[*i])
            .min_by(|(_, a), (_, b)| {
                (a.cx - gx)
                    .hypot(a.cy - gy)
                    .total_cmp(&(b.cx - gx).hypot(b.cy - gy))
            })
            && (last_mm_dots[idx].cx - gx).hypot(last_mm_dots[idx].cy - gy) <= 14.0 * sy
        {
            used_mm[idx] = true;
            mm_matched += 1;
        }
    }

    let report = ResolutionReport {
        candidates:model.verdicts.take().unwrap_or_default().iter().enumerate().map(|(index,d)| {
            let v=d.classification.unwrap_or_default();
            serde_json::json!({"index":index,"center":[d.cx,d.cy],"bbox":[d.x,d.y,d.x+d.w,d.y+d.h],"rgb":d.display_rgb,"source":d.source_tag,"logits":v,"enemy":v[0]>v[1]&&v[0]>v[2]})
        }).collect(),
        warmup_frames:8,
        warmup_ms,
        batch_size:model.last_batch_size,
        input_batch_size:model.input_batch_size,
        inference_p95_ms:inference.get((inference.len()*95).div_ceil(100).saturating_sub(1)).copied(),
        model:model.status.clone(),
        batches:model.batches-start_batches,
        inference_median_ms:inference.get(inference.len()/2).copied(),
        detections:last_dets.iter().map(|d|serde_json::json!({"center":[d.cx,d.cy],"bbox":[d.x,d.y,d.x+d.w,d.y+d.h],"logits":d.classification,"slot":d.color_band_idx,"hue":d.peak_hue,"dark_ratio":d.dark_ratio,"rgb":d.display_rgb,"source":d.source_tag})).collect(),
        resolution:[w,h],
        gt_total,
        gt_non_buried,
        predicted: last_dets.len(),
        tp,
        fp,
        fn_total: gt_total.saturating_sub(tp),
        missed_ids,
        fp_coords,
        recall_total,
        recall_non_buried,
        precision,
        f1,
        mean_center_err_px: mean_err,
        max_center_err_px: max_err,
        gpu_cs_median_ms: percentile(&cs_ms, 0.5),
        gpu_cs_p95_ms: percentile(&cs_ms, 0.95),
        gpu_wall_median_ms: percentile(&wall_ms, 0.5),
        detect_cpu_median_ms: percentile(&det_ms, 0.5),
        total_static_median_ms: percentile(&tot_ms, 0.5),
        readback_kb: last_rb / 1024,
        minimap_gt: gt.minimap_enemy_dots.len(),
        minimap_detected: last_mm_dots.len(),
        minimap_matched: mm_matched,
        frustum_detected: frustum_ok,
    };

    Ok((report, last_dets, last_mm_dots.len()))
}

fn blend_pixel(rgba: &mut [u8], w: u32, h: u32, x: i32, y: i32, col: [u8; 3], alpha: f32) {
    if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
        return;
    }
    let idx = ((y as u32 * w + x as u32) * 4) as usize;
    for c in 0..3 {
        let v = rgba[idx + c] as f32 * (1.0 - alpha) + col[c] as f32 * alpha;
        rgba[idx + c] = v.round().clamp(0.0, 255.0) as u8;
    }
}

fn draw_synthetic_ghost_marker(rgba: &mut [u8], w: u32, h: u32, cx: i32, cy: i32, r: i32) {
    // Ivory/cyan tactical ghost diamond + radial ring (never warm saturated enemy hues)
    for dy in -r..=r {
        for dx in -r..=r {
            let manhattan = dx.abs() + dy.abs();
            let dist = ((dx * dx + dy * dy) as f32).sqrt();
            if (manhattan - r).abs() <= 1 {
                blend_pixel(rgba, w, h, cx + dx, cy + dy, [242, 238, 224], 0.85);
            } else if (dist - (r as f32 * 0.72)).abs() <= 1.2 {
                blend_pixel(rgba, w, h, cx + dx, cy + dy, [195, 220, 235], 0.80);
            }
        }
    }
}

pub fn run_static_eval(
    shot_path: &Path,
    gt_path: &Path,
    cfg: AppConfig,
    model_path: &Path,
) -> Result<serde_json::Value> {
    let img = super::read_image(shot_path)?;
    let gt: GtFile = serde_json::from_str(&std::fs::read_to_string(gt_path)?)?;
    let mut model = crate::vision::CandidateClassifier::with_backend(
        model_path,
        &cfg.detector.inference_backend,
    );
    let d3d = SharedD3DDevice::new()?;
    let mut gpu = GpuVisionPipeline::new(d3d)?;

    let (w, h) = img.dimensions();
    let (rep_1440, dets_before, mm_before) =
        eval_one_res(&mut gpu, img.as_raw(), w, h, &gt, &cfg, (w, h), &mut model)?;

    // 1920x1080 SIMD resize
    let src_img = Image::from_vec_u8(w, h, img.as_raw().to_vec(), PixelType::U8x4)?;
    let mut dst_img = Image::new(1920, 1080, PixelType::U8x4);
    let mut resizer = Resizer::new();
    let opts = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::Box));
    resizer.resize(&src_img, &mut dst_img, Some(&opts))?;
    let (rep_1080, _, _) = eval_one_res(
        &mut gpu,
        dst_img.buffer(),
        1920,
        1080,
        &gt,
        &cfg,
        (w, h),
        &mut model,
    )?;

    // Static self-capture orthogonality test
    let mut painted = img.as_raw().to_vec();
    let marker_pts_3d: Vec<(i32, i32)> = (0..14)
        .map(|i| (520 + (i % 7) * 240, 320 + (i / 7) * 260))
        .collect();
    for &(mx, my) in &marker_pts_3d {
        draw_synthetic_ghost_marker(&mut painted, w, h, mx, my, 24);
    }
    let marker_pts_mm = [(140, 1140), (190, 1160), (240, 1210), (175, 1275)];
    for &(mx, my) in &marker_pts_mm {
        draw_synthetic_ghost_marker(&mut painted, w, h, mx, my, 7);
    }
    let tex_p = gpu.upload_rgba_texture(w, h, &painted)?;
    let gp = gpu.process_gpu_texture(&tex_p, w, h, &cfg, &[], true)?;
    let mut det = EnemyBadgeDetector::new();
    let dets_after = det.detect_from_gpu(&gp, &cfg, Some(&mut model));
    let mut mm = MinimapAuxTracker::new();
    let mm_after = gp
        .minimap_patch
        .as_ref()
        .and_then(|p| mm.update_from_packed(p, h, 1.0, &cfg))
        .map(|s| s.active_dots.len())
        .unwrap_or(0);
    let added_fp_near = dets_after
        .iter()
        .filter(|d| {
            marker_pts_3d
                .iter()
                .any(|&(mx, my)| (d.cx - mx as f32).hypot(d.cy - my as f32) < 42.0)
        })
        .count();

    let ortho = OrthogonalityReport {
        markers_drawn_3d: marker_pts_3d.len(),
        markers_drawn_minimap: marker_pts_mm.len(),
        dets_before: dets_before.len(),
        dets_after: dets_after.len(),
        minimap_before: mm_before,
        minimap_after: mm_after,
        added_fp_near_markers: added_fp_near,
        passed: added_fp_near == 0 && dets_after.len() == dets_before.len(),
    };

    // Multi-terrain live sample evaluation (6 samples)
    let presets = builtin_presets();
    let mut forest_cfg = presets
        .iter()
        .find(|p| p.id == "green_forest_day")
        .map(|p| AppConfig {
            detector: p.detector.clone(),
            ..Default::default()
        })
        .unwrap_or_default();

    forest_cfg.set_slots(cfg.slots);
    let sample_names = [
        "live_probe_01.png",
        "live_sample_02.png",
        "live_sample_03.png",
        "live_sample_04.png",
        "live_sample_05.png",
        "live_sample_06.png",
    ];
    let mut live_reports = Vec::new();
    for (idx, name) in sample_names.iter().enumerate() {
        let p = shot_path
            .parent()
            .and_then(Path::parent)
            .unwrap_or(Path::new("."))
            .join("samples")
            .join(name);
        if !p.exists() {
            continue;
        }
        let s_img = image::open(&p)?.to_rgba8();
        let (sw, sh) = s_img.dimensions();
        let stex = gpu.upload_rgba_texture(sw, sh, s_img.as_raw())?;
        // Warmup once so upload DMA does not bias timing
        let _ = gpu.process_gpu_texture(&stex, sw, sh, &forest_cfg, &[], true)?;
        let g = gpu.process_gpu_texture(&stex, sw, sh, &forest_cfg, &[], true)?;
        let t0 = Instant::now();
        let ds = det.detect_from_gpu(&g, &forest_cfg, Some(&mut model));
        let d_ms = t0.elapsed().as_secs_f32() * 1000.0;
        let mms = g
            .minimap_patch
            .as_ref()
            .and_then(|mp| mm.update_from_packed(mp, sh, idx as f64, &forest_cfg));
        live_reports.push(LiveSampleReport {
            name: (*name).to_string(),
            resolution: [sw, sh],
            preset: "green_forest_day".into(),
            gpu_cs_ms: g.gpu_cs_ms,
            gpu_wall_ms: g.gpu_wall_ms,
            detect_cpu_ms: d_ms,
            readback_kb: g.readback_bytes / 1024,
            detections: ds.len(),
            minimap_dots: mms.as_ref().map(|m| m.active_dots.len()).unwrap_or(0),
            frustum_detected: mms.as_ref().is_some_and(|m| m.frustum_centroid.is_some()),
            det_summary: ds
                .iter()
                .map(|d| {
                    format!(
                        "({:.0},{:.0}) {} {:?} conf={:.2}",
                        d.cx, d.cy, d.color_band, d.source_tag, d.confidence
                    )
                })
                .collect(),
        });
    }

    let full = StaticEvalReport {
        model_startup_ms: model.startup_ms,
        shot1_2560x1440: rep_1440,
        shot1_1920x1080: rep_1080,
        static_self_capture_orthogonality: ortho,
        live_multi_terrain_samples: live_reports,
    };

    Ok(serde_json::to_value(full)?)
}
