// 移植自 lastseen-rs/crates/vision/src/motion.rs，来源与改动见扩展 NOTICE.md。
#![forbid(unsafe_code)]
use crate::common::{AppConfig, MotionEstimate, MotionMethod, compose_homography, project_point};
use fast_image_resize::images::Image;
use fast_image_resize::{PixelType, ResizeAlg, ResizeOptions, Resizer};
use nalgebra::{DMatrix, Matrix3};
use rayon::prelude::*;
use rustfft::{FftPlanner, num_complex::Complex};
use std::collections::VecDeque;
use std::f32::consts::PI;

const FFT_W: usize = 256;
const FFT_H: usize = 128;
const BRIEF_PAIRS: usize = 256;

type PointPair = ((f64, f64), (f64, f64));
type HomographyMat = [[f64; 3]; 3];
type RansacResult = (HomographyMat, u32, f64);

#[derive(Clone)]
struct Keypoint {
    x: f32,
    y: f32,
    desc: [u64; 4],
}

#[derive(Clone)]
struct KeyframeRecord {
    id: u64,
    keypoints: Vec<Keypoint>,
    frustum_hint: Option<[f32; 2]>,
}

/// Deterministic 256-pair BRIEF sampling pattern inside a 19x19 patch (radius <= 9).
fn brief_pattern() -> [(i32, i32, i32, i32); BRIEF_PAIRS] {
    let mut pat = [(0i32, 0i32, 0i32, 0i32); BRIEF_PAIRS];
    let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next_coord = || -> i32 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        ((seed % 19) as i32) - 9
    };
    for p in &mut pat {
        let x1 = next_coord();
        let y1 = next_coord();
        let mut x2 = next_coord();
        let mut y2 = next_coord();
        if x1 == x2 && y1 == y2 {
            x2 = (x2 + 3).clamp(-9, 9);
            y2 = (y2 - 2).clamp(-9, 9);
        }
        *p = (x1, y1, x2, y2);
    }
    pat
}

/// Pure-Rust high-frequency camera motion estimator:
/// 1. 2D Phase Correlation via rustfft (survives fast camera whips up to +/-480 px/frame)
/// 2. 3-level Pyramidal Sparse Lucas-Kanade Optical Flow + forward-backward consistency
/// 3. RANSAC Homography/Similarity via nalgebra SVD (rejects explosions/moving units)
/// 4. FAST + Rotated BRIEF-256 Keyframe Relocalization (recovers markers after offscreen pan-away & return)
pub struct CameraMotionEstimator {
    prev_luma: Option<Vec<u8>>,
    prev_pyr: Vec<(usize, usize, Vec<u8>)>,
    prev_fft_conj: Option<Vec<Complex<f32>>>,
    luma_w: usize,
    luma_h: usize,
    hann_window: Vec<f32>,
    fft_planner: FftPlanner<f32>,
    resizer: Resizer,
    brief_pat: [(i32, i32, i32, i32); BRIEF_PAIRS],
    keyframes: VecDeque<KeyframeRecord>,
    next_kf_id: u64,
    last_kf_ts: f64,
    accum_shift_since_kf: f32,
    current_kf_id: Option<u64>,
    frame_seq: u64,
    consecutive_lost: u32,
}

impl Default for CameraMotionEstimator {
    fn default() -> Self {
        Self::new()
    }
}

impl CameraMotionEstimator {
    pub fn new() -> Self {
        let mut hann = vec![0.0f32; FFT_W * FFT_H];
        for y in 0..FFT_H {
            let wy = 0.5 * (1.0 - (2.0 * PI * y as f32 / (FFT_H - 1) as f32).cos());
            for x in 0..FFT_W {
                let wx = 0.5 * (1.0 - (2.0 * PI * x as f32 / (FFT_W - 1) as f32).cos());
                hann[y * FFT_W + x] = wx * wy;
            }
        }
        Self {
            prev_luma: None,
            prev_pyr: Vec::new(),
            prev_fft_conj: None,
            luma_w: 0,
            luma_h: 0,
            hann_window: hann,
            fft_planner: FftPlanner::new(),
            resizer: Resizer::new(),
            brief_pat: brief_pattern(),
            keyframes: VecDeque::new(),
            next_kf_id: 1,
            last_kf_ts: -100.0,
            accum_shift_since_kf: 0.0,
            current_kf_id: None,
            frame_seq: 0,
            consecutive_lost: 0,
        }
    }

    pub fn reset(&mut self) {
        self.prev_luma = None;
        self.prev_pyr.clear();
        self.prev_fft_conj = None;
        self.keyframes.clear();
        self.current_kf_id = None;
        self.accum_shift_since_kf = 0.0;
        self.consecutive_lost = 0;
        self.last_kf_ts = -100.0;
    }

    #[allow(dead_code)]
    pub fn current_keyframe_id(&self) -> Option<u64> {
        self.current_kf_id
    }

