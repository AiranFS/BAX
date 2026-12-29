// 移植自 lastseen-rs/crates/app/src/bench_live.rs，来源与改动见扩展 NOTICE.md。
use crate::capture::{SharedD3DDevice, UnifiedCapturer, find_game_window};
use crate::common::{AppConfig, RenderMarker, RenderScene};
use anyhow::{Context, Result};
use serde::Serialize;

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};
use windows::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};

#[derive(Debug, Serialize)]
struct SelfCaptureAndBorderCheck {
    wgc_backend_used: bool,
    wgc_is_border_required_false: bool,
    desktop_edge_yellow_pixels: usize,
    desktop_edge_samples: usize,
    border_visibly_absent: bool,
    overlay_rendered_frames_during_probe: u64,
    wgc_marker_probe_diff_max: u8,
    wgc_zero_self_capture_verified: bool,
    note: String,
}

#[derive(Debug, Serialize)]
struct LivePerfBenchmark {
    duration_secs: u64,
    window_title: String,
    window_class: String,
    resolution: [u32; 2],
    backend: String,
    samples_collected: usize,
    detection_samples: usize,
    direct_surface_ratio: f32,
    capture_ms_median: f32,
    gpu_cs_ms_median: f32,
    gpu_cs_ms_p95: f32,
    gpu_wall_ms_median: f32,
    motion_ms_median: f32,
    detect_ms_median: f32,
    minimap_ms_median: f32,
    track_ms_median: f32,
    total_vision_ms_median: f32,
    total_vision_ms_p95: f32,
    render_ms_median: f32,
    capture_fps_median: f32,
    detect_fps_median: f32,
    overlay_fps_median: f32,
    overlay_presents_total: u64,
    readback_kb_median: usize,
    self_capture_and_border: SelfCaptureAndBorderCheck,
}

fn pct(vals: &mut [f32], p: f32) -> f32 {
    if vals.is_empty() {
        return 0.0;
    }
    vals.sort_by(f32::total_cmp);
    let idx = ((vals.len() - 1) as f32 * p).round() as usize;
    vals[idx.min(vals.len() - 1)]
}

fn is_wgc_yellow_border_rgb(r: u8, g: u8, b: u8) -> bool {
    // Windows WGC capture border is bright yellow (~RGB 255, 210..255, 0..45)
    r >= 220 && g >= 185 && b <= 60
}

