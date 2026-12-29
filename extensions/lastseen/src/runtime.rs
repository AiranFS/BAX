#![forbid(unsafe_code)]
use crate::tracker::pipeline::{PreviewRequest, PreviewSlot};
use crate::{common::*, overlay, tracker};
use anyhow::{Context, Result, bail, ensure};
use crossbeam_channel::{RecvTimeoutError, bounded};
use image::{DynamicImage, ImageFormat, RgbaImage, imageops::FilterType};
use serde_json::{Value, json};
use std::{
    io::Cursor,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use std::{path::PathBuf, sync::Arc};

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub backend: String,
    pub inference_backend: String,
    pub exclusions: Vec<[f32; 4]>,
    pub colors: [[u8; 3]; 11],
    pub target_fps: u32,
    pub ttl_sec: f32,
    pub map: String,
    pub exclude_screen: Option<[i32; 4]>,
    pub model_path: PathBuf,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            backend: "dxgi".into(),
            inference_backend: "auto".into(),
            exclusions: vec![],
            colors: DEFAULT_COLORS,
            target_fps: 60,
            ttl_sec: 15.,
            map: String::new(),
            exclude_screen: None,
            model_path: PathBuf::from("models/lastseen.onnx"),
        }
    }
}
impl Settings {
    pub fn valid_vision(backend: &str, rects: &[[f32; 4]]) -> bool {
        matches!(backend, "auto" | "cpu" | "directml")
            && rects.len() <= 16
            && rects
                .iter()
                .all(|&[l, t, r, b]| 0. <= l && l < r && r <= 1. && 0. <= t && t < b && b <= 1.)
    }
    pub(crate) fn config(&self) -> Result<AppConfig> {
        ensure!(
            matches!(self.backend.as_str(), "dxgi" | "wgc"),
            "采集方式应为 dxgi 或 wgc"
        );
        ensure!((15..=240).contains(&self.target_fps), "帧率应为 15 至 240");
        ensure!(
            (1.0..=120.0).contains(&self.ttl_sec),
            "保留时长应为 1 至 120 秒"
        );
        let name = self.map.trim().to_lowercase();
        let preset = if name.contains("snow") || name.contains('雪') || name.contains("winter") {
            "snow_high_contrast"
        } else if name.contains("forest") || name.contains('林') || name.contains("river") {
            "green_forest_day"
        } else if name.contains("dusk") || name.contains("night") || name.contains('夜') {
            "dusk_low_light"
        } else {
            &name
        };
        let mut cfg = AppConfig::default();
        if let Some(p) = builtin_presets().into_iter().find(|p| p.id == preset) {
            cfg.detector = p.detector;
        }
        cfg.set_slots(self.colors);
        ensure!(
            Self::valid_vision(&self.inference_backend, &self.exclusions),
            "推理后端或排除区域无效"
        );
        cfg.detector
            .inference_backend
            .clone_from(&self.inference_backend);
        cfg.detector
            .hud_exclusions_norm
            .extend(
                self.exclusions
                    .iter()
                    .enumerate()
                    .map(|(i, &rect)| ExclusionZone {
                        name: format!("custom_{i}"),
                        enabled: true,
                        rect,
                    }),
            );
        cfg.exclude_screen = self.exclude_screen;
        cfg.detector.onnx_classifier_path = Some(self.model_path.to_string_lossy().into_owned());
        cfg.capture.backend = self.backend.clone();
        cfg.capture.target_fps = self.target_fps;
        cfg.tracker.ttl_sec = self.ttl_sec;
        cfg.minimap.ttl_sec = self.ttl_sec;
        cfg.window.require_foreground = true;
        cfg.overlay.enabled = true;
        Ok(cfg)
    }
}

fn history(source: &TelemetryHistory) -> Vec<Value> {
    let frames = source.snapshot();
    frames[frames.len().saturating_sub(120)..].iter().filter(|s|s.window_found).map(|s|json!({"capture_fps":s.capture_fps,"overlay_fps":s.overlay_fps,"total_vision_ms":s.total_vision_ms,"gpu_cs_ms":s.gpu_cs_ms,"detect_ms":s.detect_ms,"inference_ms":s.inference_ms,"inference_backend":s.inference_backend})).collect()
}
const PREVIEW_MAX_WIDTH: u32 = 960;

