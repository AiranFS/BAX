// 移植自 lastseen-rs/crates/app/src/eval_dynamic.rs，来源与改动见扩展 NOTICE.md。
#![forbid(unsafe_code)]
use crate::common::{AppConfig, Detection, DetectionSource, MotionEstimate};
use anyhow::{Context, Result};

type CameraPose = (f32, f32, f32, f32, bool, bool, Option<(f32, f32, f32)>);
use crate::tracker::MultiTargetTracker;
use crate::vision::{CameraMotionEstimator, EnemyBadgeDetector};
use serde::Serialize;
use std::path::Path;
use std::time::Instant;

#[derive(Debug, Serialize)]
struct LifecycleResult {
    tentative_hidden_frame1: bool,
    active_confirmed_frame2: bool,
    short_occlusion_held: bool,
    alpha_at_0_5s: f32,
    alpha_at_7_5s: f32,
    expired_after_ttl: bool,
    clear_removed_last_seen: usize,
    clear_preserved_active: u32,
    passed: bool,
}

#[derive(Debug, Serialize)]
struct AntiGhostResult {
    moving_frames: usize,
    transient_occlusions: usize,
    ghost_markers_spawned: usize,
    ghost_suppressions: u64,
    long_occlusion_sec: f64,
    markers_before_return: usize,
    markers_after_return: usize,
    passed: bool,
}

#[derive(Debug, Serialize)]
struct ReassocResult {
    unique_reassoc_count: u64,
    unique_residual_markers: usize,
    ambiguous_twin_skips: u64,
    ambiguous_twin_preserved_markers: usize,
    passed: bool,
}

#[derive(Debug, Serialize)]
struct CameraScenarioReport {
    name: String,
    frames: usize,
    visible_frames: usize,
    detected_frames: usize,
    target_id: Option<u64>,
    missing_marker_frames: Vec<usize>,
    extra_marker_frames: usize,
    model: String,
    batches: u64,
    trace: Vec<serde_json::Value>,
    mean_compensated_err_px: f32,
    max_compensated_err_px: f32,
    mean_fixed_baseline_err_px: f32,
    max_fixed_baseline_err_px: f32,
    relocalizations: u64,
    offscreen_hidden_verified: bool,
    median_motion_ms: f32,
    passed: bool,
}

#[derive(Debug, Serialize)]
struct DynamicEvalReport {
    lifecycle_and_clear: LifecycleResult,
    moving_unit_anti_ghosting: AntiGhostResult,
    reassoc_unique_and_ambiguous_twin: ReassocResult,
    camera_scenarios: Vec<CameraScenarioReport>,
    all_passed: bool,
}

fn synthetic_det(cx: f32, cy: f32, band: &str, desc_seed: f32) -> Detection {
    let mut desc = vec![0.0f32; 192];
    for (i, slot) in desc.iter_mut().enumerate() {
        *slot = ((i as f32 * 0.17 + desc_seed).sin() * 0.5 + 0.5).max(0.05);
    }
    let norm = desc.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-6);
    for v in &mut desc {
        *v /= norm;
    }
    Detection {
        x: cx - 36.0,
        y: cy - 30.0,
        w: 72.0,
        h: 60.0,
        cx,
        cy,
        color_band_idx: 0,
        color_band: band.to_string(),
        display_rgb: [255, 110, 82],
        peak_hue: 5.0,
        classification: None,
        confidence: 0.88,
        has_healthbar: true,
        dark_ratio: 0.48,
        warm_pixels: 380,
        source_tag: DetectionSource::HealthBar,
        patch_desc: desc,
    }
}

fn id_motion(seq: u64, ts: f64, kf: Option<u64>) -> MotionEstimate {
    MotionEstimate {
        frame_seq: seq,
        timestamp_sec: ts,
        current_keyframe_id: kf,
        ..Default::default()
    }
}

