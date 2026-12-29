// 移植自 lastseen-rs/crates/common/src/types.rs，来源与改动见扩展 NOTICE.md。
#![forbid(unsafe_code)]
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverlayTheme {
    TacticalGhost,
    HighContrastAlert,
    MinimalReticle,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WindowGeometry {
    pub hwnd_raw: isize,
    pub client_x: i32,
    pub client_y: i32,
    pub width: u32,
    pub height: u32,
    pub dpi: u32,
    pub visible: bool,
    pub minimized: bool,
    pub foreground: bool,
    pub title: String,
    pub class_name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DetectionSource {
    HealthBar,
    TopEdge,
    Badge,
}

#[derive(Debug, Clone)]
pub struct Detection {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub cx: f32,
    pub cy: f32,
    pub color_band_idx: u8,
    pub color_band: String,
    pub display_rgb: [u8; 3],
    pub peak_hue: f32,
    pub classification: Option<[f32; 3]>,
    pub confidence: f32,
    pub has_healthbar: bool,
    pub dark_ratio: f32,
    pub warm_pixels: u32,
    pub source_tag: DetectionSource,
    /// Normalized 12x16 silhouette descriptor (192 dims) for conservative re-association.
    pub patch_desc: Vec<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MotionMethod {
    Identity,
    PhaseOnly,
    PhasePlusLkRansac,
    KeyframeReloc,
    Lost,
}

#[derive(Debug, Clone)]
pub struct MotionEstimate {
    pub frame_seq: u64,
    pub timestamp_sec: f64,
    /// Row-major 3x3 homography mapping previous frame pixels -> current frame pixels.
    pub homography: [[f64; 3]; 3],
    pub dx_px: f32,
    pub dy_px: f32,
    pub scale: f32,
    pub confidence: f32,
    pub inliers: u32,
    pub phase_psr: f32,
    pub method: MotionMethod,
    pub lost: bool,
    pub relocalized_keyframe_id: Option<u64>,
    /// Row-major 3x3 homography mapping matched keyframe pixels -> current frame pixels.
    pub reloc_homography: Option<[[f64; 3]; 3]>,
    pub current_keyframe_id: Option<u64>,
}

impl Default for MotionEstimate {
    fn default() -> Self {
        Self {
            frame_seq: 0,
            timestamp_sec: 0.0,
            homography: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            dx_px: 0.0,
            dy_px: 0.0,
            scale: 1.0,
            confidence: 1.0,
            inliers: 0,
            phase_psr: 0.0,
            method: MotionMethod::Identity,
            lost: false,
            relocalized_keyframe_id: None,
            reloc_homography: None,
            current_keyframe_id: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MinimapDot {
    pub cx: f32,
    pub cy: f32,
    pub color_band: String,
    pub area: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MinimapMarker {
    pub id: u64,
    pub cx: f32,
    pub cy: f32,
    pub color_band: String,
    pub display_rgb: [u8; 3],
    pub remaining_sec: f32,
    pub ttl_sec: f32,
    pub alpha: f32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MinimapState {
    pub roi_px: [i32; 4],
    pub active_dots: Vec<MinimapDot>,
    pub last_seen_markers: Vec<MinimapMarker>,
    pub frustum_centroid: Option<[f32; 2]>,
    pub frustum_bbox: Option<[i32; 4]>,
    pub frustum_dx: f32,
    pub frustum_dy: f32,
}

#[derive(Debug, Clone)]
pub struct RenderMarker {
    pub id: u64,
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub color_band: String,
    pub display_rgb: [u8; 3],
    pub remaining_sec: f32,
    pub ttl_sec: f32,
    pub alpha: f32,
    pub age_sec: f32,
    pub relocalized: bool,
    pub is_active_debug: bool,
}

#[derive(Debug, Clone)]
pub struct RenderScene {
    pub frame_seq: u64,
    pub timestamp_sec: f64,
    pub width: u32,
    pub height: u32,
    pub overlay_enabled: bool,
    pub theme: OverlayTheme,
    pub marker_scale: f32,
    pub marker_opacity: f32,
    pub show_hud_pill: bool,
    pub show_active_debug: bool,
    pub show_minimap_markers: bool,
    pub markers: Vec<RenderMarker>,
    pub minimap: Option<MinimapState>,
    pub status_text: String,
    /// Overlay dirty rects (x1, y1, x2, y2) used only as motion-exclusion mask in DXGI fallback mode.
    pub dirty_rects: Vec<[f32; 4]>,
}

impl Default for RenderScene {
    fn default() -> Self {
        Self {
            frame_seq: 0,
            timestamp_sec: 0.0,
            width: 2560,
            height: 1440,
            overlay_enabled: true,
            theme: OverlayTheme::TacticalGhost,
            marker_scale: 1.0,
            marker_opacity: 0.9,
            show_hud_pill: true,
            show_active_debug: false,
            show_minimap_markers: true,
            markers: Vec::new(),
            minimap: None,
            status_text: "lastseen-rs 就绪".to_string(),
            dirty_rects: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct PreviewRaw {
    pub frame_seq: u64,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub detections: Vec<[f32; 4]>,
    pub minimap: Option<[f32; 4]>,
    pub bax: Option<[f32; 4]>,
    pub exclusions: Vec<[f32; 4]>,
    pub hud: Vec<[f32; 4]>,
}

#[derive(Debug, Clone)]
pub struct PreviewFrame {
    pub frame: u64,
    pub width: u32,
    pub height: u32,
    pub png: Vec<u8>,
    pub detections: Vec<[f32; 4]>,
    pub minimap: Option<[f32; 4]>,
    pub bax: Option<[f32; 4]>,
    pub exclusions: Vec<[f32; 4]>,
    pub hud: Vec<[f32; 4]>,
}

#[derive(Debug, Clone)]
pub enum ControlCommand {
    ClearLastSeen,
    Shutdown,
}

#[inline]
pub fn project_point(h: &[[f64; 3]; 3], x: f64, y: f64) -> Option<(f64, f64)> {
    let w = h[2][0] * x + h[2][1] * y + h[2][2];
    if w.abs() < 1e-6 {
        return None;
    }
    let nx = (h[0][0] * x + h[0][1] * y + h[0][2]) / w;
    let ny = (h[1][0] * x + h[1][1] * y + h[1][2]) / w;
    if !nx.is_finite() || !ny.is_finite() {
        return None;
    }
    Some((nx, ny))
}

#[inline]
pub fn compose_homography(a: &[[f64; 3]; 3], b: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut out = [[0.0f64; 3]; 3];
    for r in 0..3 {
        for c in 0..3 {
            out[r][c] = a[r][0] * b[0][c] + a[r][1] * b[1][c] + a[r][2] * b[2][c];
        }
    }
    if out[2][2].abs() > 1e-9 {
        let inv = 1.0 / out[2][2];
        for row in &mut out {
            for val in row {
                *val *= inv;
            }
        }
    }
    out
}

#[inline]
pub fn rgb_to_opencv_hsv(r: u8, g: u8, b: u8) -> (u8, u8, u8) {
    let rf = r as f32;
    let gf = g as f32;
    let bf = b as f32;
    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let delta = max - min;
    let v = max.round().clamp(0.0, 255.0) as u8;
    let s = if max > 0.0 {
        ((delta / max) * 255.0).round().clamp(0.0, 255.0) as u8
    } else {
        0
    };
    let h_deg = if delta <= 0.0 {
        0.0
    } else if (max - rf).abs() < 1e-5 {
        60.0 * (((gf - bf) / delta) % 6.0)
    } else if (max - gf).abs() < 1e-5 {
        60.0 * (((bf - rf) / delta) + 2.0)
    } else {
        60.0 * (((rf - gf) / delta) + 4.0)
    };
    let h_deg = if h_deg < 0.0 { h_deg + 360.0 } else { h_deg };
    let h = (h_deg * 0.5).round().clamp(0.0, 179.0) as u8;
    (h, s, v)
}
