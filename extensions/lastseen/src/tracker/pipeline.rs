// 移植自 lastseen-rs/crates/tracker/src/pipeline.rs，来源与改动见扩展 NOTICE.md。
#![forbid(unsafe_code)]
use crate::capture::{
    CaptureBackendKind, SharedD3DDevice, UnifiedCapturer, ensure_per_monitor_dpi_aware,
    find_game_window, query_window_geometry,
};
use crate::common::{
    AppConfig, ControlCommand, FrameTimings, MotionEstimate, PreviewRaw, RenderScene,
    TelemetryHistory, WindowGeometry,
};
use crate::tracker::MultiTargetTracker;
use crate::vision::{
    CameraMotionEstimator, EnemyBadgeDetector, GpuVisionFrame, GpuVisionPipeline, MinimapAuxTracker,
};
use arc_swap::ArcSwap;
use crossbeam_channel::{Receiver, Sender, bounded};
use parking_lot::Mutex;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use tracing::{info, warn};

pub type PreviewWaiter = Sender<Result<PreviewRaw, String>>;
pub(crate) struct PreviewRequest {
    pub id: Arc<()>,
    pub requested: Instant,
    pub deadline: Instant,
    pub reply: PreviewWaiter,
}
pub(crate) type PreviewSlot = Arc<Mutex<Option<PreviewRequest>>>;
type PreviewRgba = Result<(u32, u32, Vec<u8>), String>;
type PreviewPayload = (PreviewRgba, PreviewWaiter);

struct VisionPacket {
    cfg: Arc<AppConfig>,
    generation: u64,
    frame_seq: u64,
    timestamp_sec: f64,
    capture_ms: f32,
    gpu_frame: GpuVisionFrame,
    motion: MotionEstimate,
    motion_ms: f32,
    backend_name: String,
    wgc_borderless: bool,
    window_res: [u32; 2],
    capture_fps: f32,
    is_detection_frame: bool,
    direct_surface: bool,
    preview: Option<PreviewPayload>,
}

#[derive(Clone)]
pub struct PipelineHandles {
    pub model: Arc<ArcSwap<String>>,
    pub error: Arc<ArcSwap<String>>,
    pub config: Arc<ArcSwap<AppConfig>>,
    pub scene: Arc<ArcSwap<RenderScene>>,
    pub geometry: Arc<ArcSwap<Option<WindowGeometry>>>,
    pub telemetry: Arc<TelemetryHistory>,
    pub epoch: Instant,
    pub dirty: Arc<ArcSwap<Vec<[f32; 4]>>>,
    pub render: Arc<ArcSwap<(f32, f32, u64)>>,
    pub cmd_tx: Sender<ControlCommand>,
    pub shutdown: Arc<AtomicBool>,
    pub(crate) preview_slot: PreviewSlot,
}

pub struct PipelineHandle {
    pub handles: PipelineHandles,
    cap_thread: Option<JoinHandle<()>>,
    track_thread: Option<JoinHandle<()>>,
}

impl PipelineHandle {
    pub fn stop(mut self) {
        self.handles.shutdown.store(true, Ordering::Release);
        let _ = self.handles.cmd_tx.try_send(ControlCommand::Shutdown);
        if let Some(h) = self.cap_thread.take() {
            let _ = h.join();
        }
        if let Some(h) = self.track_thread.take() {
            let _ = h.join();
        }
    }
}