/// Crop a view from a large terrain RGBA canvas with center (cx, cy), scale, and rotation (rad).
#[allow(clippy::too_many_arguments)]
fn render_camera_view(
    world_rgba: &[u8],
    ww: u32,
    wh: u32,
    vw: u32,
    vh: u32,
    cam_cx: f32,
    cam_cy: f32,
    zoom: f32,
    angle_rad: f32,
    explosion_at: Option<(f32, f32, f32)>,
) -> Vec<u8> {
    let mut out = vec![0u8; (vw * vh * 4) as usize];
    let cos_a = angle_rad.cos();
    let sin_a = angle_rad.sin();
    let inv_zoom = 1.0 / zoom.max(0.2);
    let hvw = vw as f32 * 0.5;
    let hvh = vh as f32 * 0.5;

    for y in 0..vh {
        let dy = (y as f32 - hvh) * inv_zoom;
        let row_out = (y * vw * 4) as usize;
        for x in 0..vw {
            let dx = (x as f32 - hvw) * inv_zoom;
            let wx = cam_cx + dx * cos_a - dy * sin_a;
            let wy = cam_cy + dx * sin_a + dy * cos_a;
            let ix = wx.round().clamp(0.0, (ww - 1) as f32) as u32;
            let iy = wy.round().clamp(0.0, (wh - 1) as f32) as u32;
            let s = ((iy * ww + ix) * 4) as usize;
            let d = row_out + (x * 4) as usize;
            out[d..d + 4].copy_from_slice(&world_rgba[s..s + 4]);
        }
    }

    if let Some((ex, ey, rad)) = explosion_at {
        let r_i = rad.ceil() as i32;
        let ex_i = ex.round() as i32;
        let ey_i = ey.round() as i32;
        for dy in -r_i..=r_i {
            let py = ey_i + dy;
            if py < 0 || py >= vh as i32 {
                continue;
            }
            for dx in -r_i..=r_i {
                let px = ex_i + dx;
                if px < 0 || px >= vw as i32 {
                    continue;
                }
                let dist = ((dx * dx + dy * dy) as f32).sqrt();
                if dist <= rad {
                    let t = 1.0 - dist / rad;
                    let idx = ((py as u32 * vw + px as u32) * 4) as usize;
                    out[idx] = 255;
                    out[idx + 1] = (170.0 + 85.0 * t).min(255.0) as u8;
                    out[idx + 2] = (50.0 + 180.0 * t * t).min(255.0) as u8;
                }
            }
        }
    }
    out
}

/// Project a fixed world point into the rendered camera view.
#[allow(clippy::too_many_arguments)]
fn world_to_view(
    wx: f32,
    wy: f32,
    vw: u32,
    vh: u32,
    cam_cx: f32,
    cam_cy: f32,
    zoom: f32,
    angle_rad: f32,
) -> (f32, f32) {
    let dx = wx - cam_cx;
    let dy = wy - cam_cy;
    let cos_a = angle_rad.cos();
    let sin_a = angle_rad.sin();
    let rx = dx * cos_a + dy * sin_a;
    let ry = -dx * sin_a + dy * cos_a;
    (vw as f32 * 0.5 + rx * zoom, vh as f32 * 0.5 + ry * zoom)
}

#[allow(clippy::too_many_arguments)]
fn paste_patch(
    canvas: &mut [u8],
    cw: u32,
    ch: u32,
    patch: &[u8],
    pw: u32,
    ph: u32,
    cx: f32,
    cy: f32,
) {
    let x0 = (cx - pw as f32 * 0.5).round() as i32;
    let y0 = (cy - ph as f32 * 0.5).round() as i32;
    for py in 0..ph as i32 {
        let dy = y0 + py;
        if dy < 0 || dy >= ch as i32 {
            continue;
        }
        for px in 0..pw as i32 {
            let dx = x0 + px;
            if dx < 0 || dx >= cw as i32 {
                continue;
            }
            let si = ((py as u32 * pw + px as u32) * 4) as usize;
            let di = ((dy as u32 * cw + dx as u32) * 4) as usize;
            canvas[di..di + 4].copy_from_slice(&patch[si..si + 4]);
        }
    }
}

