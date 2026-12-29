// 移植自 lastseen-rs/crates/common/src/telemetry.rs，来源与改动见扩展 NOTICE.md。
#![forbid(unsafe_code)]
use arc_swap::ArcSwapOption;
use serde::{Deserialize, Serialize};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FrameTimings {
    #[serde(default)]
    pub inference_backend: String,
    pub timestamp_sec: f64,
    pub capture_ms: f32,
    pub gpu_cs_ms: f32,
    pub gpu_wall_ms: f32,
    pub readback_bytes: usize,
    pub detection_frame: bool,
    pub direct_surface: bool,
    pub vision_latency_ms: f32,
    pub motion_ms: f32,
    pub motion_frame: u64,
    pub motion_scale: f32,
    pub inliers: u32,
    pub phase_psr: f32,
    pub method: String,
    pub inference_ms: f32,
    pub batch_size: usize,
    pub detections: usize,
    pub detect_ms: f32,
    pub track_ms: f32,
    pub minimap_ms: f32,
    pub render_ms: f32,
    pub total_vision_ms: f32,
    pub capture_fps: f32,
    pub detect_fps: f32,
    pub overlay_fps: f32,
    pub active_tracks: u32,
    pub last_seen_count: u32,
    pub offscreen_hidden_count: u32,
    pub relocalizations: u64,
    pub ghost_suppressions: u64,
    pub backend_name: String,
    pub wgc_borderless: bool,
    pub window_found: bool,
    pub window_resolution: [u32; 2],
}

pub struct TelemetryHistory {
    next: AtomicUsize,
    slots: Vec<ArcSwapOption<(usize, FrameTimings)>>,
}
impl TelemetryHistory {
    pub fn new(capacity: usize) -> Self {
        Self {
            next: AtomicUsize::new(0),
            slots: (0..capacity.max(1))
                .map(|_| ArcSwapOption::empty())
                .collect(),
        }
    }
    pub fn push(&self, s: FrameTimings) {
        let i = self.next.fetch_add(1, Ordering::AcqRel);
        self.slots[i % self.slots.len()].store(Some(Arc::new((i, s))));
    }
    fn at(&self, i: usize) -> Option<FrameTimings> {
        let item = self.slots[i % self.slots.len()].load_full()?;
        (item.0 == i).then(|| item.1.clone())
    }
    pub fn latest(&self) -> FrameTimings {
        let end = self.next.load(Ordering::Acquire);
        (end.saturating_sub(2)..end)
            .rev()
            .find_map(|i| self.at(i))
            .unwrap_or_default()
    }
    pub fn snapshot(&self) -> Vec<FrameTimings> {
        let end = self.next.load(Ordering::Acquire);
        (end.saturating_sub(self.slots.len())..end)
            .filter_map(|i| self.at(i))
            .collect()
    }
}