pub(crate) fn encode_preview_png(raw: PreviewRaw, max_width: u32) -> Result<PreviewFrame> {
    ensure!(raw.width > 0 && raw.height > 0, "预览帧尺寸无效");
    let expected = (raw.width as usize)
        .checked_mul(raw.height as usize)
        .and_then(|px| px.checked_mul(4))
        .context("预览帧像素数溢出")?;
    ensure!(raw.rgba.len() == expected, "预览帧 RGBA 字节长度不匹配");
    let img = RgbaImage::from_raw(raw.width, raw.height, raw.rgba).context("构造预览图像失败")?;
    let (out_w, out_h, scaled) = if raw.width > max_width && max_width > 0 {
        let target_h = (((raw.height as u64) * (max_width as u64) + (raw.width as u64 / 2))
            / (raw.width as u64))
            .max(1) as u32;
        (
            max_width,
            target_h,
            image::imageops::resize(&img, max_width, target_h, FilterType::Triangle),
        )
    } else {
        (raw.width, raw.height, img)
    };
    let mut png = Vec::new();
    DynamicImage::ImageRgba8(scaled)
        .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
        .context("编码预览 PNG 失败")?;
    Ok(PreviewFrame {
        frame: raw.frame_seq,
        width: out_w,
        height: out_h,
        png,
        detections: raw.detections,
        minimap: raw.minimap,
        bax: raw.bax,
        exclusions: raw.exclusions,
        hud: raw.hud,
    })
}

#[derive(Clone)]
pub struct PreviewHandle {
    slot: PreviewSlot,
    shutdown: Arc<AtomicBool>,
}

impl PreviewHandle {
    pub fn capture(&self, timeout: Duration) -> Result<PreviewFrame> {
        let requested = Instant::now();
        let deadline = requested.checked_add(timeout).context("预览等待时长无效")?;
        let id = Arc::new(());
        let (reply, rx) = bounded(1);
        {
            let mut slot = self.slot.lock();
            ensure!(!self.shutdown.load(Ordering::Acquire), "最后目击已停止");
            ensure!(slot.is_none(), "已有预览请求正在等待游戏画面");
            *slot = Some(PreviewRequest {
                id: id.clone(),
                requested,
                deadline,
                reply,
            });
        }
        match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(Ok(raw)) => encode_preview_png(raw, PREVIEW_MAX_WIDTH),
            Ok(Err(msg)) => bail!("{msg}"),
            Err(RecvTimeoutError::Timeout) => {
                self.slot.lock().take_if(|req| Arc::ptr_eq(&req.id, &id));
                bail!("等待游戏前台画面超时，请切回《断箭》窗口后重试");
            }
            Err(RecvTimeoutError::Disconnected) => bail!("最后目击已停止，预览已取消"),
        }
    }
}