/// Launches the lock-free 2-stage vision/tracking backend threads.
pub fn start_vision_pipeline(initial_cfg: AppConfig) -> PipelineHandle {
    let config = Arc::new(ArcSwap::from_pointee(initial_cfg));
    let scene = Arc::new(ArcSwap::from_pointee(RenderScene::default()));
    let geometry = Arc::new(ArcSwap::from_pointee(None));
    let telemetry = Arc::new(TelemetryHistory::new(240));
    let shutdown = Arc::new(AtomicBool::new(false));
    let (cmd_tx, cmd_rx) = bounded::<ControlCommand>(32);

    let handles = PipelineHandles {
        model: Arc::new(ArcSwap::from_pointee("pending".into())),
        error: Arc::new(ArcSwap::from_pointee(String::new())),
        epoch: Instant::now(),
        dirty: Arc::new(ArcSwap::from_pointee(Vec::new())),
        render: Arc::new(ArcSwap::from_pointee((0., 0., 0))),
        config: Arc::clone(&config),
        scene: Arc::clone(&scene),
        geometry: Arc::clone(&geometry),
        telemetry: Arc::clone(&telemetry),
        cmd_tx: cmd_tx.clone(),
        shutdown: Arc::clone(&shutdown),
        preview_slot: Default::default(),
    };

    let (pkt_tx, pkt_rx) = bounded::<VisionPacket>(1);

    let h_cap = handles.clone();
    let cap_thread = thread::Builder::new()
        .name("lastseen-capture-motion".into())
        .spawn(move || {
            capture_motion_loop(h_cap, pkt_tx);
        })
        .expect("spawn capture-motion thread");

    let h_trk = handles.clone();
    let track_thread = thread::Builder::new()
        .name("lastseen-detect-track".into())
        .spawn(move || {
            detect_track_loop(h_trk, pkt_rx, cmd_rx);
        })
        .expect("spawn detect-track thread");

    PipelineHandle {
        handles,
        cap_thread: Some(cap_thread),
        track_thread: Some(track_thread),
    }
}

fn preview_target_valid(geom: &WindowGeometry) -> bool {
    query_window_geometry(geom.hwnd_raw).is_some_and(|now| {
        now.foreground
            && now.visible
            && !now.minimized
            && now.width == geom.width
            && now.height == geom.height
            && now.client_x == geom.client_x
            && now.client_y == geom.client_y
    })
}

