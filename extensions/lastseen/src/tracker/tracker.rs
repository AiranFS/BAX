// 移植自 lastseen-rs/crates/tracker/src/tracker.rs，来源与改动见扩展 NOTICE.md。
#![forbid(unsafe_code)]
use crate::common::{
    AppConfig, Detection, MinimapState, MotionEstimate, RenderMarker, compose_homography,
    project_point,
};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackState {
    Tentative,
    Active,
    Occluded,
    LastSeen,
    OffscreenHidden,
}

#[derive(Debug, Clone)]
pub struct Track {
    pub id: u64,
    pub state: TrackState,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub vx: f32,
    pub vy: f32,
    pub speed_ema: f32,
    pub color_band: String,
    pub display_rgb: [u8; 3],
    pub confidence: f32,
    pub hits: u32,
    pub last_seen_ts: f64,
    pub last_active_ts: f64,
    pub lost_ts: Option<f64>,
    pub uncertainty_px: f32,
    pub patch_desc: Vec<f32>,
    pub anchor_kf_id: Option<u64>,
    pub anchor_kf_pos: Option<(f64, f64)>,
    pub relocalized: bool,
    pub minimap_anchor: Option<[f32; 2]>,
}

#[derive(Debug, Clone, Default)]
pub struct TrackerStats {
    pub active_count: u32,
    pub last_seen_count: u32,
    pub offscreen_hidden_count: u32,
    pub total_reassociations: u64,
    pub total_relocalizations: u64,
    pub total_conservative_skips: u64,
    pub total_ghost_suppressions: u64,
}

#[inline]
fn cosine_sim(a: &[f32], b: &[f32]) -> f32 {
    if a.is_empty() || a.len() != b.len() {
        return 0.5;
    }
    let dot: f32 = a.iter().zip(b.iter()).map(|(x, y)| x * y).sum();
    dot.clamp(0.0, 1.0)
}

pub struct MultiTargetTracker {
    tracks: HashMap<u64, Track>,
    next_id: u64,
    last_ts: Option<f64>,
    kf_to_current: HashMap<u64, [[f64; 3]; 3]>,
    pub stats: TrackerStats,
}

impl Default for MultiTargetTracker {
    fn default() -> Self {
        Self::new()
    }
}

// 将最后一次实际观测的位置投影到小地图，绝对锚点避免多帧重用同一增量。
fn frustum(mm: &MinimapState) -> Option<([f32; 2], [f32; 2])> {
    let [l, t, r, b] = mm.frustum_bbox?;
    let [cx, cy] = mm.frustum_centroid?;
    let [x1, y1, x2, y2] = mm.roi_px;
    if l < x1
        || t < y1
        || r > x2
        || b > y2
        || r - l < 12
        || b - t < 12
        || !(l as f32..=r as f32).contains(&cx)
        || !(t as f32..=b as f32).contains(&cy)
    {
        return None;
    }
    Some(([cx, cy], [(r - l) as f32, (b - t) as f32]))
}
fn anchor_for(
    mm: Option<&MinimapState>,
    det: &Detection,
    width: u32,
    height: u32,
) -> Option<[f32; 2]> {
    let ([cx, cy], [w, h]) = frustum(mm?)?;
    Some([
        cx + (det.cx / width.max(1) as f32 - 0.5) * w,
        cy + (det.cy / height.max(1) as f32 - 0.5) * h,
    ])
}

impl MultiTargetTracker {
    pub fn new() -> Self {
        Self {
            tracks: HashMap::new(),
            next_id: 1,
            last_ts: None,
            kf_to_current: HashMap::new(),
            stats: TrackerStats::default(),
        }
    }

    pub fn clear_last_seen(&mut self) -> usize {
        let before = self.tracks.len();
        self.tracks
            .retain(|_, t| !matches!(t.state, TrackState::LastSeen | TrackState::OffscreenHidden));
        before.saturating_sub(self.tracks.len())
    }

