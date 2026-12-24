// 移植自 lastseen-rs/crates/vision/src/minimap.rs，来源与改动见扩展 NOTICE.md。
#![forbid(unsafe_code)]
use crate::common::{AppConfig, MinimapDot, MinimapMarker, MinimapState};
use crate::vision::gpu_cs::{PackedRoiPatch, unpack_is_frustum, unpack_minimap_band};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone)]
struct MinimapTrack {
    id: u64,
    cx: f32,
    cy: f32,
    color_band: String,
    display_rgb: [u8; 3],
    last_visible_ts: f64,
    active: bool,
}

/// Zero-drift auxiliary tracker on the static bottom-left minimap + green camera frustum tracker.
pub struct MinimapAuxTracker {
    tracks: HashMap<u64, MinimapTrack>,
    next_id: u64,
    prev_frustum: Option<[f32; 2]>,
}

impl Default for MinimapAuxTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl MinimapAuxTracker {
    pub fn new() -> Self {
        Self {
            tracks: HashMap::new(),
            next_id: 1,
            prev_frustum: None,
        }
    }

    pub fn clear_last_seen(&mut self) {
        self.tracks.retain(|_, t| t.active);
    }

    pub fn reset(&mut self) {
        self.tracks.clear();
        self.prev_frustum = None;
    }