fn crop_rgba(src: &[u8], sw: u32, x1: u32, y1: u32, x2: u32, y2: u32) -> (u32, u32, Vec<u8>) {
    let pw = x2 - x1;
    let ph = y2 - y1;
    let mut out = vec![0u8; (pw * ph * 4) as usize];
    for y in 0..ph {
        let si = (((y1 + y) * sw + x1) * 4) as usize;
        let di = (y * pw * 4) as usize;
        out[di..di + (pw * 4) as usize].copy_from_slice(&src[si..si + (pw * 4) as usize]);
    }
    (pw, ph, out)
}

fn run_lifecycle_test(cfg: &AppConfig) -> LifecycleResult {
    let mut trk = MultiTargetTracker::new();
    let d = synthetic_det(1100.0, 620.0, "orange_amber", 1.0);
    let m1 = trk.update(
        std::slice::from_ref(&d),
        &id_motion(1, 0.0, Some(1)),
        None,
        1920,
        1080,
        cfg,
    );
    let tentative_hidden = m1.is_empty() && trk.stats.active_count == 0;

    let m2 = trk.update(
        std::slice::from_ref(&d),
        &id_motion(2, 0.1, Some(1)),
        None,
        1920,
        1080,
        cfg,
    );
    let active_confirmed = m2.is_empty() && trk.stats.active_count == 1;

    // Short 0.20s occlusion (< 0.35s base grace) must NOT drop LastSeen
    let m3 = trk.update(&[], &id_motion(3, 0.25, Some(1)), None, 1920, 1080, cfg);
    let short_occ_held = m3.is_empty();

    // Disappear > 0.35s -> LastSeen
    let _ = trk.update(&[], &id_motion(4, 0.55, Some(1)), None, 1920, 1080, cfg);
    let m_05 = trk.update(&[], &id_motion(5, 0.95, Some(1)), None, 1920, 1080, cfg);
    let alpha_05 = m_05.first().map(|m| m.alpha).unwrap_or(0.0);

    let m_75 = trk.update(&[], &id_motion(6, 7.95, Some(1)), None, 1920, 1080, cfg);
    let alpha_75 = m_75.first().map(|m| m.alpha).unwrap_or(0.0);

    let m_exp = trk.update(&[], &id_motion(7, 10.7, Some(1)), None, 1920, 1080, cfg);
    let expired = m_exp.is_empty();

    // Test F8 clear_last_seen preserves Active while clearing LastSeen
    let d_act = synthetic_det(600.0, 500.0, "red_crimson", 2.0);
    let d_ls = synthetic_det(1400.0, 500.0, "yellow", 3.0);
    trk.update(
        &[d_act.clone(), d_ls.clone()],
        &id_motion(8, 12.0, Some(2)),
        None,
        1920,
        1080,
        cfg,
    );
    trk.update(
        &[d_act.clone(), d_ls],
        &id_motion(9, 12.1, Some(2)),
        None,
        1920,
        1080,
        cfg,
    );
    trk.update(
        std::slice::from_ref(&d_act),
        &id_motion(10, 12.2, Some(2)),
        None,
        1920,
        1080,
        cfg,
    );
    let m_before_clr = trk.update(
        std::slice::from_ref(&d_act),
        &id_motion(11, 12.7, Some(2)),
        None,
        1920,
        1080,
        cfg,
    );
    let had_ls = m_before_clr.len() == 1;
    let cleared = trk.clear_last_seen();
    let _ = trk.build_render_markers(12.75, 1920, 1080, cfg);
    let active_after = trk.stats.active_count;

    let passed = tentative_hidden
        && active_confirmed
        && short_occ_held
        && alpha_05 > 0.90
        && alpha_75 < 0.72
        && alpha_75 > 0.20
        && expired
        && had_ls
        && cleared == 1
        && active_after == 1;

    LifecycleResult {
        tentative_hidden_frame1: tentative_hidden,
        active_confirmed_frame2: active_confirmed,
        short_occlusion_held: short_occ_held,
        alpha_at_0_5s: alpha_05,
        alpha_at_7_5s: alpha_75,
        expired_after_ttl: expired,
        clear_removed_last_seen: cleared,
        clear_preserved_active: active_after,
        passed,
    }
}