    /// 评测在可见帧选取唯一已确认轨迹。此查询只读，不改变关联和追踪结果。
    pub(crate) fn observed_id(&self, now: f64, x: f32, y: f32, radius: f32) -> Option<u64> {
        let mut ids = self.tracks.values().filter(|track| {
            track.state == TrackState::Active
                && track.last_seen_ts == now
                && (track.x - x).hypot(track.y - y) < radius
        });
        let id = ids.next()?.id;
        ids.next().is_none().then_some(id)
    }

    pub fn reset(&mut self) {
        self.tracks.clear();
        self.kf_to_current.clear();
        self.last_ts = None;
    }

    pub fn apply_motion_only(
        &mut self,
        motion: &MotionEstimate,
        width: u32,
        height: u32,
        cfg: &AppConfig,
    ) {
        let now = motion.timestamp_sec;

        self.last_ts = Some(now);
        self.propagate_tracks(motion, None, width, height, cfg);
    }

    pub fn update(
        &mut self,
        detections: &[Detection],
        motion: &MotionEstimate,
        minimap: Option<&MinimapState>,
        width: u32,
        height: u32,
        cfg: &AppConfig,
    ) -> Vec<RenderMarker> {
        let now = motion.timestamp_sec;
        let dt = self
            .last_ts
            .map(|t| (now - t).clamp(0.001, 0.5))
            .unwrap_or(0.033) as f32;
        self.last_ts = Some(now);

        self.propagate_tracks(motion, minimap, width, height, cfg);

        let diag = (width as f32).hypot(height as f32).max(1.0);
        let scale = (height as f32 / 1440.0).max(0.5);
        let base_gate = cfg.tracker.base_match_gate_ratio * diag;
        let max_speed_px = cfg.tracker.max_unit_speed_norm_per_sec * diag;

        let active_ids: Vec<u64> = self
            .tracks
            .iter()
            .filter(|(_, t)| {
                matches!(
                    t.state,
                    TrackState::Active | TrackState::Tentative | TrackState::Occluded
                )
            })
            .map(|(&id, _)| id)
            .collect();

        let mut matched_dets = vec![false; detections.len()];
        let mut matched_tracks: HashMap<u64, usize> = HashMap::new();

        let mut pairs: Vec<(f32, u64, usize)> = Vec::new();
        for &tid in &active_ids {
            let tr = &self.tracks[&tid];
            let dt_since = (now - tr.last_seen_ts).clamp(0.0, 1.5) as f32;
            let pred_x = tr.x + tr.vx * dt_since.min(0.45);
            let pred_y = tr.y + tr.vy * dt_since.min(0.45);
            let gate = base_gate + max_speed_px * dt_since + tr.uncertainty_px * 0.5;

            for (di, det) in detections.iter().enumerate() {
                if cfg.tracker.reassoc_color_must_match && det.color_band != tr.color_band {
                    continue;
                }
                let dist = (det.cx - pred_x).hypot(det.cy - pred_y);
                let dist_raw = (det.cx - tr.x).hypot(det.cy - tr.y);
                let eff_dist = dist.min(dist_raw);
                if eff_dist <= gate {
                    let sim = cosine_sim(&tr.patch_desc, &det.patch_desc);
                    let cost = eff_dist - sim * 10.0;
                    pairs.push((cost, tid, di));
                }
            }
        }
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, tid, di) in pairs {
            if matched_dets[di] || matched_tracks.contains_key(&tid) {
                continue;
            }
            matched_dets[di] = true;
            matched_tracks.insert(tid, di);
        }

