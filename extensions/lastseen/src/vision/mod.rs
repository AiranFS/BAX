// 移植自 lastseen-rs/crates/vision/src/lib.rs，来源与改动见扩展 NOTICE.md。
pub mod classifier;
pub mod detector;
#[allow(unsafe_code)]
pub mod gpu_cs;
pub mod minimap;
pub mod motion;

pub use classifier::CandidateClassifier;
pub use detector::EnemyBadgeDetector;
pub use gpu_cs::{GpuVisionFrame, GpuVisionPipeline};
pub use minimap::MinimapAuxTracker;
pub use motion::CameraMotionEstimator;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::SharedD3DDevice;
    use crate::common::AppConfig;
    use std::path::Path;
    use std::time::Instant;

    #[test]
    #[ignore = "需要本地参考数据或硬件 D3D11 设备"]
    fn gpu_cs_and_cpu_parity_on_shot1_and_speed_gate() {
        let shot1 = Path::new(&std::env::var_os("LASTSEEN_DATA").expect("设置 LASTSEEN_DATA"))
            .join("reference/shot1.png");
        let img = image::open(shot1).expect("open shot1.png").to_rgba8();
        let (w, h) = img.dimensions();
        let cfg = AppConfig::default();

        // 1. GPU Compute Shader path on RTX 3090
        let d3d = SharedD3DDevice::new().expect("D3D11 init");
        let mut gpu = GpuVisionPipeline::new(d3d).expect("GPU CS init");
        let tex = gpu
            .upload_rgba_texture(w, h, img.as_raw())
            .expect("upload shot1");

        // Warmup
        let _ = gpu
            .process_gpu_texture(&tex, w, h, &cfg, &[], true)
            .expect("warmup");

        let mut cs_times = Vec::new();
        let mut last_gpu = None;
        for _ in 0..10 {
            let out = gpu
                .process_gpu_texture(&tex, w, h, &cfg, &[], true)
                .expect("gpu cs");
            cs_times.push(out.gpu_cs_ms);
            last_gpu = Some(out);
        }
        cs_times.sort_by(|a, b| a.total_cmp(b));
        let med_cs = cs_times[cs_times.len() / 2];

        let gpu_out = last_gpu.unwrap();
        let t_det = Instant::now();
        let mut det = EnemyBadgeDetector::new();
        let gpu_dets = det.detect_from_gpu(&gpu_out, &cfg, None);
        let det_ms = t_det.elapsed().as_secs_f32() * 1000.0;

        let mut mm = MinimapAuxTracker::new();
        let mm_state = mm
            .update_from_packed(gpu_out.minimap_patch.as_ref().unwrap(), h, 1.0, &cfg)
            .expect("minimap");

        // 2. CPU reference path
        let (cpu_dets, _) = det.detect_from_rgba_cpu(img.as_raw(), w, h, &cfg, None);

        println!(
            "shot1 2560x1440: gpu_cs_med={:.2}ms det_cpu={:.2}ms readback={}KB gpu_dets={} cpu_dets={} mm_dots={} frustum={}",
            med_cs,
            det_ms,
            gpu_out.readback_bytes / 1024,
            gpu_dets.len(),
            cpu_dets.len(),
            mm_state.active_dots.len(),
            mm_state.frustum_centroid.is_some()
        );

        assert!(
            gpu_dets.len() >= 14 && gpu_dets.len() <= 17,
            "Expected ~15 enemy detections on shot1, got {}",
            gpu_dets.len()
        );
        assert!(
            (gpu_dets.len() as isize - cpu_dets.len() as isize).abs() <= 1,
            "GPU CS ({}) and CPU ({}) should match closely",
            gpu_dets.len(),
            cpu_dets.len()
        );
        assert!(
            mm_state.active_dots.len() >= 4,
            "Expected >=4 minimap dots, got {}",
            mm_state.active_dots.len()
        );
    }

    #[test]
    #[ignore = "需要本地参考数据或硬件 D3D11 设备"]
    fn live_samples_multi_terrain_sanity() {
        let dir = Path::new(&std::env::var_os("LASTSEEN_DATA").expect("设置 LASTSEEN_DATA"))
            .join("samples");
        let cfg = AppConfig::default();
        let d3d = SharedD3DDevice::new().expect("D3D11 init");
        let mut gpu = GpuVisionPipeline::new(d3d).expect("GPU CS init");
        let mut det = EnemyBadgeDetector::new();
        let mut mm = MinimapAuxTracker::new();

        let names = [
            "live_probe_01.png",
            "live_sample_02.png",
            "live_sample_03.png",
            "live_sample_04.png",
            "live_sample_05.png",
            "live_sample_06.png",
        ];
        for (i, name) in names.iter().enumerate() {
            let p = dir.join(name);
            assert!(p.exists(), "Missing sample {}", p.display());
            let img = image::open(&p).expect("open sample").to_rgba8();
            let (w, h) = img.dimensions();
            let tex = gpu.upload_rgba_texture(w, h, img.as_raw()).expect("upload");
            let g = gpu
                .process_gpu_texture(&tex, w, h, &cfg, &[], true)
                .expect("cs");
            let dets = det.detect_from_gpu(&g, &cfg, None);
            let mms = mm.update_from_packed(g.minimap_patch.as_ref().unwrap(), h, i as f64, &cfg);
            let mm_dots = mms.as_ref().map(|m| m.active_dots.len()).unwrap_or(0);
            let frustum = mms.as_ref().is_some_and(|m| m.frustum_centroid.is_some());
            println!(
                "SAMPLE {}: cs={:.2}ms wall={:.2}ms rb={}KB dets={} mm_dots={} frustum={}",
                name,
                g.gpu_cs_ms,
                g.gpu_wall_ms,
                g.readback_bytes / 1024,
                dets.len(),
                mm_dots,
                frustum
            );
            for d in &dets {
                println!(
                    "  det ({:.0},{:.0}) {} {:?} conf={:.2} dark={:.2} warm={}",
                    d.cx,
                    d.cy,
                    d.color_band,
                    d.source_tag,
                    d.confidence,
                    d.dark_ratio,
                    d.warm_pixels
                );
            }
        }
    }

    #[test]
    #[ignore = "需要本地参考数据或硬件 D3D11 设备"]
    fn phase_correlation_and_keyframe_reloc_synthetic() {
        let shot1 = Path::new(&std::env::var_os("LASTSEEN_DATA").expect("设置 LASTSEEN_DATA"))
            .join("reference/shot1.png");
        let img = image::open(shot1).expect("open shot1").to_rgba8();
        let w = img.width();
        let cfg = AppConfig::default();
        let mut est = CameraMotionEstimator::new();

        // Crop two 1280x720 views shifted by (dx=90, dy=40) in crop coords
        let crop_luma = |ox: u32, oy: u32, e: &mut CameraMotionEstimator| -> Vec<u8> {
            let cw = 1280u32;
            let ch = 720u32;
            let mut rgba = vec![0u8; (cw * ch * 4) as usize];
            for y in 0..ch {
                let src_off = (((oy + y) * w + ox) * 4) as usize;
                let dst_off = (y * cw * 4) as usize;
                rgba[dst_off..dst_off + (cw * 4) as usize]
                    .copy_from_slice(&img.as_raw()[src_off..src_off + (cw * 4) as usize]);
            }
            e.rgba_to_luma_downscaled(&rgba, cw, ch, 640, 360)
        };

        let f0 = crop_luma(400, 300, &mut est);
        let f1 = crop_luma(490, 340, &mut est); // camera moved right+down => pixels shift (-90, -40)
        let f_blank = vec![10u8; 640 * 360]; // simulate panning completely offscreen / blank
        let f_return = crop_luma(415, 310, &mut est); // return near f0 => relocalize!

        let m0 = est.estimate(&f0, 640, 360, 1280, 720, 0.0, &cfg, None, &[]);
        assert!(m0.current_keyframe_id.is_some());
        let kf0 = m0.current_keyframe_id.unwrap();

        let m1 = est.estimate(&f1, 640, 360, 1280, 720, 0.03, &cfg, None, &[]);
        assert!(!m1.lost, "Fast 90px pan must not lose tracking");
        assert!(
            (m1.dx_px + 90.0).abs() < 4.5 && (m1.dy_px + 40.0).abs() < 4.5,
            "Expected shift (-90, -40), got ({:.2}, {:.2}) via {:?}",
            m1.dx_px,
            m1.dy_px,
            m1.method
        );

        let m_lost = est.estimate(&f_blank, 640, 360, 1280, 720, 0.5, &cfg, None, &[]);
        assert!(m_lost.lost, "Blank frame should mark motion lost");

        let m_ret = est.estimate(&f_return, 640, 360, 1280, 720, 1.0, &cfg, None, &[]);
        assert_eq!(
            m_ret.relocalized_keyframe_id,
            Some(kf0),
            "Should relocalize back to keyframe 0 on return"
        );
        let h_rel = m_ret.reloc_homography.expect("reloc homography");
        let (px, py) = crate::common::project_point(&h_rel, 640.0, 360.0).unwrap();
        assert!(
            (px - 625.0).abs() < 4.0 && (py - 350.0).abs() < 4.0,
            "Relocalized point expected (625, 350), got ({px:.2}, {py:.2})"
        );
    }
}