fn run_anti_ghost_test(cfg: &AppConfig) -> AntiGhostResult {
    let mut trk = MultiTargetTracker::new();
    let mut ghosts_spawned = 0usize;
    let mut x = 600.0f32;
    let mut ts = 0.0f64;

    // 25 frames of a vehicle moving steadily at 140 px/s, with two 0.55s transient occlusions
    for (seq, step) in (1u64..).zip(0..25) {
        let occluded = (7..=11).contains(&step) || (17..=20).contains(&step);
        let dets = if occluded {
            Vec::new()
        } else {
            vec![synthetic_det(x, 580.0, "orange_amber", 4.0)]
        };
        let markers = trk.update(&dets, &id_motion(seq, ts, Some(1)), None, 2560, 1440, cfg);
        ghosts_spawned += markers.len();
        x += 14.0;
        ts += 0.1;
    }

    // 同一移动单位长时间遮挡后状态图标改变，外观匹配失败，走运动消标分支。
    let mut moving = MultiTargetTracker::new();
    let mut markers_before_return = 0;
    for step in 0..=20u64 {
        let mut obs = synthetic_det(600.0 + step as f32 * 8.0, 580.0, "orange_amber", 4.0);
        obs.patch_desc[96..].fill(0.0);
        let detections = if step <= 8 { vec![obs] } else { Vec::new() };
        let m = moving.update(
            &detections,
            &id_motion(step + 1, step as f64 / 10., Some(1)),
            None,
            2560,
            1440,
            cfg,
        );
        if step == 20 {
            markers_before_return = m.len();
        }
    }
    let mut reappeared = synthetic_det(768., 580., "orange_amber", 2.0);
    reappeared.patch_desc[..96].fill(0.0);
    let after = moving.update(
        &[reappeared],
        &id_motion(22, 2.1, Some(1)),
        None,
        2560,
        1440,
        cfg,
    );
    let suppressed = moving.stats.total_ghost_suppressions;
    AntiGhostResult {
        long_occlusion_sec: 1.2,
        markers_before_return,
        markers_after_return: after.len(),
        moving_frames: 25,
        transient_occlusions: 2,

        ghost_markers_spawned: ghosts_spawned,
        ghost_suppressions: suppressed,
        passed: ghosts_spawned == 0
            && markers_before_return == 1
            && after.is_empty()
            && suppressed >= 1,
    }
}