        for (&tid, &di) in &matched_tracks {
            let det = &detections[di];
            if let Some(tr) = self.tracks.get_mut(&tid) {
                let dt_obs = (now - tr.last_seen_ts).clamp(0.015, 0.8) as f32;
                let inst_vx =
                    ((det.cx - tr.x) / dt_obs).clamp(-max_speed_px * 1.5, max_speed_px * 1.5);
                let inst_vy =
                    ((det.cy - tr.y) / dt_obs).clamp(-max_speed_px * 1.5, max_speed_px * 1.5);

                if tr.hits >= 1 {
                    tr.vx = tr.vx * 0.55 + inst_vx * 0.45;
                    tr.vy = tr.vy * 0.55 + inst_vy * 0.45;
                } else {
                    tr.vx = 0.0;
                    tr.vy = 0.0;
                }
                let inst_speed = tr.vx.hypot(tr.vy);
                tr.speed_ema = tr.speed_ema * 0.6 + inst_speed * 0.4;

                tr.x = det.cx;
                tr.y = det.cy;
                tr.w = det.w;
                tr.h = det.h;
                tr.confidence = det.confidence;
                tr.hits += 1;
                tr.last_seen_ts = now;
                tr.last_active_ts = now;
                tr.lost_ts = None;
                tr.uncertainty_px = 1.5;
                tr.relocalized = false;
                tr.patch_desc = det.patch_desc.clone();
                if tr.hits >= cfg.tracker.confirm_frames {
                    tr.state = TrackState::Active;
                }
                if let Some(kf_id) = motion.current_keyframe_id {
                    tr.anchor_kf_id = Some(kf_id);
                    tr.anchor_kf_pos = Some((det.cx as f64, det.cy as f64));
                }
                tr.minimap_anchor = anchor_for(minimap, det, width, height);
            }
        }

        let hist_ids: Vec<u64> = self
            .tracks
            .iter()
            .filter(|(_, t)| matches!(t.state, TrackState::LastSeen | TrackState::OffscreenHidden))
            .map(|(&id, _)| id)
            .collect();

        let mut reassoc_used_tracks: HashMap<u64, bool> = HashMap::new();
        for (di, det) in detections.iter().enumerate() {
            if matched_dets[di] {
                continue;
            }
            let mut cands: Vec<(f32, u64)> = Vec::new();
            for &tid in &hist_ids {
                if reassoc_used_tracks.contains_key(&tid) {
                    continue;
                }
                let tr = &self.tracks[&tid];
                if cfg.tracker.reassoc_color_must_match && tr.color_band != det.color_band {
                    continue;
                }
                let sim = cosine_sim(&tr.patch_desc, &det.patch_desc);
                if sim < cfg.tracker.reassoc_min_appearance_sim {
                    continue;
                }
                let lost_elapsed = tr.lost_ts.map(|t| (now - t).max(0.0) as f32).unwrap_or(0.0);
                let gate = base_gate
                    + (max_speed_px * 0.45 * lost_elapsed).min(140.0 * scale)
                    + tr.uncertainty_px;
                let dist = (det.cx - tr.x).hypot(det.cy - tr.y);
                if dist <= gate {
                    cands.push((dist, tid));
                }
            }
            if cands.is_empty() {
                continue;
            }
            cands.sort_by(|a, b| a.0.total_cmp(&b.0));

            if cands.len() >= 2
                && (cands[1].0 - cands[0].0) < cfg.tracker.reassoc_ambiguity_margin * scale
            {
                self.stats.total_conservative_skips += 1;
                continue;
            }

            let best_tid = cands[0].1;
            matched_dets[di] = true;
            reassoc_used_tracks.insert(best_tid, true);
            self.stats.total_reassociations += 1;
            if let Some(tr) = self.tracks.get_mut(&best_tid) {
                tr.minimap_anchor = anchor_for(minimap, det, width, height);
                tr.state = TrackState::Active;
                tr.x = det.cx;
                tr.y = det.cy;
                tr.w = det.w;
                tr.h = det.h;
                tr.confidence = det.confidence;
                tr.hits += 1;
                tr.last_seen_ts = now;
                tr.last_active_ts = now;
                tr.lost_ts = None;
                tr.uncertainty_px = 1.5;
                tr.relocalized = false;
                tr.patch_desc = det.patch_desc.clone();
                if let Some(kf_id) = motion.current_keyframe_id {
                    tr.anchor_kf_id = Some(kf_id);
                    tr.anchor_kf_pos = Some((det.cx as f64, det.cy as f64));
                }
            }
        }

