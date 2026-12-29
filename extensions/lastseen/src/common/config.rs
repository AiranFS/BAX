// 移植自 lastseen-rs/crates/common/src/config.rs，来源与改动见扩展 NOTICE.md。
#![forbid(unsafe_code)]
use crate::common::types::OverlayTheme;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarmBandConfig {
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// OpenCV-compatible hue ranges in [0, 179], inclusive.
    pub ranges: Vec<[u8; 2]>,
    pub min_s: u8,
    pub min_v: u8,
    #[serde(default = "default_display_rgb")]
    pub display_rgb: [u8; 3],
}

fn default_true() -> bool {
    true
}

fn default_display_rgb() -> [u8; 3] {
    [255, 110, 82]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExclusionZone {
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Normalized [x1, y1, x2, y2] in [0.0, 1.0].
    pub rect: [f32; 4],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowConfig {
    pub title_keywords: Vec<String>,
    pub class_keywords: Vec<String>,
    pub require_foreground: bool,
    pub hide_when_unfocused: bool,
    pub poll_interval_ms: u64,
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self {
            title_keywords: vec!["BrokenArrow".into(), "Broken Arrow".into()],
            class_keywords: vec!["UnityWndClass".into()],
            require_foreground: false,
            hide_when_unfocused: true,
            poll_interval_ms: 400,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptureConfig {
    /// "wgc" | "dxgi" | "auto"
    pub backend: String,
    pub target_fps: u32,
    pub borderless_wgc: bool,
    pub dxgi_timeout_ms: u32,
}

impl Default for CaptureConfig {
    fn default() -> Self {
        Self {
            backend: "dxgi".into(),
            target_fps: 90,
            borderless_wgc: true,
            dxgi_timeout_ms: 16,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectorConfig {
    pub preset_name: String,
    pub warm_bands: Vec<WarmBandConfig>,
    pub friendly_hue_range: [u8; 2],
    pub friendly_min_s: u8,
    pub friendly_min_v: u8,
    pub min_dark_ratio: f32,
    pub friendly_veto_ratio: f32,
    pub enable_healthbar_stack_split: bool,
    pub enable_topbar_edge_recovery: bool,
    pub hud_exclusions_norm: Vec<ExclusionZone>,
    pub nms_same_band_radius_ratio: f32,
    pub nms_cross_band_radius_ratio: f32,
    pub min_confidence: f32,
    /// Optional ONNX micro-classifier model path (when ort-classifier feature is enabled).
    pub onnx_classifier_path: Option<String>,
    #[serde(default = "default_inference_backend")]
    pub inference_backend: String,
    pub onnx_blend_weight: f32,
}

fn default_inference_backend() -> String {
    "auto".into()
}

impl Default for DetectorConfig {
    fn default() -> Self {
        Self {
            preset_name: "default_player_warm".into(),
            warm_bands: default_warm_bands(),
            friendly_hue_range: [58, 141],
            friendly_min_s: 110,
            friendly_min_v: 70,
            min_dark_ratio: 0.22,
            friendly_veto_ratio: 1.35,
            enable_healthbar_stack_split: true,
            enable_topbar_edge_recovery: true,
            hud_exclusions_norm: default_hud_exclusions(),
            nms_same_band_radius_ratio: 0.48,
            nms_cross_band_radius_ratio: 0.22,
            min_confidence: 0.42,
            onnx_classifier_path: None,
            inference_backend: default_inference_backend(),
            onnx_blend_weight: 0.35,
        }
    }
}

pub fn default_warm_bands() -> Vec<WarmBandConfig> {
    vec![
        WarmBandConfig {
            name: "red_crimson".into(),
            enabled: true,
            ranges: vec![[0, 7], [160, 179]],
            min_s: 145,
            min_v: 90,
            display_rgb: [255, 76, 98],
        },
        WarmBandConfig {
            name: "magenta".into(),
            enabled: true,
            ranges: vec![[143, 159]],
            min_s: 145,
            min_v: 90,
            display_rgb: [238, 92, 214],
        },
        WarmBandConfig {
            name: "orange_amber".into(),
            enabled: true,
            ranges: vec![[8, 21]],
            min_s: 150,
            min_v: 95,
            display_rgb: [255, 148, 56],
        },
        WarmBandConfig {
            name: "yellow".into(),
            enabled: true,
            ranges: vec![[22, 35]],
            min_s: 165,
            min_v: 120,
            display_rgb: [255, 214, 68],
        },
    ]
}

pub fn default_hud_exclusions() -> Vec<ExclusionZone> {
    vec![
        ExclusionZone {
            name: "left_callin_panel".into(),
            enabled: true,
            rect: [0.0, 0.0, 0.195, 0.44],
        },
        ExclusionZone {
            name: "left_player_banner".into(),
            enabled: true,
            rect: [0.0, 0.42, 0.18, 0.51],
        },
        ExclusionZone {
            name: "bottom_left_minimap_and_groups".into(),
            enabled: true,
            rect: [0.0, 0.65, 0.21, 1.0],
        },
        ExclusionZone {
            name: "bottom_unit_and_command_bar".into(),
            enabled: true,
            rect: [0.21, 0.83, 1.0, 1.0],
        },
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MinimapConfig {
    pub enabled: bool,
    pub roi_norm: [f32; 4],
    pub ttl_sec: f32,
    pub enable_frustum_tracking: bool,
}

impl Default for MinimapConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            roi_norm: [0.00547, 0.71319, 0.16094, 0.98958],
            ttl_sec: 10.0,
            enable_frustum_tracking: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MotionConfig {
    pub enabled: bool,
    pub downscale_width: u32,
    pub downscale_height: u32,
    pub lk_max_corners: usize,
    pub lk_min_inliers: u32,
    pub ransac_reproj_thresh: f64,
    pub max_reproj_error_px: f64,
    pub max_det_change_ratio: f64,
    pub keyframe_buffer_size: usize,
    pub keyframe_reloc_min_inliers: u32,
    pub keyframe_min_interval_sec: f64,
    pub keyframe_min_shift_px: f32,
    pub max_uncertainty_px: f32,
}

impl Default for MotionConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            downscale_width: 640,
            downscale_height: 360,
            lk_max_corners: 280,
            lk_min_inliers: 14,
            ransac_reproj_thresh: 3.5,
            max_reproj_error_px: 3.2,
            max_det_change_ratio: 1.85,
            keyframe_buffer_size: 16,
            keyframe_reloc_min_inliers: 20,
            keyframe_min_interval_sec: 0.9,
            keyframe_min_shift_px: 60.0,
            max_uncertainty_px: 85.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackerConfig {
    pub ttl_sec: f32,
    pub confirm_frames: u32,
    /// Base occlusion grace for stationary targets (sec).
    pub occlusion_grace_sec: f32,
    /// Extended max occlusion grace for fast-moving targets to prevent ghost trails (sec).
    pub moving_occlusion_grace_sec: f32,
    /// Speed threshold (px/sec at 1440p) above which a target is considered moving.
    pub moving_speed_px_per_sec: f32,
    /// Window (sec) during which a newly re-acquired same-color moving unit purges a trailing ghost marker.
    pub ghost_suppress_window_sec: f32,
    /// Radius multiplier for nearby same-color reappearance suppression.
    pub ghost_suppress_radius_mult: f32,
    pub fade_start_ratio: f32,
    pub base_match_gate_ratio: f32,
    pub max_unit_speed_norm_per_sec: f32,
    pub reassoc_color_must_match: bool,
    pub reassoc_min_appearance_sim: f32,
    pub reassoc_ambiguity_margin: f32,
    pub max_tracks: usize,
    /// Render-side low-pass coordinate filter strength [0.1..1.0].
    pub render_smooth_alpha: f32,
    /// Max short-horizon velocity extrapolation (sec) during render between tracker frames.
    pub render_max_extrap_sec: f32,
}

impl Default for TrackerConfig {
    fn default() -> Self {
        Self {
            ttl_sec: 10.0,
            confirm_frames: 2,
            occlusion_grace_sec: 0.35,
            moving_occlusion_grace_sec: 0.95,
            moving_speed_px_per_sec: 22.0,
            ghost_suppress_window_sec: 1.35,
            ghost_suppress_radius_mult: 2.2,
            fade_start_ratio: 0.5,
            base_match_gate_ratio: 0.032,
            max_unit_speed_norm_per_sec: 0.055,
            reassoc_color_must_match: true,
            reassoc_min_appearance_sim: 0.22,
            reassoc_ambiguity_margin: 18.0,
            max_tracks: 120,
            render_smooth_alpha: 0.42,
            render_max_extrap_sec: 0.06,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OverlayConfig {
    pub enabled: bool,
    pub theme: OverlayTheme,
    pub marker_scale: f32,
    pub marker_opacity: f32,
    pub target_fps: u32,
    pub show_active_debug_boxes: bool,
    pub show_minimap_markers: bool,
    pub show_hud_status_pill: bool,
}

impl Default for OverlayConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            theme: OverlayTheme::TacticalGhost,
            marker_scale: 1.0,
            marker_opacity: 0.92,
            target_fps: 120,
            show_active_debug_boxes: false,
            show_minimap_markers: true,
            show_hud_status_pill: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(skip)]
    pub exclude_screen: Option<[i32; 4]>,
    #[serde(default = "default_colors")]
    pub slots: [[u8; 3]; 11],
    #[serde(default)]
    pub window: WindowConfig,
    #[serde(default)]
    pub capture: CaptureConfig,
    #[serde(default)]
    pub detector: DetectorConfig,
    #[serde(default)]
    pub minimap: MinimapConfig,
    #[serde(default)]
    pub motion: MotionConfig,
    #[serde(default)]
    pub tracker: TrackerConfig,
    #[serde(default)]
    pub overlay: OverlayConfig,
}

pub const DEFAULT_COLORS: [[u8; 3]; 11] = [
    [0, 147, 255],
    [0, 186, 255],
    [0, 75, 255],
    [128, 0, 255],
    [0, 255, 255],
    [0, 255, 103],
    [255, 0, 111],
    [255, 170, 67],
    [255, 106, 2],
    [250, 235, 4],
    [246, 0, 255],
];
fn default_colors() -> [[u8; 3]; 11] {
    DEFAULT_COLORS
}
impl Default for AppConfig {
    fn default() -> Self {
        let mut cfg = Self {
            slots: DEFAULT_COLORS,
            exclude_screen: None,
            window: Default::default(),
            capture: Default::default(),
            detector: Default::default(),
            tracker: Default::default(),
            overlay: Default::default(),
            motion: Default::default(),
            minimap: Default::default(),
        };
        cfg.set_slots(DEFAULT_COLORS);
        cfg
    }
}
impl AppConfig {
    pub fn set_slots(&mut self, slots: [[u8; 3]; 11]) {
        self.slots = slots;
        self.detector.warm_bands = slots[6..]
            .iter()
            .enumerate()
            .map(|(i, &display_rgb)| WarmBandConfig {
                name: format!("enemy_{}", i + 1),
                enabled: true,
                ranges: vec![[0, 179]],
                min_s: 0,
                min_v: 0,
                display_rgb,
            })
            .collect();
    }
}

/// 同距离时优先较早的槽位，避免重色时将友方标为敌方。
pub fn nearest_slot(rgb: [u8; 3], slots: &[[u8; 3]; 11]) -> Option<usize> {
    let mut best = 96 * 96 + 1;
    let mut slot = None;
    for (i, c) in slots.iter().enumerate() {
        let d = (0..3)
            .map(|j| (rgb[j] as i32 - c[j] as i32).pow(2))
            .sum::<i32>();
        if d < best {
            best = d;
            slot = Some(i)
        }
    }
    slot
}
#[cfg(test)]
mod slot_tests {
    use super::*;
    #[test]
    fn nearest_color_and_duplicate_ties() {
        for (i, c) in DEFAULT_COLORS.into_iter().enumerate() {
            assert_eq!(nearest_slot(c, &DEFAULT_COLORS), Some(i));
        }
        let mut slots = DEFAULT_COLORS;
        slots[9] = slots[2];
        assert_eq!(nearest_slot(slots[9], &slots), Some(2));
        assert_eq!(nearest_slot([64; 3], &slots), None);
    }
}