    pub fn update_from_packed(
        &mut self,
        mm_patch: &PackedRoiPatch,
        full_height: u32,
        now: f64,
        cfg: &AppConfig,
    ) -> Option<MinimapState> {
        if !cfg.minimap.enabled || mm_patch.w < 48 || mm_patch.h < 48 {
            return None;
        }
        let rw = mm_patch.w as usize;
        let rh = mm_patch.h as usize;
        let scale = (full_height as f32 / 1440.0).max(0.5);
        let min_side = ((5.0 * scale).round() as usize).max(3);
        let max_side = ((13.0 * scale).round() as usize).max(7);
        let border_margin = ((3.0 * scale).round() as usize).max(2);

        let mut dots = Vec::new();
        let mut visited = vec![false; rw * rh];
        let mut queue = Vec::with_capacity(64);

        for (b_idx, band_cfg) in cfg.detector.warm_bands.iter().enumerate().take(6) {
            if !band_cfg.enabled {
                continue;
            }
            let target_bid = (b_idx + 1) as u8;
            visited.fill(false);

            for y in border_margin..(rh.saturating_sub(border_margin)) {
                for x in border_margin..(rw.saturating_sub(border_margin)) {
                    let idx = y * rw + x;
                    if visited[idx] || unpack_minimap_band(mm_patch.data[idx]) != target_bid {
                        continue;
                    }
                    visited[idx] = true;
                    queue.clear();
                    queue.push((x, y));
                    let mut head = 0usize;
                    let (mut min_x, mut max_x, mut min_y, mut max_y) = (x, x, y, y);
                    let mut sum_x = 0usize;
                    let mut sum_y = 0usize;
                    let mut area = 0usize;

                    while head < queue.len() {
                        let (cx, cy) = queue[head];
                        head += 1;
                        min_x = min_x.min(cx);
                        max_x = max_x.max(cx);
                        min_y = min_y.min(cy);
                        max_y = max_y.max(cy);
                        sum_x += cx;
                        sum_y += cy;
                        area += 1;

                        let ny0 = cy.saturating_sub(1);
                        let ny1 = (cy + 1).min(rh - 1);
                        let nx0 = cx.saturating_sub(1);
                        let nx1 = (cx + 1).min(rw - 1);
                        for ny in ny0..=ny1 {
                            for nx in nx0..=nx1 {
                                let nidx = ny * rw + nx;
                                if !visited[nidx]
                                    && unpack_minimap_band(mm_patch.data[nidx]) == target_bid
                                {
                                    visited[nidx] = true;
                                    queue.push((nx, ny));
                                }
                            }
                        }
                    }

                    if min_x <= border_margin
                        || min_y <= border_margin
                        || max_x + 1 >= rw - border_margin
                        || max_y + 1 >= rh - border_margin
                    {
                        continue;
                    }
                    let dw = max_x - min_x + 1;
                    let dh = max_y - min_y + 1;
                    if dw < min_side || dh < min_side || dw > max_side || dh > max_side {
                        continue;
                    }
                    let fill = area as f32 / (dw * dh).max(1) as f32;
                    let aspect = (dw as f32 / dh.max(1) as f32).max(dh as f32 / dw.max(1) as f32);
                    if fill >= 0.65 && aspect <= 1.38 {
                        dots.push(MinimapDot {
                            cx: mm_patch.x as f32 + sum_x as f32 / area as f32,
                            cy: mm_patch.y as f32 + sum_y as f32 / area as f32,
                            color_band: band_cfg.name.clone(),
                            area: area as u32,
                        });
                    }
                }
            }
        }

        // Associate dots to minimap tracks
        let gate = (12.0 * scale).max(6.0);
        let mut matched_tids = HashSet::new();
        for dot in &dots {
            let mut best_tid = None;
            let mut best_dist = gate;
            for (&tid, tr) in &self.tracks {
                if matched_tids.contains(&tid) || tr.color_band != dot.color_band {
                    continue;
                }
                let d = (dot.cx - tr.cx).hypot(dot.cy - tr.cy);
                if d < best_dist {
                    best_dist = d;
                    best_tid = Some(tid);
                }
            }
            if let Some(tid) = best_tid {
                if let Some(tr) = self.tracks.get_mut(&tid) {
                    tr.cx = dot.cx;
                    tr.cy = dot.cy;
                    tr.last_visible_ts = now;
                    tr.active = true;
                }
                matched_tids.insert(tid);
            } else {
                let tid = self.next_id;
                self.next_id += 1;
                let rgb = cfg
                    .detector
                    .warm_bands
                    .iter()
                    .find(|b| b.name == dot.color_band)
                    .map(|b| b.display_rgb)
                    .unwrap_or([255, 110, 82]);
                self.tracks.insert(
                    tid,
                    MinimapTrack {
                        id: tid,
                        cx: dot.cx,
                        cy: dot.cy,
                        color_band: dot.color_band.clone(),
                        display_rgb: rgb,
                        last_visible_ts: now,
                        active: true,
                    },
                );
                matched_tids.insert(tid);
            }
        }

        let ttl = cfg.minimap.ttl_sec.max(1.0);
        let mut expired = Vec::new();
        let mut last_seen_markers = Vec::new();
        for (&tid, tr) in &mut self.tracks {
            if !matched_tids.contains(&tid) {
                tr.active = false;
            }
            if !tr.active {
                let elapsed = (now - tr.last_visible_ts) as f32;
                if elapsed >= ttl {
                    expired.push(tid);
                } else {
                    let rem = (ttl - elapsed).max(0.0);
                    let ratio = (rem / ttl).clamp(0.0, 1.0);
                    let alpha = (0.25 + 0.75 * ratio).clamp(0.0, 1.0);
                    last_seen_markers.push(MinimapMarker {
                        id: tr.id,
                        cx: tr.cx,
                        cy: tr.cy,
                        color_band: tr.color_band.clone(),
                        display_rgb: tr.display_rgb,
                        remaining_sec: rem,
                        ttl_sec: ttl,
                        alpha,
                    });
                }
            }
        }
        for tid in expired {
            self.tracks.remove(&tid);
        }

        // Green frustum centroid & bbox
        let mut f_cent = None;
        let mut f_bbox = None;
        let mut fdx = 0.0f32;
        let mut fdy = 0.0f32;
        if cfg.minimap.enable_frustum_tracking {
            let mut sum_x = 0u64;
            let mut sum_y = 0u64;
            let mut cnt = 0usize;
            let (mut min_x, mut max_x, mut min_y, mut max_y) = (rw, 0usize, rh, 0usize);
            for y in 0..rh {
                let row = y * rw;
                for x in 0..rw {
                    if unpack_is_frustum(mm_patch.data[row + x]) {
                        sum_x += x as u64;
                        sum_y += y as u64;
                        cnt += 1;
                        min_x = min_x.min(x);
                        max_x = max_x.max(x);
                        min_y = min_y.min(y);
                        max_y = max_y.max(y);
                    }
                }
            }
            let min_frustum_px = ((45.0 * scale).round() as usize).max(25);
            if cnt >= min_frustum_px {
                let cx = mm_patch.x as f32 + sum_x as f32 / cnt as f32;
                let cy = mm_patch.y as f32 + sum_y as f32 / cnt as f32;
                f_cent = Some([cx, cy]);
                f_bbox = Some([
                    mm_patch.x as i32 + min_x as i32,
                    mm_patch.y as i32 + min_y as i32,
                    mm_patch.x as i32 + max_x as i32,
                    mm_patch.y as i32 + max_y as i32,
                ]);
                if let Some(prev) = self.prev_frustum {
                    fdx = cx - prev[0];
                    fdy = cy - prev[1];
                }
                self.prev_frustum = Some([cx, cy]);
            }
        }

        Some(MinimapState {
            roi_px: [
                mm_patch.x as i32,
                mm_patch.y as i32,
                (mm_patch.x + mm_patch.w) as i32,
                (mm_patch.y + mm_patch.h) as i32,
            ],
            active_dots: dots,
            last_seen_markers,
            frustum_centroid: f_cent,
            frustum_bbox: f_bbox,
            frustum_dx: fdx,
            frustum_dy: fdy,
        })
    }
}
