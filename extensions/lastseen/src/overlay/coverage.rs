// 移植自 lastseen-rs/crates/overlay/src/coverage.rs，来源与改动见扩展 NOTICE.md。
#![forbid(unsafe_code)]
use crate::vision::gpu_cs::MAX_OVERLAY_RECTS as MASK_CAPACITY;

/// Per-frame bounds in client pixels. DXGI's motion mask accepts only a bounded list.
pub(crate) struct Coverage {
    pub rects: Vec<[f32; 4]>,
    width: f32,
    height: f32,
}

impl Coverage {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            rects: Vec::new(),
            width: width as f32,
            height: height as f32,
        }
    }

    /// Bounds include the outer stroke. Expand one pixel for antialiasing, then clip.
    pub fn add(&mut self, left: f32, top: f32, right: f32, bottom: f32) -> bool {
        let r = [
            (left - 1.0).floor().max(0.0),
            (top - 1.0).floor().max(0.0),
            (right + 1.0).ceil().min(self.width),
            (bottom + 1.0).ceil().min(self.height),
        ];
        if r[0] >= r[2] || r[1] >= r[3] {
            return false;
        }
        if self.rects.len() < MASK_CAPACITY {
            self.rects.push(r);
        } else {
            // Avoid truncating later markers. Prefer the union adding the fewest pixels.
            let mut best = (f32::INFINITY, 0, r);
            for (i, b) in self.rects.iter().enumerate() {
                let union = [
                    b[0].min(r[0]),
                    b[1].min(r[1]),
                    b[2].max(r[2]),
                    b[3].max(r[3]),
                ];
                let cost =
                    (union[2] - union[0]) * (union[3] - union[1]) - (b[2] - b[0]) * (b[3] - b[1]);
                if cost < best.0 {
                    best = (cost, i, union);
                }
            }
            self.rects[best.1] = best.2;
        }
        true
    }
}
#[test]
fn mask_covers_late_markers_after_coalescing() {
    let mut cov = Coverage::new(2048, 256);
    for i in 0..=128 {
        let x = i as f32 * 10.;
        assert!(cov.add(x, 10., x + 5., 20.));
    }
    assert_eq!(cov.rects.len(), 128);
    assert!(cov.rects.iter().any(|r| r[0] <= 1280. && r[2] >= 1285.));
}