fn run_reassoc_test(cfg: &AppConfig) -> ReassocResult {
    let mut trk = MultiTargetTracker::new();
    let d1 = synthetic_det(900.0, 520.0, "red_crimson", 5.0);
    trk.update(
        std::slice::from_ref(&d1),
        &id_motion(1, 0.0, Some(1)),
        None,
        1920,
        1080,
        cfg,
    );
    trk.update(
        std::slice::from_ref(&d1),
        &id_motion(2, 0.1, Some(1)),
        None,
        1920,
        1080,
        cfg,
    );
    trk.update(&[], &id_motion(3, 0.2, Some(1)), None, 1920, 1080, cfg);
    let ls = trk.update(&[], &id_motion(4, 0.65, Some(1)), None, 1920, 1080, cfg);
    assert_eq!(ls.len(), 1);
    // Unique re-appearance nearby -> re-associates cleanly
    let d1_re = synthetic_det(912.0, 524.0, "red_crimson", 5.0);
    let after_re = trk.update(&[d1_re], &id_motion(5, 1.1, Some(1)), None, 1920, 1080, cfg);
    let unique_reassoc = trk.stats.total_reassociations;
    let unique_residual = after_re.len();

    // Ambiguous twins 18px apart
    let mut trk2 = MultiTargetTracker::new();
    let t_a = synthetic_det(1000.0, 500.0, "red_crimson", 6.0);
    let t_b = synthetic_det(1018.0, 500.0, "red_crimson", 6.0);
    trk2.update(
        &[t_a.clone(), t_b.clone()],
        &id_motion(1, 0.0, Some(1)),
        None,
        1920,
        1080,
        cfg,
    );
    trk2.update(
        &[t_a, t_b],
        &id_motion(2, 0.1, Some(1)),
        None,
        1920,
        1080,
        cfg,
    );
    trk2.update(&[], &id_motion(3, 0.2, Some(1)), None, 1920, 1080, cfg);
    let _ = trk2.update(&[], &id_motion(4, 0.65, Some(1)), None, 1920, 1080, cfg);
    let mid = synthetic_det(1009.0, 500.0, "red_crimson", 6.0);
    let after_twin = trk2.update(&[mid], &id_motion(5, 1.0, Some(1)), None, 1920, 1080, cfg);

    let passed = unique_reassoc == 1
        && unique_residual == 0
        && trk2.stats.total_conservative_skips >= 1
        && after_twin.len() == 2;

    ReassocResult {
        unique_reassoc_count: unique_reassoc,
        unique_residual_markers: unique_residual,
        ambiguous_twin_skips: trk2.stats.total_conservative_skips,
        ambiguous_twin_preserved_markers: after_twin.len(),
        passed,
    }
}