pub fn run_live_benchmark(
    duration_secs: u64,
    mut cfg: AppConfig,
    capture_only: bool,
) -> Result<serde_json::Value> {
    // Ensure overlay renders visibly during benchmark regardless of console focus
    cfg.window.require_foreground = false;
    cfg.window.hide_when_unfocused = false;
    cfg.capture.target_fps = 90;
    cfg.overlay.target_fps = 120;
    cfg.overlay.enabled = !capture_only;

    let geom = find_game_window(&cfg.window)
        .context("未检测到正在运行的 BrokenArrow 游戏窗口，无法执行实机基准")?;

    let pipeline = crate::tracker::start_vision_pipeline(cfg.clone());
    let overlay =
        (!capture_only).then(|| crate::overlay::start_overlay_thread(pipeline.handles.clone()));

    // Let pipeline warm up and attach WGC + DComp
    thread::sleep(Duration::from_millis(1200));

    let bench_start = Instant::now();
    let mut collected = Vec::new();
    let mut last_ts = -1.0f64;

    while bench_start.elapsed() < Duration::from_secs(duration_secs) {
        let snap = pipeline.handles.telemetry.snapshot();
        for item in snap {
            if item.window_found && item.timestamp_sec > last_ts {
                last_ts = item.timestamp_sec;
                collected.push(item);
            }
        }
        thread::sleep(Duration::from_millis(50));
    }

    let (last_render_ms, last_overlay_fps, total_presents) = **pipeline.handles.render.load();

    // Live WGC zero self-capture & Build 26100 yellow-border verification:
    // Temporarily render a bright cyan synthetic marker at (1280, 720) on our DirectComposition overlay
    // while capturing two frames directly via WGC on the game HWND; verify WGC never sees our overlay!
    let probe_scene = RenderScene {
        frame_seq: 999_999,
        timestamp_sec: pipeline.handles.epoch.elapsed().as_secs_f64(),
        width: geom.width,
        height: geom.height,
        overlay_enabled: true,
        theme: cfg.overlay.theme,
        marker_scale: 1.5,
        marker_opacity: 1.0,
        show_hud_pill: true,
        show_active_debug: false,
        show_minimap_markers: false,
        markers: vec![RenderMarker {
            id: 424242,
            x: (geom.width as f32) * 0.5,
            y: (geom.height as f32) * 0.5,
            vx: 0.0,
            vy: 0.0,
            color_band: "probe".into(),
            display_rgb: [0, 255, 255],
            remaining_sec: 8.8,
            ttl_sec: 10.0,
            alpha: 1.0,
            age_sec: 1.2,
            relocalized: false,
            is_active_debug: false,
        }],
        minimap: None,
        status_text: "WGC 零自捕获实测探针".into(),
        dirty_rects: Vec::new(),
    };

    // 已由采集线程持有桌面复制对象。仅在 WGC 模式使用独立的窗口探针。
    let wgc_used = cfg.capture.backend == "wgc";
    let wgc_borderless = collected.last().is_some_and(|s| s.wgc_borderless);

    // Sample outer border pixels on desktop while WGC capture is active
    let mut yellow_px = 0usize;
    let mut edge_samples = 0usize;
    unsafe {
        let hdc = GetDC(None);
        if !hdc.is_invalid() {
            let width = (geom.width as i32).max(4);
            let height = (geom.height as i32).max(4);
            for i in 0..40 {
                let x = (2 * i + 1) * width / 80;
                let y = (2 * i + 1) * height / 80;
                for (dx, dy) in [(x, 1), (x, height - 2), (1, y), (width - 2, y)] {
                    let pixel = GetPixel(hdc, geom.client_x + dx, geom.client_y + dy).0;
                    if pixel == u32::MAX {
                        continue;
                    }
                    edge_samples += 1;
                    if is_wgc_yellow_border_rgb(
                        pixel as u8,
                        (pixel >> 8) as u8,
                        (pixel >> 16) as u8,
                    ) {
                        yellow_px += 1;
                    }
                }
            }
            let _ = ReleaseDC(None, hdc);
        }
    }

    // Grab WGC frame BEFORE vs WITH bright cyan overlay marker at center (1280, 720)
    let capture_result = (|| -> Result<_> {
        if !wgc_used {
            return Ok((None, None, 0u64));
        }
        let d3d = SharedD3DDevice::new()?;
        let mut wgc_probe = UnifiedCapturer::open(d3d.clone(), &geom, &cfg.capture)?;
        let grab_patch = |cap: &mut UnifiedCapturer| -> Option<Vec<u8>> {
            for _ in 0..10 {
                if let Ok(Some(f)) = cap.acquire_gpu_frame(&geom, Duration::from_millis(80))
                    && let Ok((w, h, rgba)) = d3d.readback_texture_rgba(&f.texture)
                {
                    let cx = w / 2;
                    let cy = h / 2;
                    let mut patch = Vec::with_capacity(41 * 41 * 3);
                    for dy in -20i32..=20 {
                        for dx in -20i32..=20 {
                            let px = (cx as i32 + dx).clamp(0, w as i32 - 1) as u32;
                            let py = (cy as i32 + dy).clamp(0, h as i32 - 1) as u32;
                            let idx = ((py * w + px) * 4) as usize;
                            patch.push(rgba[idx]);
                            patch.push(rgba[idx + 1]);
                            patch.push(rgba[idx + 2]);
                        }
                    }
                    return Some(patch);
                }
            }
            None
        };

        let before_patch = grab_patch(&mut wgc_probe);
        let presents_before = pipeline.handles.render.load().2;
        pipeline.handles.scene.store(Arc::new(probe_scene));
        thread::sleep(Duration::from_millis(220));
        let presents_after = pipeline.handles.render.load().2;
        let after_patch = grab_patch(&mut wgc_probe);
        Ok((
            before_patch,
            after_patch,
            presents_after.saturating_sub(presents_before),
        ))
    })();
    let runtime_error = pipeline.handles.error.load_full();
    let model_status = pipeline.handles.model.load_full();
    pipeline.handles.shutdown.store(true, Ordering::Release);
    if let Some(overlay) = overlay {
        overlay.stop();
    }
    pipeline.stop();
    let (before_patch, after_patch, probe_presents) = capture_result?;

    // Check whether bright cyan [0,255,255] ever leaked into WGC capture
    let mut cyan_leaked_px = 0usize;
    let mut max_diff = 0u8;
    if let (Some(a), Some(b)) = (&before_patch, &after_patch) {
        for (pa, pb) in a.as_chunks::<3>().0.iter().zip(b.as_chunks::<3>().0.iter()) {
            let d = pa[0]
                .abs_diff(pb[0])
                .max(pa[1].abs_diff(pb[1]))
                .max(pa[2].abs_diff(pb[2]));
            max_diff = max_diff.max(d);
            // Our injected probe color is pure cyan (R<25, G>210, B>210)
            if pb[0] < 25
                && pb[1] > 210
                && pb[2] > 210
                && !(pa[0] < 25 && pa[1] > 210 && pa[2] > 210)
            {
                cyan_leaked_px += 1;
            }
        }
    }

    let mut cap_ms: Vec<f32> = collected.iter().map(|s| s.capture_ms).collect();
    let mut cs_ms: Vec<f32> = collected
        .iter()
        .filter(|s| s.gpu_cs_ms > 0.0)
        .map(|s| s.gpu_cs_ms)
        .collect();
    let mut wall_ms: Vec<f32> = collected.iter().map(|s| s.gpu_wall_ms).collect();
    let mut mot_ms: Vec<f32> = collected.iter().map(|s| s.motion_ms).collect();
    let mut det_ms: Vec<f32> = collected
        .iter()
        .filter(|s| s.detection_frame)
        .map(|s| s.detect_ms)
        .collect();
    let mut mm_ms: Vec<f32> = collected
        .iter()
        .filter(|s| s.detection_frame)
        .map(|s| s.minimap_ms)
        .collect();
    let mut trk_ms: Vec<f32> = collected.iter().map(|s| s.track_ms).collect();
    let mut tot_ms: Vec<f32> = collected.iter().map(|s| s.total_vision_ms).collect();
    let mut ren_ms: Vec<f32> = collected
        .iter()
        .filter(|s| s.render_ms > 0.0)
        .map(|s| s.render_ms)
        .collect();
    if ren_ms.is_empty() && last_render_ms > 0.0 {
        ren_ms.push(last_render_ms);
    }
    let mut cap_fps: Vec<f32> = collected
        .iter()
        .filter(|s| s.capture_fps > 0.0)
        .map(|s| s.capture_fps)
        .collect();
    let mut det_fps: Vec<f32> = collected
        .iter()
        .filter(|s| s.detect_fps > 0.0)
        .map(|s| s.detect_fps)
        .collect();
    let mut ov_fps: Vec<f32> = collected
        .iter()
        .filter(|s| s.overlay_fps > 0.0)
        .map(|s| s.overlay_fps)
        .collect();
    if ov_fps.is_empty() && last_overlay_fps > 0.0 {
        ov_fps.push(last_overlay_fps);
    }
    let mut rb_kb: Vec<f32> = collected
        .iter()
        .filter(|s| s.detection_frame)
        .map(|s| (s.readback_bytes / 1024) as f32)
        .collect();

    let direct_cnt = collected.iter().filter(|s| s.direct_surface).count();
    let direct_ratio = direct_cnt as f32 / collected.len().max(1) as f32;
    let backend_name = collected
        .last()
        .map(|s| s.backend_name.to_ascii_lowercase())
        .unwrap_or_else(|| "no frames".into());

    let zero_self_cap = wgc_used
        && before_patch.is_some()
        && after_patch.is_some()
        && probe_presents > 0
        && cyan_leaked_px == 0
        && max_diff <= 6;

    let report = LivePerfBenchmark {
        duration_secs,
        window_title: geom.title,
        window_class: geom.class_name,
        resolution: [geom.width, geom.height],
        backend: backend_name,
        samples_collected: collected.len(),
        detection_samples: det_ms.len(),
        direct_surface_ratio: direct_ratio,
        capture_ms_median: pct(&mut cap_ms, 0.5),
        gpu_cs_ms_median: pct(&mut cs_ms, 0.5),
        gpu_cs_ms_p95: pct(&mut cs_ms, 0.95),
        gpu_wall_ms_median: pct(&mut wall_ms, 0.5),
        motion_ms_median: pct(&mut mot_ms, 0.5),
        detect_ms_median: pct(&mut det_ms, 0.5),
        minimap_ms_median: pct(&mut mm_ms, 0.5),
        track_ms_median: pct(&mut trk_ms, 0.5),
        total_vision_ms_median: pct(&mut tot_ms, 0.5),
        total_vision_ms_p95: pct(&mut tot_ms, 0.95),
        render_ms_median: pct(&mut ren_ms, 0.5),
        capture_fps_median: pct(&mut cap_fps, 0.5),
        detect_fps_median: pct(&mut det_fps, 0.5),
        overlay_fps_median: pct(&mut ov_fps, 0.5),
        overlay_presents_total: total_presents,
        readback_kb_median: pct(&mut rb_kb, 0.5) as usize,
        self_capture_and_border: SelfCaptureAndBorderCheck {
            wgc_backend_used: wgc_used,
            wgc_is_border_required_false: wgc_borderless,
            desktop_edge_yellow_pixels: yellow_px,
            desktop_edge_samples: edge_samples,
            border_visibly_absent: edge_samples > 0 && yellow_px == 0,
            overlay_rendered_frames_during_probe: probe_presents,
            wgc_marker_probe_diff_max: max_diff,
            wgc_zero_self_capture_verified: zero_self_cap,
            note: format!(
                "max_diff={max_diff}, cyan_leaked_px={cyan_leaked_px}, edge_yellow={yellow_px}/{edge_samples}, is_border_required_false={wgc_borderless}"
            ),
        },
    };

    anyhow::ensure!(!collected.is_empty(), "采集器未返回样本 {runtime_error}");
    let mut result = serde_json::to_value(report)?;
    result["model"] = serde_json::json!(*model_status);
    result["capture_only"] = serde_json::json!(capture_only);
    if capture_only {
        anyhow::ensure!(
            total_presents == 0 && !wgc_used,
            "采集模式未隔离渲染或意外启用了 WGC"
        );
        result["render_ms_median"] = serde_json::Value::Null;
        result["overlay_fps_median"] = serde_json::Value::Null;
    }
    Ok(result)
}