        let suppress_radius = base_gate * cfg.tracker.ghost_suppress_radius_mult;
        let suppress_win = cfg.tracker.ghost_suppress_window_sec;
        let mut ghosts_to_remove: Vec<u64> = Vec::new();

        for det in detections {
            for (&tid, tr) in &self.tracks {
                if tr.state != TrackState::LastSeen || tr.color_band != det.color_band {
                    continue;
                }
                let age = tr
                    .lost_ts
                    .map(|t| (now - t).max(0.0) as f32)
                    .unwrap_or(99.0);
                if age > suppress_win {
                    continue;
                }
                let was_moving = tr.speed_ema >= cfg.tracker.moving_speed_px_per_sec * scale * 0.75;
                if !was_moving {
                    continue;
                }
                let pred_x = tr.x + tr.vx * age.min(0.9);
                let pred_y = tr.y + tr.vy * age.min(0.9);
                let d_pred = (det.cx - pred_x).hypot(det.cy - pred_y);
                let d_orig = (det.cx - tr.x).hypot(det.cy - tr.y);
                if (d_pred <= suppress_radius || d_orig <= suppress_radius * 0.85)
                    && !ghosts_to_remove.contains(&tid)
                {
                    ghosts_to_remove.push(tid);
                }
            }
        }
        for gid in ghosts_to_remove {
            if self.tracks.remove(&gid).is_some() {
                self.stats.total_ghost_suppressions += 1;
            }
        }

        for (di, det) in detections.iter().enumerate() {
            if matched_dets[di] {
                continue;
            }
            if self.tracks.len() >= cfg.tracker.max_tracks {
                break;
            }
            let tid = self.next_id;
            self.next_id += 1;
            let state = if cfg.tracker.confirm_frames <= 1 {
                TrackState::Active
            } else {
                TrackState::Tentative
            };
            self.tracks.insert(
                tid,
                Track {
                    id: tid,
                    state,
                    x: det.cx,
                    y: det.cy,
                    w: det.w,
                    h: det.h,
                    vx: 0.0,
                    vy: 0.0,
                    speed_ema: 0.0,
                    color_band: det.color_band.clone(),
                    display_rgb: det.display_rgb,
                    confidence: det.confidence,
                    hits: 1,
                    last_seen_ts: now,
                    last_active_ts: now,
                    lost_ts: None,
                    uncertainty_px: 2.0,
                    patch_desc: det.patch_desc.clone(),
                    anchor_kf_id: motion.current_keyframe_id,
                    anchor_kf_pos: motion
                        .current_keyframe_id
                        .map(|_| (det.cx as f64, det.cy as f64)),
                    relocalized: false,
                    minimap_anchor: anchor_for(minimap, det, width, height),
                },
            );
        }

        let ttl = cfg.tracker.ttl_sec.max(1.0);
        let base_grace = cfg.tracker.occlusion_grace_sec.max(0.05);
        let moving_grace = cfg.tracker.moving_occlusion_grace_sec.max(base_grace);
        let speed_thresh = (cfg.tracker.moving_speed_px_per_sec * scale).max(5.0);
        let mut to_remove = Vec::new();

