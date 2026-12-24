// 移植自 lastseen-rs/crates/tracker/src/smoother.rs，来源与改动见扩展 NOTICE.md。
#![forbid(unsafe_code)]
use crate::common::{RenderMarker, RenderScene};
use std::collections::HashMap;

struct SmoothState {
    x: f32,
    y: f32,
    alpha: f32,
    last_seen_seq: u64,
}

/// Render-thread lock-free coordinate low-pass filter & short-horizon velocity extrapolator.
/// Runs at 60–144 FPS to keep Direct2D markers butter-smooth between tracker updates.
pub struct RenderSmoother {
    states: HashMap<u64, SmoothState>,
    seq: u64,
}

impl Default for RenderSmoother {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderSmoother {
    pub fn new() -> Self {
        Self {
            states: HashMap::new(),
            seq: 0,
        }
    }

    pub fn clear(&mut self) {
        self.states.clear();
    }

    pub fn smooth_scene(
        &mut self,
        scene: &RenderScene,
        now_sec: f64,
        smooth_alpha: f32,
        max_extrap_sec: f32,
    ) -> RenderScene {
        self.seq += 1;
        let dt_extrap =
            ((now_sec - scene.timestamp_sec) as f32).clamp(0.0, max_extrap_sec.max(0.0));
        let alpha_pos = smooth_alpha.clamp(0.12, 1.0);

        let mut out_markers = Vec::with_capacity(scene.markers.len());
        let mut dirty_rects = Vec::with_capacity(scene.markers.len());
        let pad = 42.0 * scene.marker_scale.clamp(0.5, 2.0);

        for m in &scene.markers {
            let target_x = m.x + m.vx * dt_extrap;
            let target_y = m.y + m.vy * dt_extrap;

            let st = self.states.entry(m.id).or_insert(SmoothState {
                x: target_x,
                y: target_y,
                alpha: m.alpha,
                last_seen_seq: self.seq,
            });

            let dist = (target_x - st.x).hypot(target_y - st.y);
            if dist > 75.0 || m.relocalized {
                st.x = target_x;
                st.y = target_y;
            } else {
                st.x += (target_x - st.x) * alpha_pos;
                st.y += (target_y - st.y) * alpha_pos;
            }
            st.alpha += (m.alpha - st.alpha) * 0.35;
            st.last_seen_seq = self.seq;

            let mut nm: RenderMarker = m.clone();
            nm.x = st.x;
            nm.y = st.y;
            nm.alpha = st.alpha;
            dirty_rects.push([nm.x - pad, nm.y - pad, nm.x + pad, nm.y + pad]);
            out_markers.push(nm);
        }

        let cur_seq = self.seq;
        self.states.retain(|_, s| cur_seq - s.last_seen_seq <= 4);

        let mut out = scene.clone();
        out.markers = out_markers;
        out.dirty_rects = dirty_rects;
        out
    }
}