fn capture_motion_loop(h: PipelineHandles, pkt_tx: Sender<VisionPacket>) {
    ensure_per_monitor_dpi_aware();
    let start_epoch = h.epoch;
    let d3d = match SharedD3DDevice::new() {
        Ok(d) => d,
        Err(e) => {
            h.shutdown.store(true, Ordering::Release);
            h.error.store(Arc::new(format!("D3D11: {e:#}")));
            warn!("D3D11 设备初始化失败，捕获线程退出: {e}");
            return;
        }
    };
    let mut gpu_cs = match GpuVisionPipeline::new(d3d.clone()) {
        Ok(g) => g,
        Err(e) => {
            h.shutdown.store(true, Ordering::Release);
            h.error.store(Arc::new(e.to_string()));
            warn!("D3D11 Compute Shader 初始化失败: {e}");
            return;
        }
    };

    let mut motion_est = CameraMotionEstimator::new();
    let mut capturer: Option<UnifiedCapturer> = None;
    let mut current_geom: Option<WindowGeometry> = None;
    let mut last_window_poll = Instant::now() - Duration::from_secs(5);
    let mut generation = 0u64;
    let mut frame_seq = 0u64;
    let mut fps_window_start = Instant::now();
    let mut fps_frames = 0u32;
    let mut smooth_cap_fps = 0.0f32;
    let mut previous = h.config.load_full();

    while !h.shutdown.load(Ordering::Acquire) {
        let cfg = h.config.load_full();
        if previous.capture.backend != cfg.capture.backend
            || previous.slots != cfg.slots
            || previous.detector.preset_name != cfg.detector.preset_name
        {
            capturer = None;
            motion_est.reset();
            generation += 1;
            fps_frames = 0;
            smooth_cap_fps = 0.;
            fps_window_start = Instant::now();
            h.scene.store(Arc::new(RenderScene::default()));
        }
        previous = cfg.clone();
        let target_fps = cfg.capture.target_fps.clamp(15, 240);
        let frame_budget = Duration::from_secs_f64(1.0 / target_fps as f64);
        let loop_t0 = Instant::now();

        if current_geom.is_none()
            || last_window_poll.elapsed()
                >= Duration::from_millis(cfg.window.poll_interval_ms.max(150))
        {
            last_window_poll = Instant::now();
            let refreshed = current_geom
                .as_ref()
                .and_then(|g| query_window_geometry(g.hwnd_raw))
                .filter(|g| g.width >= 320 && g.height >= 240)
                .or_else(|| find_game_window(&cfg.window));

            match refreshed {
                Some(g) => {
                    let hwnd_changed = current_geom.as_ref().is_none_or(|old| {
                        old.hwnd_raw != g.hwnd_raw || old.width != g.width || old.height != g.height
                    });
                    if hwnd_changed {
                        capturer = None;
                        motion_est.reset();
                        generation += 1;
                    }
                    current_geom = Some(g.clone());
                    h.geometry.store(Arc::new(Some(g)));
                }
                None => {
                    current_geom = None;
                    capturer = None;
                    h.geometry.store(Arc::new(None));
                    let mut sc = (*h.scene.load_full()).clone();
                    sc.markers.clear();
                    sc.status_text = "等待 BrokenArrow 窗口...".into();
                    h.scene.store(Arc::new(sc));
                    h.telemetry.push(FrameTimings {
                        timestamp_sec: start_epoch.elapsed().as_secs_f64(),
                        window_found: false,
                        backend_name: "等待窗口".into(),
                        ..Default::default()
                    });
                    thread::sleep(Duration::from_millis(250));
                    continue;
                }
            }
        }

        let Some(geom) = current_geom.clone() else {
            continue;
        };

        if geom.minimized || !geom.visible || (cfg.window.require_foreground && !geom.foreground) {
            thread::sleep(Duration::from_millis(120));
            continue;
        }

        let cfg = if let Some([l, t, r, b]) = cfg.exclude_screen {
            let mut local = (*cfg).clone();
            local.exclude_screen = Some([
                l.saturating_sub(geom.client_x),
                t.saturating_sub(geom.client_y),
                r.saturating_sub(geom.client_x),
                b.saturating_sub(geom.client_y),
            ]);
            Arc::new(local)
        } else {
            cfg
        };
        if capturer.is_none() {
            match UnifiedCapturer::open(d3d.clone(), &geom, &cfg.capture) {
                Ok(c) => capturer = Some(c),
                Err(e) => {
                    h.error.store(Arc::new(format!("capture: {e:#}")));
                    warn!("打开捕获会话失败，稍后重试: {e}");
                    thread::sleep(Duration::from_millis(500));
                    continue;
                }
            }
        }

        let cap = capturer.as_mut().unwrap();
        // 只在请求之后取得的新帧上读回。采集前后都复核前台窗口，避开切换中的桌面。
        let preview_ready = h
            .preview_slot
            .lock()
            .as_ref()
            .is_some_and(|req| req.requested <= loop_t0 && req.deadline > Instant::now())
            && preview_target_valid(&geom);
        let frame_res = cap.acquire_gpu_frame(&geom, Duration::from_millis(24));
        let gpu_cap = match frame_res {
            Ok(Some(f)) => f,
            Ok(None) => {
                thread::sleep(Duration::from_millis(4));
                continue;
            }
            Err(e) => {
                h.error.store(Arc::new(format!("capture frame: {e:#}")));
                warn!("捕获帧异常，重置捕获器: {e}");
                capturer = None;
                current_geom = None;
                motion_est.reset();
                generation += 1;
                thread::sleep(Duration::from_millis(200));
                continue;
            }
        };

        // Backpressure is applied BEFORE updating temporal state. Every computed delta is delivered.
        if !gpu_cap.is_new || pkt_tx.is_full() {
            continue;
        }
        frame_seq += 1;
        let ts = start_epoch.elapsed().as_secs_f64();

        let mut dirty_rects: Vec<[f32; 4]> = if gpu_cap.backend == CaptureBackendKind::DxgiFallback
        {
            (**h.dirty.load()).clone()
        } else {
            Vec::new()
        };

        let preview = if preview_ready && preview_target_valid(&geom) {
            let pending = h
                .preview_slot
                .lock()
                .take_if(|req| req.requested <= loop_t0 && req.deadline > Instant::now());
            pending.map(|req| {
                let rgba = d3d
                    .readback_texture_rgba(&gpu_cap.texture)
                    .map_err(|e| format!("预览截帧读回失败: {e:#}"));
                (rgba, req.reply)
            })
        } else {
            None
        };
        let is_detection_frame =
            preview.is_some() || smooth_cap_fps <= 65.0 || frame_seq.is_multiple_of(2);
        let gpu_frame = match gpu_cs.process_gpu_texture(
            &gpu_cap.texture,
            gpu_cap.width,
            gpu_cap.height,
            &cfg,
            &dirty_rects,
            is_detection_frame,
        ) {
            Ok(gf) => gf,
            Err(e) => {
                h.error.store(Arc::new(format!("compute shader: {e:#}")));
                warn!("GPU Compute Shader 执行失败: {e}");
                thread::sleep(Duration::from_millis(30));
                continue;
            }
        };

        let t_mot = Instant::now();
        let frustum_hint = h
            .scene
            .load()
            .minimap
            .as_ref()
            .and_then(|m| m.frustum_centroid);
        if let Some(rect) = cfg.exclude_screen {
            dirty_rects.push(rect.map(|v| v as f32));
        }
        let extra_ex_norm: Vec<[f32; 4]> = dirty_rects
            .iter()
            .map(|r| {
                [
                    r[0] / gpu_cap.width.max(1) as f32,
                    r[1] / gpu_cap.height.max(1) as f32,
                    r[2] / gpu_cap.width.max(1) as f32,
                    r[3] / gpu_cap.height.max(1) as f32,
                ]
            })
            .collect();

        let motion = motion_est.estimate(
            &gpu_frame.luma_640,
            gpu_frame.luma_w as usize,
            gpu_frame.luma_h as usize,
            gpu_cap.width,
            gpu_cap.height,
            ts,
            &cfg,
            frustum_hint,
            &extra_ex_norm,
        );
        let motion_ms = t_mot.elapsed().as_secs_f32() * 1000.0;

        fps_frames += 1;
        let fps_dt = fps_window_start.elapsed().as_secs_f32();
        if fps_dt >= 0.4 {
            smooth_cap_fps = fps_frames as f32 / fps_dt.max(0.001);
            fps_frames = 0;
            fps_window_start = Instant::now();
        }

        if !h.error.load().is_empty() {
            h.error.store(Arc::new(String::new()));
        }
        let pkt = VisionPacket {
            generation,
            cfg,
            direct_surface: gpu_cap.lease.is_some(),
            frame_seq,
            timestamp_sec: ts,
            capture_ms: gpu_cap.capture_ms,
            gpu_frame,
            motion,
            motion_ms,
            backend_name: gpu_cap.backend.as_str().to_string(),
            wgc_borderless: gpu_cap.wgc_borderless,
            window_res: [gpu_cap.width, gpu_cap.height],
            capture_fps: smooth_cap_fps,
            is_detection_frame,
            preview,
        };

        if pkt_tx.try_send(pkt).is_err() {
            break;
        }

        let elapsed = loop_t0.elapsed();
        if elapsed < frame_budget {
            let sleep_dur = frame_budget - elapsed;
            if sleep_dur > Duration::from_millis(1) {
                thread::sleep(sleep_dur - Duration::from_millis(1));
            }
        }
    }
    *h.preview_slot.lock() = None;
}