#[allow(clippy::too_many_arguments)]
fn run_camera_scenario(
    name: &str,
    world: &[u8],
    ww: u32,
    wh: u32,
    badge: &(u32, u32, Vec<u8>),
    target_world: (f32, f32),
    poses: &[CameraPose], // (cam_x, cam_y, zoom, rot, unit_visible, blank_offscreen, explosion)
    cfg: &AppConfig,
    require_offscreen_hide: bool,
) -> CameraScenarioReport {
    let vw = 1280u32;
    let vh = 720u32;
    let mut est = CameraMotionEstimator::new();
    let mut det = EnemyBadgeDetector::new();
    let mut model = crate::vision::CandidateClassifier::with_backend(
        Path::new(
            cfg.detector
                .onnx_classifier_path
                .as_deref()
                .unwrap_or_default(),
        ),
        &cfg.detector.inference_backend,
    );
    let mut trk = MultiTargetTracker::new();

    let mut visible_frames = 0usize;
    let mut detected_frames = 0usize;
    let mut target_id = None;
    let mut missing_marker_frames = Vec::new();
    let mut extra_marker_frames = 0;
    let mut trace = Vec::new();
    let mut comp_errs = Vec::new();
    let mut base_errs = Vec::new();
    let mut motion_times = Vec::new();
    let mut pinned_view_pos: Option<(f32, f32)> = None;
    let mut offscreen_hidden_verified = false;
    let mut had_visible_after_reloc = false;
    let mut saw_offscreen = false;

    for (idx, &(cx, cy, zoom, rot, unit_vis, is_blank, expl)) in poses.iter().enumerate() {
        let ts = idx as f64 * 0.16;
        let (tx, ty) = world_to_view(target_world.0, target_world.1, vw, vh, cx, cy, zoom, rot);

        let (luma, dets) = if is_blank {
            (vec![12u8; 640 * 360], Vec::new())
        } else {
            let mut frame = render_camera_view(world, ww, wh, vw, vh, cx, cy, zoom, rot, expl);
            if unit_vis {
                paste_patch(&mut frame, vw, vh, &badge.2, badge.0, badge.1, tx, ty);
            }
            let luma = est.rgba_to_luma_downscaled(&frame, vw, vh, 640, 360);
            let (dets, _) = det.detect_from_rgba_cpu(&frame, vw, vh, cfg, Some(&mut model));
            if unit_vis {
                trace.push(serde_json::json!({"frame":idx,"target":[tx,ty],"detections":dets.iter().map(|d|[d.cx,d.cy]).collect::<Vec<_>>()}));
            }
            if unit_vis {
                visible_frames += 1;
                if dets.iter().any(|d| (d.cx - tx).hypot(d.cy - ty) < 16.) {
                    detected_frames += 1;
                }
            }
            (luma, dets)
        };

        let t_m = Instant::now();
        let motion = est.estimate(&luma, 640, 360, vw, vh, ts, cfg, None, &[]);
        motion_times.push(t_m.elapsed().as_secs_f32() * 1000.0);

        let markers = trk.update(&dets, &motion, None, vw, vh, cfg);
        if unit_vis {
            target_id = trk.observed_id(ts, tx, ty, 16.0);
        }

        if is_blank {
            saw_offscreen = true;
            if markers.is_empty() && trk.stats.offscreen_hidden_count >= 1 {
                offscreen_hidden_verified = true;
            }
            continue;
        }

        // 从两个可见帧确认的目标开始计分。列表按 ID 排序，首项可能是其他目标。
        if !unit_vis {
            let other_ids: Vec<_> = markers
                .iter()
                .map(|m| m.id)
                .filter(|id| Some(*id) != target_id)
                .collect();
            extra_marker_frames += usize::from(!other_ids.is_empty());
            let Some(marker) = markers.iter().find(|m| Some(m.id) == target_id) else {
                // 固定序列最初两个遮挡帧为确认宽限期，之后逐帧检查连续性。
                if idx >= 4 {
                    missing_marker_frames.push(idx);
                    trace.push(serde_json::json!({"frame":idx, "target":[tx,ty], "missing_id":target_id, "other_ids":other_ids}));
                }
                continue;
            };
            if pinned_view_pos.is_none() {
                pinned_view_pos = Some((marker.x, marker.y));
            }
            let err = (marker.x - tx).hypot(marker.y - ty);
            trace.push(serde_json::json!({"frame":idx,"target":[tx,ty],"marker":[marker.x,marker.y],"marker_id":marker.id,"other_ids":other_ids,"error":err,"motion":format!("{:?}",motion.method),"lost":motion.lost}));
            comp_errs.push(err);
            if let Some((px, py)) = pinned_view_pos {
                base_errs.push((px - tx).hypot(py - ty));
            }
            if saw_offscreen {
                had_visible_after_reloc = true;
            }
        }
    }

    motion_times.sort_by(f32::total_cmp);
    let med_mot = motion_times
        .get(motion_times.len() / 2)
        .copied()
        .unwrap_or(0.0);
    let mean_c = if comp_errs.is_empty() {
        999.0
    } else {
        comp_errs.iter().sum::<f32>() / comp_errs.len() as f32
    };
    let max_c = comp_errs.iter().copied().fold(0.0f32, f32::max);
    let mean_b = if base_errs.is_empty() {
        0.0
    } else {
        base_errs.iter().sum::<f32>() / base_errs.len() as f32
    };
    let max_b = base_errs.iter().copied().fold(0.0f32, f32::max);

    let passed = target_id.is_some()
        && missing_marker_frames.is_empty()
        && visible_frames >= 2
        && detected_frames == visible_frames
        && !comp_errs.is_empty()
        && mean_c < 8.0
        && max_c < 16.0
        && (!require_offscreen_hide
            || (offscreen_hidden_verified
                && had_visible_after_reloc
                && trk.stats.total_relocalizations >= 1));

    CameraScenarioReport {
        name: name.to_string(),
        trace,
        frames: poses.len(),
        visible_frames,
        detected_frames,
        target_id,
        missing_marker_frames,
        extra_marker_frames,
        model: model.status.clone(),
        batches: model.batches,
        mean_compensated_err_px: mean_c,
        max_compensated_err_px: max_c,
        mean_fixed_baseline_err_px: mean_b,
        max_fixed_baseline_err_px: max_b,
        relocalizations: trk.stats.total_relocalizations,
        offscreen_hidden_verified,
        median_motion_ms: med_mot,
        passed,
    }
}