        for (&tid, tr) in &mut self.tracks {
            if matched_tracks.contains_key(&tid) || reassoc_used_tracks.contains_key(&tid) {
                continue;
            }
            match tr.state {
                TrackState::Tentative => {
                    if (now - tr.last_seen_ts) as f32 > base_grace {
                        to_remove.push(tid);
                    }
                }
                TrackState::Active => {
                    tr.state = TrackState::Occluded;
                }
                TrackState::Occluded => {
                    let miss_elapsed = (now - tr.last_seen_ts) as f32;
                    let speed_factor = (tr.speed_ema / speed_thresh).clamp(0.0, 1.0);
                    let eff_grace = base_grace + (moving_grace - base_grace) * speed_factor;

                    if speed_factor > 0.25 && miss_elapsed < eff_grace {
                        let decay = (-miss_elapsed * 2.5).exp();
                        tr.x += tr.vx * dt * decay;
                        tr.y += tr.vy * dt * decay;
                    }

                    if miss_elapsed >= eff_grace {
                        tr.lost_ts = Some(tr.last_active_ts + base_grace as f64);
                        tr.vx = 0.0;
                        tr.vy = 0.0;
                        let in_view = is_in_viewport(tr.x, tr.y, width, height);
                        if !motion.lost
                            && in_view
                            && tr.uncertainty_px <= cfg.motion.max_uncertainty_px
                        {
                            tr.state = TrackState::LastSeen;
                        } else {
                            tr.state = TrackState::OffscreenHidden;
                        }
                    }
                }
                TrackState::LastSeen | TrackState::OffscreenHidden => {
                    let lost_at = tr.lost_ts.unwrap_or(tr.last_active_ts);
                    if (now - lost_at) as f32 >= ttl {
                        to_remove.push(tid);
                    }
                }
            }
        }
        for tid in to_remove {
            self.tracks.remove(&tid);
        }

