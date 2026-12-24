// 移植自 lastseen-rs/crates/vision/src/classifier.rs，来源与改动见扩展 NOTICE.md。
#![forbid(unsafe_code)]
use super::gpu_cs::{PackedRoiPatch, unpack_rgb};
use crate::common::Detection;
use anyhow::{Context, Result, ensure};
use ort::{execution_providers::DirectMLExecutionProvider, session::Session, value::Tensor};
use std::{path::Path, time::Instant};

const SIZE: usize = 48;
const PLANE: usize = SIZE * SIZE;

/// 输入 NCHW，按完整标牌中心裁剪，超出采集区的样本保持黑色。
pub(crate) fn crops(dets: &[Detection], patches: &[PackedRoiPatch]) -> Vec<f32> {
    let mut data = vec![0.; dets.len() * PLANE * 3];
    for (det, chunk) in dets
        .iter()
        .zip(data.as_chunks_mut::<{ 3 * PLANE }>().0.iter_mut())
    {
        let dx = det.w * 1.2 / SIZE as f32;
        let dy = det.h * 1.2 / SIZE as f32;
        let rects: Vec<_> = patches
            .iter()
            .filter(|p| {
                (p.x as f32) < det.cx + det.w * 0.6
                    && (p.x + p.w) as f32 > det.cx - det.w * 0.6
                    && (p.y as f32) < det.cy + det.h * 0.6
                    && (p.y + p.h) as f32 > det.cy - det.h * 0.6
            })
            .collect();
        for y in 0..SIZE {
            let py = (det.cy + (y as f32 - 23.5) * dy).floor() as i32;
            for x in 0..SIZE {
                let px = (det.cx + (x as f32 - 23.5) * dx).floor() as i32;
                for p in &rects {
                    let i = px - p.x as i32;
                    let j = py - p.y as i32;
                    if i >= 0 && j >= 0 && i < p.w as i32 && j < p.h as i32 {
                        let rgb = unpack_rgb(p.data[j as usize * p.w as usize + i as usize]);
                        for c in 0..3 {
                            chunk[PLANE * c + SIZE * y + x] = rgb[c] as f32 / 255.;
                        }
                        break;
                    }
                }
            }
        }
    }
    data
}

fn load(path: &Path) -> Result<Session> {
    ensure!(path.is_file(), "缺少模型 {}", path.display());
    let dir = match std::env::var_os("BAX_ORT_DIR") {
        Some(dir) => std::path::PathBuf::from(dir),
        None => std::env::current_exe()?
            .parent()
            .context("缺少应用目录")?
            .to_path_buf(),
    };
    let dll = dir
        .join("onnxruntime.dll")
        .canonicalize()
        .context("缺少 ONNX Runtime DLL")?;
    ort::init_from(dll.to_string_lossy()).commit()?;
    let session = Session::builder()?
        .with_intra_threads(1)?
        .with_inter_threads(1)?
        .with_memory_pattern(false)?
        .with_parallel_execution(false)?
        .with_execution_providers([DirectMLExecutionProvider::default()
            .build()
            .error_on_failure()])?
        .commit_from_file(path)?;
    ensure!(
        session.inputs.len() == 1
            && session.outputs.len() == 1
            && session.inputs[0].name == "rgb"
            && session.outputs[0].name == "logits",
        "模型接口应为 rgb → logits"
    );
    Ok(session)
}
pub struct CandidateClassifier {
    session: Option<Session>,
    pub status: String,
    pub last_ms: f32,
    pub batches: u64,
    pub startup_ms: f32,
    pub last_batch_size: usize,
    /// 终审举证：候选中心、三类 logits、是否保留。
    pub verdicts: Option<Vec<Detection>>,
}
impl CandidateClassifier {
    pub fn new(path: &Path) -> Self {
        let start = Instant::now();
        let loaded = std::panic::catch_unwind(|| load(path))
            .unwrap_or_else(|_| Err(anyhow::anyhow!("运行库初始化异常")));
        let (session, status) = match loaded {
            Ok(s) => (Some(s), "DirectML".into()),
            Err(e) => (None, format!("geometry: {e:#}")),
        };
        Self {
            session,
            status,
            last_ms: 0.,
            batches: 0,
            last_batch_size: 0,
            verdicts: None,
            startup_ms: start.elapsed().as_secs_f32() * 1000.,
        }
    }
    fn infer_batch(&mut self, batch: Vec<f32>, n: usize) -> Result<Vec<[f32; 3]>> {
        let s = self.session.as_mut().context("模型会话未就绪")?;
        let input = Tensor::from_array(([n, 3, SIZE, SIZE], batch))?;
        let start = Instant::now();
        let out = s.run(ort::inputs![input])?;
        self.last_ms = start.elapsed().as_secs_f32() * 1000.;
        let (shape, values) = out[0].try_extract_tensor::<f32>()?;
        ensure!(
            shape[..] == [n as i64, 3] && values.iter().all(|v| v.is_finite()),
            "无效的三分类 logits"
        );
        Ok(values.as_chunks::<3>().0.to_vec())
    }
    pub fn filter(&mut self, dets: &mut Vec<Detection>, patches: &[PackedRoiPatch]) {
        self.last_ms = 0.;
        self.last_batch_size = dets.len();
        if let Some(v) = &mut self.verdicts {
            v.clear();
        }
        if self.session.is_none() || dets.is_empty() {
            return;
        }
        match self.infer_batch(crops(dets, patches), dets.len()) {
            Ok(logits) => {
                self.batches += 1;
                for (d, v) in dets.iter_mut().zip(logits) {
                    d.classification = Some(v);
                    if let Some(verdicts) = &mut self.verdicts {
                        verdicts.push(d.clone());
                    }
                }
                dets.retain(|d| {
                    let v = d.classification.unwrap_or_default();
                    v[0] > v[1] && v[0] > v[2]
                });
            }
            Err(e) => {
                self.session = None;
                self.status = format!("geometry: {e:#}");
            }
        }
    }
}