fn detect_track_loop(
    h: PipelineHandles,
    pkt_rx: Receiver<VisionPacket>,
    cmd_rx: Receiver<ControlCommand>,
) {
    let mut detector = EnemyBadgeDetector::new();
    let mut model_path = String::new();
    let mut requested_backend = String::new();
    let mut classifier = crate::vision::CandidateClassifier::new(std::path::Path::new(""));
    let mut minimap_trk = MinimapAuxTracker::new();
    let mut tracker = MultiTargetTracker::new();
    let mut det_fps_win = Instant::now();
    let mut det_frames = 0u32;
    let mut smooth_det_fps = 0.0f32;
    let mut generation = 0;
    let mut detections = 0;
    let mut last_minimap: Option<crate::common::MinimapState> = None;

    while !h.shutdown.load(Ordering::Acquire) {
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                ControlCommand::ClearLastSeen => {
                    let cleared = tracker.clear_last_seen();
                    minimap_trk.clear_last_seen();
                    if let Some(mm) = &mut last_minimap {
                        mm.last_seen_markers.clear();
                    }
                    let mut sc = (*h.scene.load_full()).clone();
                    sc.markers.retain(|m| m.is_active_debug);
                    sc.minimap = last_minimap.clone();
                    h.scene.store(Arc::new(sc));
                    info!("已清空历史最后目击标记: {cleared} 条");
                }
                ControlCommand::Shutdown => {
                    h.shutdown.store(true, Ordering::Release);
                    return;
                }
            }
        }

        let pkt = match pkt_rx.recv_timeout(Duration::from_millis(40)) {
            Ok(p) => p,
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => return,
            Err(_) => continue,
        };
        if generation != pkt.generation {
            generation = pkt.generation;
            tracker.reset();
            minimap_trk.reset();
            last_minimap = None;
        }
        let cfg = pkt.cfg;
        if let Some(path) = &cfg.detector.onnx_classifier_path
            && (path != &model_path || requested_backend != cfg.detector.inference_backend)
        {
            model_path = path.clone();
            requested_backend.clone_from(&cfg.detector.inference_backend);
            classifier = crate::vision::CandidateClassifier::with_backend(
                std::path::Path::new(path),
                &requested_backend,
            );
            h.model.store(Arc::new(classifier.status.clone()));
        }
        let mut detect_ms = 0.0f32;
        let mut minimap_ms = 0.0f32;
        let t_trk = Instant::now();

        let markers = if pkt.is_detection_frame {
            let t_det = Instant::now();
            let dets = detector.detect_from_gpu(&pkt.gpu_frame, &cfg, Some(&mut classifier));
            detections = dets.len();
            if let Some((rgba_res, reply)) = pkt.preview {
                let wf = pkt.gpu_frame.width.max(1) as f32;
                let hf = pkt.gpu_frame.height.max(1) as f32;
                let det_rects: Vec<[f32; 4]> = dets
                    .iter()
                    .filter_map(|d| {
                        let rect = [
                            (d.x / wf).clamp(0.0, 1.0),
                            (d.y / hf).clamp(0.0, 1.0),
                            ((d.x + d.w) / wf).clamp(0.0, 1.0),
                            ((d.y + d.h) / hf).clamp(0.0, 1.0),
                        ];
                        (rect[0] < rect[2] && rect[1] < rect[3]).then_some(rect)
                    })
                    .collect();
                let minimap = cfg.minimap.enabled.then_some(cfg.minimap.roi_norm);
                let bax = cfg.exclude_screen.and_then(|[l, t, r, b]| {
                    let rect = [
                        (l as f32 / wf).clamp(0.0, 1.0),
                        (t as f32 / hf).clamp(0.0, 1.0),
                        (r as f32 / wf).clamp(0.0, 1.0),
                        (b as f32 / hf).clamp(0.0, 1.0),
                    ];
                    (rect[0] < rect[2] && rect[1] < rect[3]).then_some(rect)
                });
                let exclusions: Vec<[f32; 4]> = cfg
                    .detector
                    .hud_exclusions_norm
                    .iter()
                    .filter(|e| e.enabled && e.name.starts_with("custom_"))
                    .map(|e| e.rect)
                    .collect();
                let hud: Vec<[f32; 4]> = cfg
                    .detector
                    .hud_exclusions_norm
                    .iter()
                    .filter(|e| e.enabled && !e.name.starts_with("custom_"))
                    .map(|e| e.rect)
                    .collect();
                let result = rgba_res.map(|(width, height, rgba)| PreviewRaw {
                    frame_seq: pkt.frame_seq,
                    width,
                    height,
                    rgba,
                    detections: det_rects,
                    minimap,
                    bax,
                    exclusions,
                    hud,
                });
                let _ = reply.try_send(result);
            }
            if **h.model.load() != classifier.status {
                h.model.store(Arc::new(classifier.status.clone()));
            }
            detect_ms = t_det.elapsed().as_secs_f32() * 1000.0;

            let t_mm = Instant::now();
            if let Some(mm_patch) = &pkt.gpu_frame.minimap_patch {
                last_minimap = minimap_trk.update_from_packed(
                    mm_patch,
                    pkt.gpu_frame.height,
                    pkt.timestamp_sec,
                    &cfg,
                );
            }
            minimap_ms = t_mm.elapsed().as_secs_f32() * 1000.0;

            det_frames += 1;
            let dt_fps = det_fps_win.elapsed().as_secs_f32();
            if dt_fps >= 0.4 {
                smooth_det_fps = det_frames as f32 / dt_fps;
                det_frames = 0;
                det_fps_win = Instant::now();
            }

            tracker.update(
                &dets,
                &pkt.motion,
                last_minimap.as_ref(),
                pkt.gpu_frame.width,
                pkt.gpu_frame.height,
                &cfg,
            )
        } else {
            tracker.apply_motion_only(&pkt.motion, pkt.gpu_frame.width, pkt.gpu_frame.height, &cfg);
            tracker.build_render_markers(
                pkt.timestamp_sec,
                pkt.gpu_frame.width,
                pkt.gpu_frame.height,
                &cfg,
            )
        };

        let track_ms = (t_trk.elapsed().as_secs_f32() * 1000.0 - detect_ms - minimap_ms).max(0.0);

        let geom_opt = h.geometry.load();
        let focused_ok = !cfg.window.hide_when_unfocused
            || geom_opt.as_ref().as_ref().is_none_or(|g| g.foreground);

        let effective_enabled = cfg.overlay.enabled && focused_ok;
        let status_text = format!(
            "lastseen-rs | {} | 活跃:{} 标记:{} 离屏:{} | {:.0}fps",
            pkt.backend_name,
            tracker.stats.active_count,
            tracker.stats.last_seen_count,
            tracker.stats.offscreen_hidden_count,
            pkt.capture_fps
        );

        let scene = RenderScene {
            frame_seq: pkt.frame_seq,
            timestamp_sec: pkt.timestamp_sec,
            width: pkt.gpu_frame.width,
            height: pkt.gpu_frame.height,
            overlay_enabled: effective_enabled,
            theme: cfg.overlay.theme,
            marker_scale: cfg.overlay.marker_scale,
            marker_opacity: cfg.overlay.marker_opacity,
            show_hud_pill: cfg.overlay.show_hud_status_pill,
            show_active_debug: cfg.overlay.show_active_debug_boxes,
            show_minimap_markers: cfg.overlay.show_minimap_markers,
            markers,
            minimap: last_minimap.clone(),
            status_text,
            dirty_rects: Vec::new(),
        };
        h.scene.store(Arc::new(scene));

        let total_vision_ms =
            pkt.gpu_frame.gpu_wall_ms + pkt.motion_ms + detect_ms + minimap_ms + track_ms;
        let (prev_render_ms, prev_overlay_fps, _) = **h.render.load();

        h.telemetry.push(FrameTimings {
            timestamp_sec: pkt.timestamp_sec,
            capture_ms: pkt.capture_ms,
            inference_backend: classifier.backend().into(),
            gpu_cs_ms: pkt.gpu_frame.gpu_cs_ms,
            gpu_wall_ms: pkt.gpu_frame.gpu_wall_ms,
            readback_bytes: pkt.gpu_frame.readback_bytes,
            detection_frame: pkt.is_detection_frame,
            direct_surface: pkt.direct_surface,
            vision_latency_ms: ((h.epoch.elapsed().as_secs_f64() - pkt.timestamp_sec) * 1000.)
                as f32,
            motion_ms: pkt.motion_ms,
            motion_frame: pkt.motion.frame_seq,
            motion_scale: pkt.motion.scale,
            inliers: pkt.motion.inliers,
            phase_psr: pkt.motion.phase_psr,
            method: format!("{:?}", pkt.motion.method),
            inference_ms: if pkt.is_detection_frame {
                classifier.last_ms
            } else {
                0.
            },
            batch_size: if pkt.is_detection_frame {
                classifier.last_batch_size
            } else {
                0
            },
            detections,
            detect_ms,
            track_ms,
            minimap_ms,
            render_ms: prev_render_ms,
            total_vision_ms,
            capture_fps: pkt.capture_fps,
            detect_fps: smooth_det_fps,
            overlay_fps: prev_overlay_fps,
            active_tracks: tracker.stats.active_count,
            last_seen_count: tracker.stats.last_seen_count,
            offscreen_hidden_count: tracker.stats.offscreen_hidden_count,
            relocalizations: tracker.stats.total_relocalizations,
            ghost_suppressions: tracker.stats.total_ghost_suppressions,
            backend_name: pkt.backend_name,
            wgc_borderless: pkt.wgc_borderless,
            window_found: true,
            window_resolution: pkt.window_res,
        });
    }
}