        self.build_render_markers(now, width, height, cfg)
    }

    fn propagate_tracks(
        &mut self,
        motion: &MotionEstimate,
        minimap: Option<&MinimapState>,
        width: u32,
        height: u32,
        cfg: &AppConfig,
    ) {
        if !motion.lost {
            for h_mat in self.kf_to_current.values_mut() {
                *h_mat = compose_homography(&motion.homography, h_mat);
            }
        }
        if let Some(kf_id) = motion.current_keyframe_id {
            self.kf_to_current.entry(kf_id).or_insert([
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 0.0, 1.0],
            ]);
        }
        if self.kf_to_current.len() > cfg.motion.keyframe_buffer_size * 2 {
            let min_id = self.kf_to_current.keys().copied().min();
            if let Some(mid) = min_id {
                self.kf_to_current.remove(&mid);
            }
        }

        let shift_mag = motion.dx_px.hypot(motion.dy_px);
        let unc_add = if motion.lost {
            35.0
        } else {
            (shift_mag * 0.035 + (1.0 - motion.confidence) * 4.5).min(24.0)
        };

        for tr in self.tracks.values_mut() {
            if let (Some(reloc_kf), Some(reloc_h)) =
                (motion.relocalized_keyframe_id, motion.reloc_homography)
                && tr.anchor_kf_id == Some(reloc_kf)
                && let Some((ax, ay)) = tr.anchor_kf_pos
                && let Some((rx, ry)) = project_point(&reloc_h, ax, ay)
            {
                let was_hidden = tr.state == TrackState::OffscreenHidden;
                tr.x = rx as f32;
                tr.y = ry as f32;
                tr.uncertainty_px = 2.0;
                tr.relocalized = true;
                if matches!(tr.state, TrackState::LastSeen | TrackState::OffscreenHidden) {
                    if is_in_viewport(tr.x, tr.y, width, height) {
                        tr.state = TrackState::LastSeen;
                        if was_hidden {
                            self.stats.total_relocalizations += 1;
                        }
                    } else {
                        tr.state = TrackState::OffscreenHidden;
                    }
                }
                continue;
            }

            // 优先使用上方关键帧单应矩阵。仅对历史轨迹尝试低精度回投。
            if (motion.lost || tr.state == TrackState::OffscreenHidden)
                && matches!(tr.state, TrackState::LastSeen | TrackState::OffscreenHidden)
                && let Some([ax, ay]) = tr.minimap_anchor
                && let Some(([cx, cy], [fw, fh])) = minimap.and_then(frustum)
            {
                tr.x = (0.5 + (ax - cx) / fw) * width as f32;
                tr.y = (0.5 + (ay - cy) / fh) * height as f32;
                tr.uncertainty_px = (width as f32 / fw).hypot(height as f32 / fh) * 1.5;
                let reliable = tr.uncertainty_px <= cfg.motion.max_uncertainty_px
                    && is_in_viewport(tr.x, tr.y, width, height);
                tr.relocalized = reliable;
                tr.state = if reliable {
                    TrackState::LastSeen
                } else {
                    TrackState::OffscreenHidden
                };
                continue;
            }
            if !motion.lost {
                if let Some((nx, ny)) = project_point(&motion.homography, tr.x as f64, tr.y as f64)
                {
                    tr.x = nx as f32;
                    tr.y = ny as f32;
                    tr.uncertainty_px = (tr.uncertainty_px + unc_add).min(250.0);
                } else {
                    tr.uncertainty_px = 250.0;
                }
            } else {
                tr.uncertainty_px = (tr.uncertainty_px + unc_add).min(250.0);
            }

            if matches!(tr.state, TrackState::LastSeen | TrackState::OffscreenHidden) {
                let in_view = is_in_viewport(tr.x, tr.y, width, height);
                if motion.lost || !in_view || tr.uncertainty_px > cfg.motion.max_uncertainty_px {
                    tr.state = TrackState::OffscreenHidden;
                } else {
                    tr.state = TrackState::LastSeen;
                }
            }
        }
    }

    pub fn build_render_markers(
        &mut self,
        now: f64,
        width: u32,
        height: u32,
        cfg: &AppConfig,
    ) -> Vec<RenderMarker> {
        let ttl = cfg.tracker.ttl_sec.max(1.0);
        let fade_start = cfg.tracker.fade_start_ratio.clamp(0.05, 0.95);
        let mut active_count = 0u32;
        let mut last_seen_count = 0u32;
        let mut offscreen_hidden_count = 0u32;
        let mut markers = Vec::new();

        for tr in self.tracks.values() {
            match tr.state {
                TrackState::Active | TrackState::Occluded => {
                    active_count += 1;
                    if cfg.overlay.show_active_debug_boxes
                        && is_in_viewport(tr.x, tr.y, width, height)
                    {
                        markers.push(RenderMarker {
                            id: tr.id,
                            x: tr.x,
                            y: tr.y,
                            vx: tr.vx,
                            vy: tr.vy,
                            color_band: tr.color_band.clone(),
                            display_rgb: tr.display_rgb,
                            remaining_sec: ttl,
                            ttl_sec: ttl,
                            alpha: 0.85,
                            age_sec: 0.0,
                            relocalized: false,
                            is_active_debug: true,
                        });
                    }
                }
                TrackState::LastSeen => {
                    let lost_at = tr.lost_ts.unwrap_or(tr.last_active_ts);
                    let elapsed = (now - lost_at).max(0.0) as f32;
                    if elapsed >= ttl || !is_in_viewport(tr.x, tr.y, width, height) {
                        continue;
                    }
                    last_seen_count += 1;
                    let rem = (ttl - elapsed).max(0.0);
                    let progress = (elapsed / ttl).clamp(0.0, 1.0);
                    let fade_in = (elapsed / 0.22).clamp(0.0, 1.0);
                    let fade_out = if progress <= fade_start {
                        1.0
                    } else {
                        let t = ((progress - fade_start) / (1.0 - fade_start)).clamp(0.0, 1.0);
                        1.0 - 0.82 * t
                    };
                    let alpha = (fade_in * fade_out).clamp(0.18, 1.0);

                    markers.push(RenderMarker {
                        id: tr.id,
                        x: tr.x,
                        y: tr.y,
                        vx: 0.0,
                        vy: 0.0,
                        color_band: tr.color_band.clone(),
                        display_rgb: tr.display_rgb,
                        remaining_sec: rem,
                        ttl_sec: ttl,
                        alpha,
                        age_sec: elapsed,
                        relocalized: tr.relocalized,
                        is_active_debug: false,
                    });
                }
                TrackState::OffscreenHidden => {
                    offscreen_hidden_count += 1;
                }
                TrackState::Tentative => {}
            }
        }

        markers.sort_by_key(|m| m.id);
        self.stats.active_count = active_count;
        self.stats.last_seen_count = last_seen_count;
        self.stats.offscreen_hidden_count = offscreen_hidden_count;
        markers
    }
}