pub fn run_dynamic_eval_with_gt(
    image_path: &Path,
    gt_path: Option<&Path>,
    model_path: &Path,
    inference_backend: &str,
) -> Result<serde_json::Value> {
    let img = super::read_image(image_path)?;
    let (ww, wh) = img.dimensions();
    anyhow::ensure!(
        ww >= 1920 && wh >= 1080,
        "动态评测需要至少 1920×1080 参考图"
    );
    let world = img.as_raw();
    let badge = if let Some(gt) = gt_path {
        #[derive(serde::Deserialize)]
        struct Gt {
            enemy_units: Vec<Unit>,
        }
        #[derive(serde::Deserialize)]
        struct Unit {
            #[serde(default)]
            overlay_buried: bool,
            bbox: [f32; 4],
        }
        let labels: Gt = serde_json::from_str(&std::fs::read_to_string(gt)?)?;
        // 按标注可见性和与其他标牌的间距选择未裁边样本。标注仅用于搭建场景。
        let b = labels
            .enemy_units
            .iter()
            .filter(|u| {
                let [l, t, r, b] = u.bbox;
                !u.overlay_buried
                    && l > 0.
                    && t > 0.
                    && r < ww as f32
                    && b < wh as f32
                    && r - l >= 2.
                    && b - t >= 2.
            })
            .max_by_key(|u| {
                let [l, t, r, b] = u.bbox;
                labels
                    .enemy_units
                    .iter()
                    .filter(|v| v.bbox != u.bbox)
                    .map(|v| {
                        let [vl, vt, vr, vb] = v.bbox;
                        ((l - vr)
                            .max(vl - r)
                            .max(0.)
                            .hypot((t - vb).max(vt - b).max(0.))) as u32
                    })
                    .min()
                    .unwrap_or(u32::MAX)
            })
            .context("缺少完整的敌军标注框")?
            .bbox;
        crop_rgba(
            world,
            ww,
            b[0].round() as u32,
            b[1].round() as u32,
            b[2].round() as u32,
            b[3].round() as u32,
        )
    } else {
        let cfg = AppConfig::default();
        let (dets, _) = EnemyBadgeDetector::new().detect_from_rgba_cpu(world, ww, wh, &cfg, None);
        let b = dets.into_iter().next().context("未从图中找到标注候选")?;
        crop_rgba(
            world,
            ww,
            b.x as u32,
            b.y as u32,
            (b.x + b.w) as u32,
            (b.y + b.h) as u32,
        )
    };
    let raw = image::RgbaImage::from_raw(badge.0, badge.1, badge.2).context("无效标牌图块")?;
    let scale = 720.0 / wh as f32;
    let scaled = image::imageops::resize(
        &raw,
        (badge.0 as f32 * scale).round().max(1.) as u32,
        (badge.1 as f32 * scale).round().max(1.) as u32,
        image::imageops::FilterType::Triangle,
    );
    let badge = (scaled.width(), scaled.height(), scaled.into_raw());
    let mut cfg = AppConfig::default();
    cfg.detector.onnx_classifier_path = Some(model_path.to_string_lossy().into_owned());
    cfg.detector.inference_backend = inference_backend.to_owned();

    let lifecycle = run_lifecycle_test(&cfg);
    let anti_ghost = run_anti_ghost_test(&cfg);
    let reassoc = run_reassoc_test(&cfg);

    // Target anchored in textured clean terrain region of shot1.png (center-right snowy forest/roads)
    let target_w = (1280.0f32, 820.0f32);

    // 1. Pan with explosion clutter (21 frames)
    let mut s_pan = Vec::new();
    for i in 0..21 {
        let vis = i < 2;
        let dx = if i <= 4 { 0.0 } else { (i - 4) as f32 * 20.0 };
        let dy = if i <= 4 { 0.0 } else { (i - 4) as f32 * 6.0 };
        let expl = if i >= 6 && i % 2 == 0 {
            Some((640.0 + ((i as f32 * 37.0) % 180.0), 360.0, 75.0))
        } else {
            None
        };
        s_pan.push((1280.0 + dx, 820.0 + dy, 1.0, 0.0, vis, false, expl));
    }

    // 2. Fast camera whip pan (11 frames, up to 120 px/frame!)
    let mut s_fast = Vec::new();
    for i in 0..11 {
        let vis = i < 2;
        let dx = if i <= 4 { 0.0 } else { (i - 4) as f32 * 85.0 };
        s_fast.push((1100.0 + dx, 820.0, 1.0, 0.0, vis, false, None));
    }

    // 3. Camera zoom (19 frames)
    let mut s_zoom = Vec::new();
    for i in 0..19 {
        let vis = i < 2;
        let zoom = if i <= 4 {
            1.0
        } else {
            1.0 + (i - 4) as f32 * 0.015
        };
        s_zoom.push((1200.0, 760.0, zoom, 0.0, vis, false, None));
    }

    // 4. Camera rotation (19 frames)
    let mut s_rot = Vec::new();
    for i in 0..19 {
        let vis = i < 2;
        let rot = if i <= 4 { 0.0 } else { (i - 4) as f32 * 0.014 };
        s_rot.push((1200.0, 760.0, 1.0, rot, vis, false, None));
    }

    // 5. Offscreen away (lost/hidden) & return -> Keyframe relocalization recovery! (15 frames)
    let mut s_off = Vec::new();
    for i in 0..15 {
        if i < 2 {
            s_off.push((1280.0, 820.0, 1.0, 0.0, true, false, None));
        } else if i < 6 {
            // Disappear & confirm LastSeen at origin KF
            s_off.push((1280.0, 820.0, 1.0, 0.0, false, false, None));
        } else if i < 10 {
            // Whip completely offscreen / lost -> marker MUST hide!
            s_off.push((1280.0, 820.0, 1.0, 0.0, false, true, None));
        } else {
            // Return near original area with camera offset -> Keyframe reloc restores accurately!
            let k = (i - 10) as f32;
            s_off.push((
                1280.0 + 40.0 + k * 15.0,
                820.0 - 25.0 + k * 8.0,
                1.0,
                0.0,
                false,
                false,
                None,
            ));
        }
    }

    let scenarios = vec![
        run_camera_scenario(
            "pan_with_explosion_clutter",
            world,
            ww,
            wh,
            &badge,
            target_w,
            &s_pan,
            &cfg,
            false,
        ),
        run_camera_scenario(
            "fast_pan_phase_reloc",
            world,
            ww,
            wh,
            &badge,
            target_w,
            &s_fast,
            &cfg,
            false,
        ),
        run_camera_scenario(
            "camera_zoom",
            world,
            ww,
            wh,
            &badge,
            target_w,
            &s_zoom,
            &cfg,
            false,
        ),
        run_camera_scenario(
            "camera_rotation",
            world,
            ww,
            wh,
            &badge,
            target_w,
            &s_rot,
            &cfg,
            false,
        ),
        run_camera_scenario(
            "offscreen_away_lost_and_return_reloc",
            world,
            ww,
            wh,
            &badge,
            target_w,
            &s_off,
            &cfg,
            true,
        ),
    ];

    let all_passed = lifecycle.passed
        && anti_ghost.passed
        && reassoc.passed
        && scenarios.iter().all(|s| s.passed);

    let report = DynamicEvalReport {
        lifecycle_and_clear: lifecycle,
        moving_unit_anti_ghosting: anti_ghost,
        reassoc_unique_and_ambiguous_twin: reassoc,
        camera_scenarios: scenarios,
        all_passed,
    };

    Ok(serde_json::to_value(report)?)
}
#[test]
fn long_occlusion_then_reappearance_clears_marker() {
    let r = run_anti_ghost_test(&AppConfig::default());
    assert_eq!(r.ghost_markers_spawned, 0);
    assert!(r.long_occlusion_sec > 1.0);
    assert_eq!(r.markers_before_return, 1);
    assert!(r.ghost_suppressions >= 1);
    assert_eq!(r.markers_after_return, 0);
    assert!(r.passed);
}
