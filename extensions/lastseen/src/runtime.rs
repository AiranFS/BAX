#![forbid(unsafe_code)]
use crate::{common::*, overlay, tracker};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc};

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub backend: String,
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
    pub fn stop(self) {
        drop(self)
    }
    pub fn status(&self) -> Value {
        let h = self.handles();
        let stat = h.telemetry.latest();
        let scene = h.scene.load();
        json!({"running":!h.shutdown.load(std::sync::atomic::Ordering::Acquire),"focused":h.geometry.load().as_ref().as_ref().is_some_and(|g|g.foreground),"backend":self.settings.backend,"actual_backend":stat.backend_name,"model":**h.model.load(),"error":**h.error.load(),"preset":h.config.load().detector.preset_name,"capture_fps":stat.capture_fps,"render_fps":stat.overlay_fps,"markers":scene.markers.len(),"detections":stat.detections,"active_tracks":stat.active_tracks,"frame":scene.frame_seq,"oldest_marker_sec":scene.markers.iter().map(|m|m.age_sec).fold(0.0_f32,f32::max),"marker_slots":scene.markers.iter().map(|m|m.color_band.as_str()).collect::<std::collections::BTreeSet<_>>(),"inference_ms":stat.inference_ms,"batch_size":stat.batch_size,"motion":{"frame":stat.motion_frame,"scale":stat.motion_scale,"inliers":stat.inliers,"phase_psr":stat.phase_psr,"method":stat.method},"detect_ms":stat.detect_ms,"motion_ms":stat.motion_ms,"readback_bytes":stat.readback_bytes})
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