    /// Downscale RGBA8 image to luma_w x luma_h grayscale using SIMD fast_image_resize (for offline CPU eval).
    pub fn rgba_to_luma_downscaled(
        &mut self,
        rgba: &[u8],
        src_w: u32,
        src_h: u32,
        dst_w: u32,
        dst_h: u32,
    ) -> Vec<u8> {
        let mut gray = vec![0u8; (src_w * src_h) as usize];
        for (px, dst) in rgba.as_chunks::<4>().0.iter().zip(gray.iter_mut()) {
            let y = (0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32).round();
            *dst = y.clamp(0.0, 255.0) as u8;
        }
        if src_w == dst_w && src_h == dst_h {
            return gray;
        }
        let src_img = Image::from_vec_u8(src_w, src_h, gray, PixelType::U8).unwrap();
        let mut dst_img = Image::new(dst_w, dst_h, PixelType::U8);
        let opts = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(
            fast_image_resize::FilterType::Bilinear,
        ));
        let _ = self.resizer.resize(&src_img, &mut dst_img, Some(&opts));
        dst_img.into_vec()
    }

    /// Estimate full-resolution camera homography from 640x360 luma frame.
    #[allow(clippy::too_many_arguments)]
    pub fn estimate(
        &mut self,
        luma: &[u8],
        luma_w: usize,
        luma_h: usize,
        full_w: u32,
        full_h: u32,
        timestamp_sec: f64,
        cfg: &AppConfig,
        frustum_hint: Option<[f32; 2]>,
        extra_exclusion_norm: &[[f32; 4]],
    ) -> MotionEstimate {
        self.frame_seq += 1;
        let seq = self.frame_seq;

        if !cfg.motion.enabled || luma_w < 64 || luma_h < 36 || luma.len() < luma_w * luma_h {
            return MotionEstimate {
                frame_seq: seq,
                timestamp_sec,
                ..Default::default()
            };
        }

        let sx = full_w as f64 / luma_w as f64;
        let sy = full_h as f64 / luma_h as f64;

        // Build allowed-feature mask on luma_w x luma_h (excludes HUD + any DXGI overlay dirty rects)
        let allow_mask = build_luma_allow_mask(luma_w, luma_h, cfg, extra_exclusion_norm);
        let (curr_pyr, curr_fft) = rayon::join(
            || build_pyramid(luma, luma_w, luma_h, 3),
            || self.compute_phase_fft(luma, luma_w, luma_h, &allow_mask),
        );

        if self.prev_luma.is_none() || self.luma_w != luma_w || self.luma_h != luma_h {
            self.luma_w = luma_w;
            self.luma_h = luma_h;
            self.prev_luma = Some(luma.to_vec());
            self.prev_pyr = curr_pyr;
            self.prev_fft_conj = Some(curr_fft);
            let kf_id = self.push_keyframe(
                luma,
                luma_w,
                luma_h,
                &allow_mask,
                timestamp_sec,
                cfg,
                frustum_hint,
            );
            self.current_kf_id = Some(kf_id);
            return MotionEstimate {
                frame_seq: seq,
                timestamp_sec,
                current_keyframe_id: Some(kf_id),
                ..Default::default()
            };
        }

        // Check for blank / near-constant frame (loading screen / fade to black)
        let luma_std = compute_luma_std(luma, &allow_mask);
        if luma_std < 4.5 {
            self.consecutive_lost += 1;
            self.prev_luma = Some(luma.to_vec());
            self.prev_pyr = curr_pyr;
            self.prev_fft_conj = Some(curr_fft);
            return MotionEstimate {
                frame_seq: seq,
                timestamp_sec,
                confidence: 0.0,
                method: MotionMethod::Lost,
                lost: true,
                current_keyframe_id: self.current_kf_id,
                ..Default::default()
            };
        }

        // 1. 2D Phase Correlation for fast pan / whip prior
        let (dx_fft_small, dy_fft_small, psr) = phase_correlate(
            &mut self.fft_planner,
            self.prev_fft_conj.as_ref().unwrap(),
            &curr_fft,
            luma_w,
            luma_h,
        );

        let prior = if psr >= 5.2 && dx_fft_small.hypot(dy_fft_small) < (luma_w as f32 * 0.48) {
            (dx_fft_small, dy_fft_small)
        } else {
            (0.0, 0.0)
        };

        // 2. Multi-scale Pyramidal Sparse Lucas-Kanade Optical Flow seeded with phase prior
        let prev_luma = self.prev_luma.as_ref().unwrap();
        let corners = detect_grid_corners(
            prev_luma,
            luma_w,
            luma_h,
            &allow_mask,
            cfg.motion.lk_max_corners,
        );
        let matches = track_lk_pyramid(&self.prev_pyr, &curr_pyr, &corners, prior);

        // 3. RANSAC Homography (or similarity fallback)
        let mut best_h_small: Option<RansacResult> = None;
        if matches.len() >= 6 {
            best_h_small = ransac_homography(
                &matches,
                cfg.motion.ransac_reproj_thresh,
                cfg.motion.max_reproj_error_px,
                cfg.motion.max_det_change_ratio,
                cfg.motion.lk_min_inliers,
            );
        }

        let mut method = MotionMethod::Lost;
        let mut h_full = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let mut dx_px = 0.0f32;
        let mut dy_px = 0.0f32;
        let mut scale_est = 1.0f32;
        let mut inliers = 0u32;
        let mut confidence = 0.0f32;
        let recovering = self.consecutive_lost > 0;
        let mut lost = false;

        if let Some((h_s, inl, mean_err)) = best_h_small {
            h_full = scale_homography(&h_s, sx, sy);
            let center_before = (full_w as f64 * 0.5, full_h as f64 * 0.5);
            if let Some((nx, ny)) = project_point(&h_full, center_before.0, center_before.1) {
                dx_px = (nx - center_before.0) as f32;
                dy_px = (ny - center_before.1) as f32;
            }
            let det = (h_s[0][0] * h_s[1][1] - h_s[0][1] * h_s[1][0]).abs();
            scale_est = det.sqrt() as f32;
            inliers = inl;
            confidence = ((inl as f32 / 48.0).min(1.0) * (1.0 - (mean_err as f32 / 6.0).min(0.6)))
                .clamp(0.2, 1.0);
            method = MotionMethod::PhasePlusLkRansac;
            self.consecutive_lost = 0;
        } else if psr >= 7.5 && dx_fft_small.hypot(dy_fft_small) < (luma_w as f32 * 0.45) {
            // Pure phase correlation fallback on ultra-fast camera whip where LK corners moved out of window
            dx_px = dx_fft_small * sx as f32;
            dy_px = dy_fft_small * sy as f32;
            h_full = [
                [1.0, 0.0, dx_px as f64],
                [0.0, 1.0, dy_px as f64],
                [0.0, 0.0, 1.0],
            ];
            confidence = ((psr - 6.0) / 14.0).clamp(0.35, 0.82);
            method = MotionMethod::PhaseOnly;
            self.consecutive_lost = 0;
        } else {
            lost = true;
            self.consecutive_lost += 1;
        }

        // 4. Keyframe Relocalization (triggered when lost, after large pan, or periodically to heal drift & restore offscreen markers)
        let shift_mag = dx_px.hypot(dy_px);
        self.accum_shift_since_kf += shift_mag;

        let mut reloc_kf_id = None;
        let mut reloc_h_full = None;
        let should_try_reloc =
            lost || recovering || shift_mag > 80.0 || self.frame_seq.is_multiple_of(15);

        if should_try_reloc && !self.keyframes.is_empty() {
            let curr_kps =
                extract_fast_brief(luma, luma_w, luma_h, &allow_mask, &self.brief_pat, 380);
            if curr_kps.len() >= 18
                && let Some((kf_id, h_kf_small, kf_inl)) = self.try_relocalize(
                    &curr_kps,
                    cfg.motion.keyframe_reloc_min_inliers,
                    cfg.motion.ransac_reproj_thresh * 1.15,
                    cfg.motion.max_det_change_ratio,
                    frustum_hint,
                )
            {
                let hf = scale_homography(&h_kf_small, sx, sy);
                reloc_kf_id = Some(kf_id);
                reloc_h_full = Some(hf);
                if lost {
                    lost = false;
                    self.consecutive_lost = 0;
                    method = MotionMethod::KeyframeReloc;
                    confidence = (kf_inl as f32 / 40.0).clamp(0.45, 0.95);
                    inliers = kf_inl;
                }
            }
        }

        // Record new keyframe when view has shifted meaningfully and frame is reliable
        if !lost
            && reloc_kf_id.is_none()
            && ((timestamp_sec - self.last_kf_ts) >= cfg.motion.keyframe_min_interval_sec
                || self.accum_shift_since_kf >= cfg.motion.keyframe_min_shift_px)
        {
            let kf_id = self.push_keyframe(
                luma,
                luma_w,
                luma_h,
                &allow_mask,
                timestamp_sec,
                cfg,
                frustum_hint,
            );
            self.current_kf_id = Some(kf_id);
            self.accum_shift_since_kf = 0.0;
        }

        self.prev_luma = Some(luma.to_vec());
        self.prev_pyr = curr_pyr;
        self.prev_fft_conj = Some(curr_fft);

        MotionEstimate {
            frame_seq: seq,
            timestamp_sec,
            homography: h_full,
            dx_px,
            dy_px,
            scale: scale_est,
            confidence,
            inliers,
            phase_psr: psr,
            method,
            lost,
            relocalized_keyframe_id: reloc_kf_id,
            reloc_homography: reloc_h_full,
            current_keyframe_id: self.current_kf_id,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_keyframe(
        &mut self,
        luma: &[u8],
        w: usize,
        h: usize,
        allow_mask: &[bool],
        ts: f64,
        cfg: &AppConfig,
        frustum_hint: Option<[f32; 2]>,
    ) -> u64 {
        let kps = extract_fast_brief(luma, w, h, allow_mask, &self.brief_pat, 380);
        let id = self.next_kf_id;
        self.next_kf_id += 1;
        self.last_kf_ts = ts;
        if self.keyframes.len() >= cfg.motion.keyframe_buffer_size.max(4) {
            self.keyframes.pop_front();
        }
        self.keyframes.push_back(KeyframeRecord {
            id,
            keypoints: kps,
            frustum_hint,
        });
        id
    }

    fn try_relocalize(
        &self,
        curr_kps: &[Keypoint],
        min_inliers: u32,
        ransac_thresh: f64,
        max_det_ratio: f64,
        frustum_hint: Option<[f32; 2]>,
    ) -> Option<(u64, [[f64; 3]; 3], u32)> {
        // Prioritize keyframes whose minimap frustum centroid is close to current frustum (if available)
        let mut order: Vec<(usize, f32)> = self
            .keyframes
            .iter()
            .enumerate()
            .map(|(idx, kf)| {
                let dist = match (frustum_hint, kf.frustum_hint) {
                    (Some(a), Some(b)) => (a[0] - b[0]).hypot(a[1] - b[1]),
                    _ => idx as f32 * 0.01,
                };
                (idx, dist)
            })
            .collect();
        order.sort_by(|a, b| a.1.total_cmp(&b.1));

        let mut best: Option<(u64, [[f64; 3]; 3], u32)> = None;
        for (idx, _) in order.into_iter().take(8) {
            let kf = &self.keyframes[idx];
            if kf.keypoints.len() < 16 {
                continue;
            }
            let pairs = match_brief_hamming(&kf.keypoints, curr_kps, 58, 0.80);
            if pairs.len() < min_inliers as usize {
                continue;
            }
            if let Some((h, inl, _err)) = ransac_homography(
                &pairs,
                ransac_thresh,
                ransac_thresh * 1.25,
                max_det_ratio,
                min_inliers,
            ) && best.as_ref().is_none_or(|b| inl > b.2)
            {
                best = Some((kf.id, h, inl));
                if inl >= min_inliers + 24 {
                    break;
                }
            }
        }
        best
    }

    fn compute_phase_fft(
        &mut self,
        luma: &[u8],
        w: usize,
        h: usize,
        allow_mask: &[bool],
    ) -> Vec<Complex<f32>> {
        // Downsample luma to FFT_W x FFT_H while masking out HUD regions to mean
        let mut buf = vec![0.0f32; FFT_W * FFT_H];
        let mut sum = 0.0f64;
        let mut cnt = 0u64;
        for y in 0..FFT_H {
            let sy = (y * h) / FFT_H;
            for x in 0..FFT_W {
                let sx = (x * w) / FFT_W;
                let idx = sy * w + sx;
                if allow_mask[idx] {
                    let v = luma[idx] as f32;
                    buf[y * FFT_W + x] = v;
                    sum += v as f64;
                    cnt += 1;
                } else {
                    buf[y * FFT_W + x] = -1.0;
                }
            }
        }
        let mean = if cnt > 0 {
            (sum / cnt as f64) as f32
        } else {
            0.0
        };
        let mut cbuf = vec![Complex::new(0.0f32, 0.0f32); FFT_W * FFT_H];
        for i in 0..(FFT_W * FFT_H) {
            let v = if buf[i] < 0.0 { 0.0 } else { buf[i] - mean };
            cbuf[i] = Complex::new(v * self.hann_window[i], 0.0);
        }
        fft2d(&mut self.fft_planner, &mut cbuf, FFT_W, FFT_H, false);
        cbuf
    }
}

fn phase_correlate(
    planner: &mut FftPlanner<f32>,
    prev_fft: &[Complex<f32>],
    curr_fft: &[Complex<f32>],
    luma_w: usize,
    luma_h: usize,
) -> (f32, f32, f32) {
    let mut cps = vec![Complex::new(0.0f32, 0.0f32); FFT_W * FFT_H];
    for i in 0..(FFT_W * FFT_H) {
        let prod = curr_fft[i] * prev_fft[i].conj();
        let mag = prod.norm();
        if mag > 1e-6 {
            cps[i] = prod / mag;
        }
    }
    fft2d(planner, &mut cps, FFT_W, FFT_H, true);

    let inv_n = 1.0 / (FFT_W * FFT_H) as f32;
    let mut peak_val = f32::NEG_INFINITY;
    let mut peak_x = 0usize;
    let mut peak_y = 0usize;
    let mut sum = 0.0f64;
    let mut sum_sq = 0.0f64;

    for y in 0..FFT_H {
        for x in 0..FFT_W {
            let val = cps[y * FFT_W + x].re * inv_n;
            sum += val as f64;
            sum_sq += (val as f64) * (val as f64);
            if val > peak_val {
                peak_val = val;
                peak_x = x;
                peak_y = y;
            }
        }
    }
    let n = (FFT_W * FFT_H) as f64;
    let mean = sum / n;
    let var = (sum_sq / n - mean * mean).max(1e-12);
    let psr = ((peak_val as f64 - mean) / var.sqrt()) as f32;

    // Parabolic sub-pixel peak refinement
    let sample = |xx: isize, yy: isize| -> f32 {
        let rx = xx.rem_euclid(FFT_W as isize) as usize;
        let ry = yy.rem_euclid(FFT_H as isize) as usize;
        cps[ry * FFT_W + rx].re * inv_n
    };
    let xm = sample(peak_x as isize - 1, peak_y as isize);
    let xp = sample(peak_x as isize + 1, peak_y as isize);
    let ym = sample(peak_x as isize, peak_y as isize - 1);
    let yp = sample(peak_x as isize, peak_y as isize + 1);
    let denom_x = 2.0 * (xm - 2.0 * peak_val + xp);
    let denom_y = 2.0 * (ym - 2.0 * peak_val + yp);
    let sub_x = if denom_x.abs() > 1e-9 {
        ((xm - xp) / denom_x).clamp(-0.5, 0.5)
    } else {
        0.0
    };
    let sub_y = if denom_y.abs() > 1e-9 {
        ((ym - yp) / denom_y).clamp(-0.5, 0.5)
    } else {
        0.0
    };

    let mut shift_x = peak_x as f32 + sub_x;
    let mut shift_y = peak_y as f32 + sub_y;
    if shift_x > (FFT_W as f32) * 0.5 {
        shift_x -= FFT_W as f32;
    }
    if shift_y > (FFT_H as f32) * 0.5 {
        shift_y -= FFT_H as f32;
    }

    let dx_luma = shift_x * (luma_w as f32 / FFT_W as f32);
    let dy_luma = shift_y * (luma_h as f32 / FFT_H as f32);
    (dx_luma, dy_luma, psr)
}

fn fft2d(
    planner: &mut FftPlanner<f32>,
    data: &mut [Complex<f32>],
    w: usize,
    h: usize,
    inverse: bool,
) {
    let row_fft = if inverse {
        planner.plan_fft_inverse(w)
    } else {
        planner.plan_fft_forward(w)
    };
    let col_fft = if inverse {
        planner.plan_fft_inverse(h)
    } else {
        planner.plan_fft_forward(h)
    };

    for y in 0..h {
        row_fft.process(&mut data[y * w..(y + 1) * w]);
    }
    let mut col = vec![Complex::new(0.0f32, 0.0f32); h];
    for x in 0..w {
        for y in 0..h {
            col[y] = data[y * w + x];
        }
        col_fft.process(&mut col);
        for y in 0..h {
            data[y * w + x] = col[y];
        }
    }
}

fn build_luma_allow_mask(
    w: usize,
    h: usize,
    cfg: &AppConfig,
    extra_norm: &[[f32; 4]],
) -> Vec<bool> {
    let mut mask = vec![true; w * h];
    let mut block = |rect: [f32; 4]| {
        let x1 = (rect[0] * w as f32).floor().clamp(0.0, w as f32) as usize;
        let y1 = (rect[1] * h as f32).floor().clamp(0.0, h as f32) as usize;
        let x2 = (rect[2] * w as f32).ceil().clamp(0.0, w as f32) as usize;
        let y2 = (rect[3] * h as f32).ceil().clamp(0.0, h as f32) as usize;
        for y in y1..y2 {
            let row = y * w;
            for x in x1..x2 {
                mask[row + x] = false;
            }
        }
    };
    // Always exclude top scoreboard strip for camera motion estimation
    block([0.0, 0.0, 1.0, 0.105]);
    for ez in &cfg.detector.hud_exclusions_norm {
        if ez.enabled {
            block(ez.rect);
        }
    }
    // 特征窗口跨越遮罩边界时会把填黑边缘当作运动，向四周再扩 8 个亮度像素。
    let dx = 8.0 / w as f32;
    let dy = 8.0 / h as f32;
    for &[l, t, r, b] in extra_norm {
        block([l - dx, t - dy, r + dx, b + dy]);
    }
    mask
}

fn compute_luma_std(luma: &[u8], allow: &[bool]) -> f32 {
    let mut sum = 0.0f64;
    let mut sq = 0.0f64;
    let mut cnt = 0u64;
    for (&v, &ok) in luma.iter().zip(allow.iter()).step_by(4) {
        if ok {
            let f = v as f64;
            sum += f;
            sq += f * f;
            cnt += 1;
        }
    }
    if cnt < 16 {
        return 0.0;
    }
    let m = sum / cnt as f64;
    ((sq / cnt as f64 - m * m).max(0.0)).sqrt() as f32
}

fn build_pyramid(luma: &[u8], w: usize, h: usize, levels: usize) -> Vec<(usize, usize, Vec<u8>)> {
    let mut pyr = Vec::with_capacity(levels);
    pyr.push((w, h, luma.to_vec()));
    for _ in 1..levels {
        let (pw, ph, ref prev) = *pyr.last().unwrap();
        let nw = (pw / 2).max(16);
        let nh = (ph / 2).max(16);
        let mut next = vec![0u8; nw * nh];
        for y in 0..nh {
            let sy = (y * 2).min(ph - 2);
            for x in 0..nw {
                let sx = (x * 2).min(pw - 2);
                let s = prev[sy * pw + sx] as u32
                    + prev[sy * pw + sx + 1] as u32
                    + prev[(sy + 1) * pw + sx] as u32
                    + prev[(sy + 1) * pw + sx + 1] as u32;
                next[y * nw + x] = ((s + 2) >> 2) as u8;
            }
        }
        pyr.push((nw, nh, next));
    }
    pyr
}

fn detect_grid_corners(
    luma: &[u8],
    w: usize,
    h: usize,
    allow: &[bool],
    max_corners: usize,
) -> Vec<(f32, f32)> {
    let gx = 20usize;
    let gy = 12usize;
    let cw = (w / gx).max(8);
    let ch = (h / gy).max(8);
    let mut cands: Vec<(f32, f32, f32)> = (0..gy)
        .into_par_iter()
        .flat_map_iter(|by| {
            let y0 = (by * ch).max(6);
            let y1 = ((by + 1) * ch).min(h.saturating_sub(6));
            let mut row = Vec::with_capacity(gx);
            for bx in 0..gx {
                let x0 = (bx * cw).max(6);
                let x1 = ((bx + 1) * cw).min(w.saturating_sub(6));
                let mut best_score = 450.0f32;
                let mut best_pt = None;

                for y in (y0..y1).step_by(2) {
                    for x in (x0..x1).step_by(2) {
                        if !allow[y * w + x] {
                            continue;
                        }
                        // 3x3 structure tensor Shi-Tomasi min eigenvalue
                        let mut ixx = 0.0f32;
                        let mut iyy = 0.0f32;
                        let mut ixy = 0.0f32;
                        for dy in -1isize..=1 {
                            let yy = (y as isize + dy) as usize;
                            for dx in -1isize..=1 {
                                let xx = (x as isize + dx) as usize;
                                let gx_v =
                                    luma[yy * w + xx + 1] as f32 - luma[yy * w + xx - 1] as f32;
                                let gy_v =
                                    luma[(yy + 1) * w + xx] as f32 - luma[(yy - 1) * w + xx] as f32;
                                ixx += gx_v * gx_v;
                                iyy += gy_v * gy_v;
                                ixy += gx_v * gy_v;
                            }
                        }
                        let tr = ixx + iyy;
                        let disc = ((ixx - iyy) * (ixx - iyy) + 4.0 * ixy * ixy).sqrt();
                        let min_eig = 0.5 * (tr - disc);
                        if min_eig > best_score {
                            best_score = min_eig;
                            best_pt = Some((x as f32, y as f32));
                        }
                    }
                }
                if let Some((px, py)) = best_pt {
                    row.push((px, py, best_score));
                }
            }
            row
        })
        .collect();

    cands.sort_by(|a, b| b.2.total_cmp(&a.2));
    cands.truncate(max_corners);
    cands.into_iter().map(|(x, y, _)| (x, y)).collect()
}

#[inline]
fn sample_bilinear(img: &[u8], w: usize, h: usize, x: f32, y: f32) -> f32 {
    let x0 = x.floor() as isize;
    let y0 = y.floor() as isize;
    if x0 < 0 || y0 < 0 || x0 + 1 >= w as isize || y0 + 1 >= h as isize {
        return 0.0;
    }
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;
    let ux = x0 as usize;
    let uy = y0 as usize;
    let i00 = img[uy * w + ux] as f32;
    let i10 = img[uy * w + ux + 1] as f32;
    let i01 = img[(uy + 1) * w + ux] as f32;
    let i11 = img[(uy + 1) * w + ux + 1] as f32;
    let top = i00 + (i10 - i00) * fx;
    let bot = i01 + (i11 - i01) * fx;
    top + (bot - top) * fy
}

fn lk_track_single(
    prev_pyr: &[(usize, usize, Vec<u8>)],
    curr_pyr: &[(usize, usize, Vec<u8>)],
    px: f32,
    py: f32,
    init_dx: f32,
    init_dy: f32,
) -> Option<(f32, f32)> {
    let levels = prev_pyr.len();
    let mut gx = init_dx / (1 << (levels - 1)) as f32;
    let mut gy = init_dy / (1 << (levels - 1)) as f32;

    for lvl in (0..levels).rev() {
        let (w, h, ref i0) = prev_pyr[lvl];
        let (_, _, ref i1) = curr_pyr[lvl];
        let scale = 1.0 / (1 << lvl) as f32;
        let sx = px * scale;
        let sy = py * scale;

        let win = 4isize;
        if sx < (win + 2) as f32
            || sy < (win + 2) as f32
            || sx >= (w as isize - win - 2) as f32
            || sy >= (h as isize - win - 2) as f32
        {
            return None;
        }

        // Precompute template & spatial gradients on I0
        let mut gxx = 0.0f32;
        let mut gyy = 0.0f32;
        let mut gxy = 0.0f32;
        let mut tpl = [0.0f32; 81];
        let mut tgx = [0.0f32; 81];
        let mut tgy = [0.0f32; 81];
        let mut k = 0usize;
        for dy in -win..=win {
            for dx in -win..=win {
                let x = sx + dx as f32;
                let y = sy + dy as f32;
                let val = sample_bilinear(i0, w, h, x, y);
                let ix = 0.5
                    * (sample_bilinear(i0, w, h, x + 1.0, y)
                        - sample_bilinear(i0, w, h, x - 1.0, y));
                let iy = 0.5
                    * (sample_bilinear(i0, w, h, x, y + 1.0)
                        - sample_bilinear(i0, w, h, x, y - 1.0));
                tpl[k] = val;
                tgx[k] = ix;
                tgy[k] = iy;
                gxx += ix * ix;
                gyy += iy * iy;
                gxy += ix * iy;
                k += 1;
            }
        }
        let det = gxx * gyy - gxy * gxy;
        if det < 200.0 {
            return None;
        }
        let inv_det = 1.0 / det;

        let mut vx = 0.0f32;
        let mut vy = 0.0f32;
        for _iter in 0..6 {
            let cx = sx + gx + vx;
            let cy = sy + gy + vy;
            if cx < (win + 1) as f32
                || cy < (win + 1) as f32
                || cx >= (w as isize - win - 1) as f32
                || cy >= (h as isize - win - 1) as f32
            {
                return None;
            }
            let mut bx = 0.0f32;
            let mut by = 0.0f32;
            let mut k = 0usize;
            for dy in -win..=win {
                for dx in -win..=win {
                    let i1v = sample_bilinear(i1, w, h, cx + dx as f32, cy + dy as f32);
                    let diff = tpl[k] - i1v;
                    bx += diff * tgx[k];
                    by += diff * tgy[k];
                    k += 1;
                }
            }
            let step_x = (gyy * bx - gxy * by) * inv_det;
            let step_y = (-gxy * bx + gxx * by) * inv_det;
            vx += step_x;
            vy += step_y;
            if step_x * step_x + step_y * step_y < 0.0025 {
                break;
            }
        }

        gx += vx;
        gy += vy;
        if lvl > 0 {
            gx *= 2.0;
            gy *= 2.0;
        }
    }

    let nx = px + gx;
    let ny = py + gy;
    let (w0, h0, _) = prev_pyr[0];
    if nx < 4.0 || ny < 4.0 || nx >= (w0 - 4) as f32 || ny >= (h0 - 4) as f32 {
        return None;
    }
    Some((nx, ny))
}

fn track_lk_pyramid(
    prev_pyr: &[(usize, usize, Vec<u8>)],
    curr_pyr: &[(usize, usize, Vec<u8>)],
    corners: &[(f32, f32)],
    prior: (f32, f32),
) -> Vec<PointPair> {
    corners
        .par_iter()
        .filter_map(|&(px, py)| {
            let (nx, ny) = lk_track_single(prev_pyr, curr_pyr, px, py, prior.0, prior.1)?;
            // Forward-backward check eliminates drifting/occluded/explosion points
            let (bx, by) = lk_track_single(curr_pyr, prev_pyr, nx, ny, px - nx, py - ny)?;
            let fb_err = (bx - px).hypot(by - py);
            (fb_err <= 2.2).then_some(((px as f64, py as f64), (nx as f64, ny as f64)))
        })
        .collect()
}

/// FAST-9 corner detector + orientation-aligned 256-bit BRIEF descriptor.
fn extract_fast_brief(
    luma: &[u8],
    w: usize,
    h: usize,
    allow: &[bool],
    pat: &[(i32, i32, i32, i32); BRIEF_PAIRS],
    max_kps: usize,
) -> Vec<Keypoint> {
    const RING: [(isize, isize); 16] = [
        (0, -3),
        (1, -3),
        (2, -2),
        (3, -1),
        (3, 0),
        (3, 1),
        (2, 2),
        (1, 3),
        (0, 3),
        (-1, 3),
        (-2, 2),
        (-3, 1),
        (-3, 0),
        (-3, -1),
        (-2, -2),
        (-1, -3),
    ];

    let margin = 12usize;
    let thresh = 16i32;
    let mut raw: Vec<(usize, usize, f32)> = Vec::with_capacity(1024);

    for y in (margin..(h.saturating_sub(margin))).step_by(2) {
        for x in (margin..(w.saturating_sub(margin))).step_by(2) {
            if !allow[y * w + x] {
                continue;
            }
            let c = luma[y * w + x] as i32;
            let p0 = luma[(y - 3) * w + x] as i32;
            let p8 = luma[(y + 3) * w + x] as i32;
            let p4 = luma[y * w + x + 3] as i32;
            let p12 = luma[y * w + x - 3] as i32;
            let hi_card = i32::from(p0 > c + thresh)
                + i32::from(p4 > c + thresh)
                + i32::from(p8 > c + thresh)
                + i32::from(p12 > c + thresh);
            let lo_card = i32::from(p0 < c - thresh)
                + i32::from(p4 < c - thresh)
                + i32::from(p8 < c - thresh)
                + i32::from(p12 < c - thresh);
            if hi_card < 3 && lo_card < 3 {
                continue;
            }

            let mut vals = [0i32; 16];
            for (i, &(dx, dy)) in RING.iter().enumerate() {
                let yy = (y as isize + dy) as usize;
                let xx = (x as isize + dx) as usize;
                vals[i] = luma[yy * w + xx] as i32 - c;
            }
            let mut max_hi = 0;
            let mut cur_hi = 0;
            let mut max_lo = 0;
            let mut cur_lo = 0;
            let mut sad = 0i32;
            for k in 0..32 {
                let d = vals[k & 15];
                if k < 16 {
                    sad += d.abs();
                }
                if d > thresh {
                    cur_hi += 1;
                    max_hi = max_hi.max(cur_hi);
                } else {
                    cur_hi = 0;
                }
                if d < -thresh {
                    cur_lo += 1;
                    max_lo = max_lo.max(cur_lo);
                } else {
                    cur_lo = 0;
                }
            }
            if max_hi >= 9 || max_lo >= 9 {
                raw.push((x, y, sad as f32));
            }
        }
    }

    raw.sort_by(|a, b| b.2.total_cmp(&a.2));
    // Spatial NMS (radius 6px) so keypoints spread across the whole map
    let mut kept = Vec::with_capacity(max_kps);
    for (x, y, _) in raw {
        if kept.len() >= max_kps {
            break;
        }
        let too_close = kept
            .iter()
            .any(|kp: &Keypoint| (kp.x - x as f32).abs() < 6.0 && (kp.y - y as f32).abs() < 6.0);
        if too_close {
            continue;
        }

        // Intensity centroid orientation
        let mut m10 = 0.0f32;
        let mut m01 = 0.0f32;
        for dy in -5isize..=5 {
            let yy = (y as isize + dy) as usize;
            for dx in -5isize..=5 {
                let xx = (x as isize + dx) as usize;
                let v = luma[yy * w + xx] as f32;
                m10 += dx as f32 * v;
                m01 += dy as f32 * v;
            }
        }
        let angle = m01.atan2(m10);
        let cos_a = angle.cos();
        let sin_a = angle.sin();

        let mut desc = [0u64; 4];
        for (bit_idx, &(x1, y1, x2, y2)) in pat.iter().enumerate() {
            let rx1 = (x as f32 + x1 as f32 * cos_a - y1 as f32 * sin_a).round() as usize;
            let ry1 = (y as f32 + x1 as f32 * sin_a + y1 as f32 * cos_a).round() as usize;
            let rx2 = (x as f32 + x2 as f32 * cos_a - y2 as f32 * sin_a).round() as usize;
            let ry2 = (y as f32 + x2 as f32 * sin_a + y2 as f32 * cos_a).round() as usize;
            if rx1 < w && ry1 < h && rx2 < w && ry2 < h && luma[ry1 * w + rx1] < luma[ry2 * w + rx2]
            {
                desc[bit_idx / 64] |= 1u64 << (bit_idx % 64);
            }
        }

        kept.push(Keypoint {
            x: x as f32,
            y: y as f32,
            desc,
        });
    }

    kept
}

#[inline]
fn hamming256(a: &[u64; 4], b: &[u64; 4]) -> u32 {
    (a[0] ^ b[0]).count_ones()
        + (a[1] ^ b[1]).count_ones()
        + (a[2] ^ b[2]).count_ones()
        + (a[3] ^ b[3]).count_ones()
}

fn match_brief_hamming(
    src: &[Keypoint],
    dst: &[Keypoint],
    max_dist: u32,
    ratio_thresh: f32,
) -> Vec<PointPair> {
    let mut pairs = Vec::new();
    for kp in src {
        let mut best_d = u32::MAX;
        let mut second_d = u32::MAX;
        let mut best_j = 0usize;
        for (j, dkp) in dst.iter().enumerate() {
            let d = hamming256(&kp.desc, &dkp.desc);
            if d < best_d {
                second_d = best_d;
                best_d = d;
                best_j = j;
            } else if d < second_d {
                second_d = d;
            }
        }
        if best_d <= max_dist && (best_d as f32) <= ratio_thresh * (second_d.max(1) as f32) {
            let m = &dst[best_j];
            pairs.push(((kp.x as f64, kp.y as f64), (m.x as f64, m.y as f64)));
        }
    }
    pairs
}

fn solve_homography_dlt(pts: &[PointPair]) -> Option<[[f64; 3]; 3]> {
    let n = pts.len();
    if n < 4 {
        return None;
    }

    // Hartley isotropic normalization for numerical stability
    let normalize = |coords: Vec<(f64, f64)>| -> (Matrix3<f64>, Vec<(f64, f64)>) {
        let mx = coords.iter().map(|p| p.0).sum::<f64>() / coords.len() as f64;
        let my = coords.iter().map(|p| p.1).sum::<f64>() / coords.len() as f64;
        let mean_d = coords
            .iter()
            .map(|p| (p.0 - mx).hypot(p.1 - my))
            .sum::<f64>()
            / coords.len() as f64;
        let s = if mean_d > 1e-9 {
            std::f64::consts::SQRT_2 / mean_d
        } else {
            1.0
        };
        let t = Matrix3::new(s, 0.0, -s * mx, 0.0, s, -s * my, 0.0, 0.0, 1.0);
        let norm_pts = coords
            .into_iter()
            .map(|(x, y)| (s * (x - mx), s * (y - my)))
            .collect();
        (t, norm_pts)
    };

    let (t1, p1) = normalize(pts.iter().map(|p| p.0).collect());
    let (t2, p2) = normalize(pts.iter().map(|p| p.1).collect());

    // Keep the right null vector when nalgebra returns a thin SVD for an 8 by 9 matrix.
    let mut a = DMatrix::<f64>::zeros((2 * n).max(9), 9);
    for i in 0..n {
        let (x, y) = p1[i];
        let (u, v) = p2[i];
        let r0 = 2 * i;
        let r1 = r0 + 1;
        a[(r0, 0)] = -x;
        a[(r0, 1)] = -y;
        a[(r0, 2)] = -1.0;
        a[(r0, 6)] = u * x;
        a[(r0, 7)] = u * y;
        a[(r0, 8)] = u;

        a[(r1, 3)] = -x;
        a[(r1, 4)] = -y;
        a[(r1, 5)] = -1.0;
        a[(r1, 6)] = v * x;
        a[(r1, 7)] = v * y;
        a[(r1, 8)] = v;
    }

    let svd = a.svd(false, true);
    let vt = svd.v_t?;
    let row = vt.row(vt.nrows() - 1);
    let h_norm = Matrix3::new(
        row[0], row[1], row[2], row[3], row[4], row[5], row[6], row[7], row[8],
    );
    let t2_inv = t2.try_inverse()?;
    let h_mat = t2_inv * h_norm * t1;
    let h22 = h_mat[(2, 2)];
    if h22.abs() < 1e-9 {
        return None;
    }
    let h_mat = h_mat / h22;
    Some([
        [h_mat[(0, 0)], h_mat[(0, 1)], h_mat[(0, 2)]],
        [h_mat[(1, 0)], h_mat[(1, 1)], h_mat[(1, 2)]],
        [h_mat[(2, 0)], h_mat[(2, 1)], h_mat[(2, 2)]],
    ])
}

fn solve_similarity_2pt(a: PointPair, b: PointPair) -> Option<[[f64; 3]; 3]> {
    let dx1 = b.0.0 - a.0.0;
    let dy1 = b.0.1 - a.0.1;
    let denom = dx1 * dx1 + dy1 * dy1;
    if denom < 16.0 {
        return None;
    }
    let dx2 = b.1.0 - a.1.0;
    let dy2 = b.1.1 - a.1.1;
    let ca = (dx1 * dx2 + dy1 * dy2) / denom;
    let sa = (dx1 * dy2 - dy1 * dx2) / denom;
    let tx = a.1.0 - (ca * a.0.0 - sa * a.0.1);
    let ty = a.1.1 - (sa * a.0.0 + ca * a.0.1);
    Some([[ca, -sa, tx], [sa, ca, ty], [0.0, 0.0, 1.0]])
}

fn check_homography_sanity(h: &[[f64; 3]; 3], max_det_ratio: f64) -> bool {
    let det = h[0][0] * h[1][1] - h[0][1] * h[1][0];
    if !det.is_finite() || det <= 0.0 {
        return false;
    }
    if det > max_det_ratio || det < (1.0 / max_det_ratio) {
        return false;
    }
    // Reject pathological perspective folding
    if h[2][0].abs() > 2e-3 || h[2][1].abs() > 2e-3 {
        return false;
    }
    true
}

fn ransac_homography(
    matches: &[PointPair],
    thresh: f64,
    max_mean_err: f64,
    max_det_ratio: f64,
    min_inliers: u32,
) -> Option<RansacResult> {
    let n = matches.len();
    if n < 4 {
        return None;
    }
    let thresh_sq = thresh * thresh;
    let mut seed: u64 = 0x517C_C1B7_2722_0A95 ^ (n as u64);
    let mut next_idx = || -> usize {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed as usize) % n
    };

    let mut best_inliers: Vec<usize> = Vec::new();
    let mut best_h = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

    // Phase A: fast 2-point similarity hypotheses (handles pure pan/zoom/rotation robustly with 99.9% hit rate)
    for _ in 0..48 {
        if best_inliers.len() * 10 >= n * 9 {
            break;
        }
        let i0 = next_idx();
        let i1 = next_idx();
        if i0 == i1 {
            continue;
        }
        let Some(h) = solve_similarity_2pt(matches[i0], matches[i1]) else {
            continue;
        };
        if !check_homography_sanity(&h, max_det_ratio) {
            continue;
        }
        let mut inl = Vec::new();
        for (idx, &(p0, p1)) in matches.iter().enumerate() {
            if let Some((px, py)) = project_point(&h, p0.0, p0.1) {
                let err_sq = (px - p1.0).powi(2) + (py - p1.1).powi(2);
                if err_sq <= thresh_sq {
                    inl.push(idx);
                }
            }
        }
        if inl.len() > best_inliers.len() {
            best_inliers = inl;
            best_h = h;
        }
    }

    // Phase B: 4-point full projective homography hypotheses (handles tilted RTS camera perspective pan!)
    for _ in 0..80 {
        if best_inliers.len() * 10 >= n * 9 {
            break;
        }
        let i0 = next_idx();
        let i1 = next_idx();
        let i2 = next_idx();
        let i3 = next_idx();
        if i0 == i1 || i0 == i2 || i0 == i3 || i1 == i2 || i1 == i3 || i2 == i3 {
            continue;
        }
        let sample = [matches[i0], matches[i1], matches[i2], matches[i3]];
        let Some(h) = solve_homography_dlt(&sample) else {
            continue;
        };
        if !check_homography_sanity(&h, max_det_ratio) {
            continue;
        }
        let mut inl = Vec::new();
        for (idx, &(p0, p1)) in matches.iter().enumerate() {
            if let Some((px, py)) = project_point(&h, p0.0, p0.1) {
                let err_sq = (px - p1.0).powi(2) + (py - p1.1).powi(2);
                if err_sq <= thresh_sq {
                    inl.push(idx);
                }
            }
        }
        if inl.len() > best_inliers.len() {
            best_inliers = inl;
            best_h = h;
        }
    }

    if (best_inliers.len() as u32) < min_inliers {
        return None;
    }

    // Refit full DLT homography on all inliers
    let inlier_pts: Vec<_> = best_inliers.iter().map(|&i| matches[i]).collect();
    let final_h = solve_homography_dlt(&inlier_pts)
        .filter(|h| check_homography_sanity(h, max_det_ratio))
        .unwrap_or(best_h);

    // Recompute final inliers & mean error
    let mut err_sum = 0.0f64;
    let mut count = 0u32;
    for &(p0, p1) in matches {
        if let Some((px, py)) = project_point(&final_h, p0.0, p0.1) {
            let err = (px - p1.0).hypot(py - p1.1);
            if err <= thresh {
                err_sum += err;
                count += 1;
            }
        }
    }
    if count < min_inliers {
        return None;
    }
    let mean_err = err_sum / count as f64;
    if mean_err > max_mean_err {
        return None;
    }
    Some((final_h, count, mean_err))
}

fn scale_homography(h_small: &[[f64; 3]; 3], sx: f64, sy: f64) -> [[f64; 3]; 3] {
    let s_up = [[sx, 0.0, 0.0], [0.0, sy, 0.0], [0.0, 0.0, 1.0]];
    let s_dn = [[1.0 / sx, 0.0, 0.0], [0.0, 1.0 / sy, 0.0], [0.0, 0.0, 1.0]];
    compose_homography(&compose_homography(&s_up, h_small), &s_dn)
}
#[test]
fn motion_only_mask_dilates_the_feature_border() {
    let mut cfg = AppConfig::default();
    cfg.detector.hud_exclusions_norm.clear();
    let mask = build_luma_allow_mask(128, 128, &cfg, &[[0.5, 0.5, 0.625, 0.625]]);
    assert!(!mask[56 * 128 + 56]);
    assert!(!mask[87 * 128 + 87]);
    assert!(mask[55 * 128 + 55]);
    assert!(mask[88 * 128 + 88]);
}