#[inline]
fn is_in_viewport(x: f32, y: f32, w: u32, h: u32) -> bool {
    x >= -24.0 && y >= -24.0 && x <= (w as f32 + 24.0) && y <= (h as f32 + 24.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::{DetectionSource, MotionMethod};

    fn make_det(cx: f32, cy: f32, band: &str) -> Detection {
        Detection {
            x: cx - 36.0,
            y: cy - 30.0,
            w: 72.0,
            h: 60.0,
            cx,
            cy,
            color_band_idx: 0,
            color_band: band.to_string(),
            display_rgb: [255, 76, 98],
            peak_hue: 2.0,
            classification: None,
            confidence: 0.85,
            has_healthbar: true,
            dark_ratio: 0.4,
            warm_pixels: 320,
            source_tag: DetectionSource::HealthBar,
            patch_desc: vec![1.0 / (192.0f32).sqrt(); 192],
        }
    }

    fn identity_motion(ts: f64, kf: Option<u64>) -> MotionEstimate {
        MotionEstimate {
            frame_seq: (ts * 30.0) as u64,
            timestamp_sec: ts,
            current_keyframe_id: kf,
            ..Default::default()
        }
    }

    #[test]
    fn moving_unit_does_not_leave_ghost_trail() {
        let cfg = AppConfig::default();
        let mut tracker = MultiTargetTracker::new();

        for i in 0..6 {
            let ts = i as f64 * 0.1;
            let x = 800.0 + (i as f32) * 12.0;
            let markers = tracker.update(
                &[make_det(x, 600.0, "red_crimson")],
                &identity_motion(ts, Some(1)),
                None,
                2560,
                1440,
                &cfg,
            );
            assert!(
                markers.is_empty(),
                "Active moving unit should never spawn LastSeen"
            );
        }

        for i in 6..11 {
            let ts = i as f64 * 0.1;
            let markers =
                tracker.update(&[], &identity_motion(ts, Some(1)), None, 2560, 1440, &cfg);
            assert!(
                markers.is_empty(),
                "Fast moving unit under transient occlusion ({:.2}s) must not drop ghost trail",
                ts - 0.5
            );
        }

        let markers = tracker.update(
            &[make_det(935.0, 600.0, "red_crimson")],
            &identity_motion(1.1, Some(1)),
            None,
            2560,
            1440,
            &cfg,
        );
        assert!(markers.is_empty());
    }

    #[test]
    fn offscreen_pan_hides_and_keyframe_reloc_restores() {
        let cfg = AppConfig::default();
        let mut tracker = MultiTargetTracker::new();

        tracker.update(
            &[make_det(1200.0, 700.0, "orange_amber")],
            &identity_motion(0.0, Some(1)),
            None,
            2560,
            1440,
            &cfg,
        );
        tracker.update(
            &[make_det(1200.0, 700.0, "orange_amber")],
            &identity_motion(0.1, Some(1)),
            None,
            2560,
            1440,
            &cfg,
        );

        tracker.update(&[], &identity_motion(0.2, Some(1)), None, 2560, 1440, &cfg);
        let m_ls = tracker.update(&[], &identity_motion(0.6, Some(1)), None, 2560, 1440, &cfg);
        assert_eq!(m_ls.len(), 1);
        assert!((m_ls[0].x - 1200.0).abs() < 2.0);

        let m_lost = MotionEstimate {
            frame_seq: 10,
            timestamp_sec: 1.5,
            method: MotionMethod::Lost,
            lost: true,
            ..Default::default()
        };
        let hidden = tracker.update(&[], &m_lost, None, 2560, 1440, &cfg);
        assert!(
            hidden.is_empty(),
            "Offscreen / lost camera must hide marker"
        );
        assert_eq!(tracker.stats.offscreen_hidden_count, 1);

        let m_ret = MotionEstimate {
            frame_seq: 11,
            timestamp_sec: 2.2,
            method: MotionMethod::KeyframeReloc,
            lost: false,
            relocalized_keyframe_id: Some(1),
            reloc_homography: Some([[1.0, 0.0, -150.0], [0.0, 1.0, 80.0], [0.0, 0.0, 1.0]]),
            ..Default::default()
        };
        let restored = tracker.update(&[], &m_ret, None, 2560, 1440, &cfg);
        assert_eq!(
            restored.len(),
            1,
            "Relocalization must restore hidden LastSeen marker"
        );
        assert!((restored[0].x - 1050.0).abs() < 1.5);
        assert!((restored[0].y - 780.0).abs() < 1.5);
        assert!(restored[0].relocalized);
        assert_eq!(tracker.stats.total_relocalizations, 1);
    }

    #[test]
    fn ambiguous_twin_reassociation_is_conservatively_skipped() {
        let cfg = AppConfig::default();
        let mut tracker = MultiTargetTracker::new();

        let d1 = make_det(1000.0, 500.0, "red_crimson");
        let d2 = make_det(1020.0, 500.0, "red_crimson");
        tracker.update(
            &[d1.clone(), d2.clone()],
            &identity_motion(0.0, Some(1)),
            None,
            2560,
            1440,
            &cfg,
        );
        tracker.update(
            &[d1, d2],
            &identity_motion(0.1, Some(1)),
            None,
            2560,
            1440,
            &cfg,
        );

        tracker.update(&[], &identity_motion(0.2, Some(1)), None, 2560, 1440, &cfg);
        let m_ls = tracker.update(&[], &identity_motion(0.6, Some(1)), None, 2560, 1440, &cfg);
        assert_eq!(m_ls.len(), 2);

        let m_mid = tracker.update(
            &[make_det(1010.0, 500.0, "red_crimson")],
            &identity_motion(1.0, Some(1)),
            None,
            2560,
            1440,
            &cfg,
        );
        assert_eq!(
            m_mid.len(),
            2,
            "Ambiguous twin must conservatively preserve both LastSeen markers"
        );
        assert!(tracker.stats.total_conservative_skips >= 1);
    }

    #[test]
    fn minimap_recovery_uses_absolute_marker_anchor() {
        let mut tracker = MultiTargetTracker::new();
        let cfg = AppConfig::default();
        let mut mm = MinimapState {
            roi_px: [0, 0, 300, 300],
            frustum_bbox: Some([40, 50, 160, 150]),
            frustum_centroid: Some([100., 100.]),
            ..Default::default()
        };
        for time in [0., 0.1, 0.2, 0.65] {
            let ds = if time <= 0.1 {
                vec![make_det(1200., 700., "enemy_2")]
            } else {
                Vec::new()
            };
            tracker.update(
                &ds,
                &identity_motion(time, None),
                Some(&mm),
                2400,
                1400,
                &cfg,
            );
        }
        mm.frustum_centroid = Some([110., 100.]);
        mm.frustum_bbox = Some([50, 50, 170, 150]);
        for time in [0.8, 1.0] {
            let mut motion = identity_motion(time, None);
            motion.lost = true;
            let points = tracker.update(&[], &motion, Some(&mm), 2400, 1400, &cfg);
            assert_eq!(points.len(), 1);
            assert!((points[0].x - 1000.).abs() < 1.);
            assert!(points[0].relocalized);
        }
        mm.frustum_bbox = None;
        let mut motion = identity_motion(1.1, None);
        motion.lost = true;
        assert!(
            tracker
                .update(&[], &motion, Some(&mm), 2400, 1400, &cfg)
                .is_empty()
        );
    }
    #[test]
    fn invalid_minimap_extent_is_not_an_anchor() {
        let mm = MinimapState {
            roi_px: [0, 0, 200, 200],
            frustum_bbox: Some([50, 50, 51, 51]),
            frustum_centroid: Some([50., 50.]),
            ..Default::default()
        };
        assert!(frustum(&mm).is_none());
    }
}