pub struct Runtime {
    engine: Option<tracker::PipelineHandle>,
    overlay: Option<overlay::OverlayHandle>,
    settings: Settings,
}
impl Runtime {
    pub fn start(settings: Settings) -> Result<Self> {
        let pipeline = tracker::start_vision_pipeline(settings.config()?);
        let overlay = overlay::start_overlay_thread(pipeline.handles.clone());
        Ok(Self {
            engine: Some(pipeline),
            overlay: Some(overlay),
            settings,
        })
    }
    fn handles(&self) -> &tracker::PipelineHandles {
        &self.engine.as_ref().expect("运行期拥有采集器").handles
    }
    pub fn update(&mut self, settings: Settings) -> Result<()> {
        if settings != self.settings {
            let cfg = settings.config()?;
            self.handles().config.store(Arc::new(cfg));
            self.settings = settings;
        }
        Ok(())
    }
    pub fn clear(&mut self) {
        let h = self.handles();
        h.scene.store(Arc::new(RenderScene::default()));
        let _ = h.cmd_tx.try_send(ControlCommand::ClearLastSeen);
    }
    pub fn preview_handle(&self) -> PreviewHandle {
        let h = self.handles();
        PreviewHandle {
            slot: Arc::clone(&h.preview_slot),
            shutdown: Arc::clone(&h.shutdown),
        }
    }
    pub fn stop(self) {
        drop(self)
    }
    pub fn status(&self) -> Value {
        let h = self.handles();
        let stat = h.telemetry.latest();
        let scene = h.scene.load();
        json!({"history":history(&h.telemetry),"inference_backend":stat.inference_backend,"running":!h.shutdown.load(std::sync::atomic::Ordering::Acquire),"focused":h.geometry.load().as_ref().as_ref().is_some_and(|g|g.foreground),"backend":self.settings.backend,"actual_backend":stat.backend_name,"model":**h.model.load(),"error":**h.error.load(),"preset":h.config.load().detector.preset_name,"capture_fps":stat.capture_fps,"render_fps":stat.overlay_fps,"markers":scene.markers.len(),"detections":stat.detections,"active_tracks":stat.active_tracks,"frame":scene.frame_seq,"oldest_marker_sec":scene.markers.iter().map(|m|m.age_sec).fold(0.0_f32,f32::max),"marker_slots":scene.markers.iter().map(|m|m.color_band.as_str()).collect::<std::collections::BTreeSet<_>>(),"inference_ms":stat.inference_ms,"batch_size":stat.batch_size,"motion":{"frame":stat.motion_frame,"scale":stat.motion_scale,"inliers":stat.inliers,"phase_psr":stat.phase_psr,"method":stat.method},"detect_ms":stat.detect_ms,"motion_ms":stat.motion_ms,"readback_bytes":stat.readback_bytes})
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        if let Some(o) = self.overlay.take() {
            o.stop()
        }
        if let Some(e) = self.engine.take() {
            e.stop()
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vision_contract() {
        for backend in ["cpu", "auto", "directml"] {
            let s = Settings {
                inference_backend: backend.into(),
                exclusions: vec![[0., 0., 1., 1.]; 16],
                ..Default::default()
            };
            let cfg = s.config().unwrap();
            assert_eq!(cfg.detector.inference_backend, backend);
            assert_eq!(
                cfg.detector.hud_exclusions_norm.len(),
                default_hud_exclusions().len() + 16
            );
        }
        assert!(!Settings::valid_vision("gpu", &[]));
        assert!(!Settings::valid_vision("cpu", &[[0., 0., 1., 1.]; 17]));
        for bad in [
            [0., 0., 0., 1.],
            [0., 0., 1., 1.1],
            [0., 1., 1., 0.],
            [f32::NAN, 0., 1., 1.],
        ] {
            assert!(!Settings::valid_vision("cpu", &[bad]));
        }
        let h = TelemetryHistory::new(240);
        for i in 0..300 {
            h.push(FrameTimings {
                window_found: true,
                capture_fps: i as f32,
                inference_backend: "cpu".into(),
                ..Default::default()
            });
        }
        let rows = history(&h);
        assert_eq!(rows.len(), 120);
        assert_eq!(rows[0]["capture_fps"], 180.0);
        assert_eq!(rows[119]["inference_backend"], "cpu");
    }
    #[test]
    fn preview_encodes_and_scales_cleanly() {
        let w = 2560u32;
        let h = 1440u32;
        let rgba = [255u8, 106, 2, 255].repeat((w * h) as usize);
        let raw = PreviewRaw {
            frame_seq: 42,
            width: w,
            height: h,
            rgba,
            detections: vec![[0.1, 0.2, 0.15, 0.25]],
            minimap: Some([0.005, 0.71, 0.16, 0.99]),
            bax: Some([0.7, 0.05, 0.95, 0.2]),
            exclusions: vec![[0.3, 0.3, 0.4, 0.4]],
            hud: vec![[0.0, 0.0, 0.195, 0.44]],
        };
        let frame = encode_preview_png(raw, 960).expect("PNG 编码成功");
        assert_eq!(frame.frame, 42);
        assert_eq!((frame.width, frame.height), (960, 540));
        assert!(frame.png.starts_with(&[0x89, b'P', b'N', b'G']));
        assert_eq!(frame.detections.len(), 1);
        assert_eq!(frame.exclusions.len(), 1);
        let decoded = image::load_from_memory(&frame.png)
            .expect("PNG 可解码")
            .to_rgba8();
        assert_eq!(decoded.dimensions(), (960, 540));
        assert_eq!(decoded.get_pixel(480, 270).0, [255, 106, 2, 255]);

        let closed = PreviewHandle {
            slot: Default::default(),
            shutdown: Arc::new(AtomicBool::new(true)),
        };
        assert!(closed.capture(Duration::from_millis(10)).is_err());
        let timeout_h = PreviewHandle {
            slot: Default::default(),
            shutdown: Arc::new(AtomicBool::new(false)),
        };
        assert!(timeout_h.capture(Duration::from_millis(15)).is_err());
    }
    #[test]
    fn timed_out_preview_releases_request() {
        let handle = PreviewHandle {
            slot: Default::default(),
            shutdown: Arc::new(AtomicBool::new(false)),
        };
        for _ in 0..2 {
            assert!(handle.capture(Duration::ZERO).is_err());
            assert!(handle.slot.lock().is_none());
        }
    }
    #[test]
    fn duplicate_preview_preserves_first_request() {
        let (reply, rx) = bounded(1);
        let requested = Instant::now();
        let handle = PreviewHandle {
            slot: Default::default(),
            shutdown: Arc::new(AtomicBool::new(false)),
        };
        *handle.slot.lock() = Some(PreviewRequest {
            id: Arc::new(()),
            requested,
            deadline: requested + Duration::from_secs(15),
            reply,
        });
        assert!(handle.capture(Duration::ZERO).is_err());
        let pending = handle.slot.lock().take().expect("首个请求仍在等待");
        pending
            .reply
            .try_send(Err("first".to_owned()))
            .expect("响应");
        assert_eq!(
            rx.try_recv().expect("首个响应").expect_err("测试错误"),
            "first"
        );
    }
    #[test]
    fn public_contract() {
        fn send<T: Send>() {}
        send::<Runtime>();
        let mut s = Settings::default();
        assert_eq!(s.config().unwrap().capture.backend, "dxgi");
        s.backend = "wgc".into();
        s.map = "winter".into();
        let cfg = s.config().unwrap();
        assert_eq!(cfg.detector.preset_name, "snow_high_contrast");
        assert_eq!(cfg.detector.warm_bands.len(), 5);
        s.ttl_sec = f32::NAN;
        assert!(s.config().is_err());
    }
}
