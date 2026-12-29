// 移植自 lastseen-rs/crates/vision/src/classifier.rs，来源与改动见扩展 NOTICE.md。
#![forbid(unsafe_code)]
use super::gpu_cs::{PackedRoiPatch, unpack_rgb};
use crate::common::Detection;
use anyhow::{Context, Result, ensure};
use ort::{
    execution_providers::{CPUExecutionProvider, DirectMLExecutionProvider},
    session::Session,
    value::Tensor,
};
use std::{path::Path, time::Instant};

const SIZE: usize = 48;
const PLANE: usize = SIZE * SIZE;
pub(crate) const ROW_LEN: usize = 3 * PLANE;
pub(crate) const FIXED_BATCH: usize = 16;
pub(crate) const CPU_THREADS: usize = 4;

#[derive(Clone, Copy)]
enum Backend {
    Cpu,
    DirectML,
}

fn input_rows(n: usize, fixed: bool) -> usize {
    if fixed && (1..=FIXED_BATCH).contains(&n) {
        FIXED_BATCH
    } else {
        n
    }
}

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

fn load(path: &Path, backend: Backend, fixed: bool) -> Result<Session> {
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
    let builder = Session::builder()?;
    let builder = if fixed {
        builder.with_dimension_override("N", FIXED_BATCH as i64)?
    } else {
        builder
    };
    let builder = builder
        .with_inter_threads(1)?
        .with_parallel_execution(false)?;
    let mut session = match backend {
        Backend::Cpu => builder
            .with_intra_threads(CPU_THREADS)?
            .with_memory_pattern(true)?
            .with_execution_providers([CPUExecutionProvider::default()
                .with_arena_allocator(true)
                .build()
                .error_on_failure()])?,
        Backend::DirectML => builder
            .with_intra_threads(1)?
            .with_memory_pattern(false)?
            .with_execution_providers([DirectMLExecutionProvider::default()
                .build()
                .error_on_failure()])?,
    }
    .commit_from_file(path)?;
    ensure!(
        session.inputs.len() == 1
            && (session.outputs.len() == 1
                || (session.outputs.len() == 2 && session.outputs[1].name == "hud_logits"))
            && session.inputs[0].name == "rgb"
            && session.outputs[0].name == "logits",
        "模型接口应为 rgb → logits"
    );
    if fixed {
        // 预热同时核验固定形状和两个输出，失败时仍可用动态会话。
        run_raw(
            &mut session,
            vec![0.; FIXED_BATCH * ROW_LEN],
            FIXED_BATCH,
            FIXED_BATCH,
        )?;
    }
    Ok(session)
}

pub(crate) type Scores = [f32; 3];

#[derive(Clone, Copy)]
pub(crate) struct Heads {
    pub logits: Scores,
    pub hud_logits: Option<Scores>,
}

impl Heads {
    pub fn selected(self, near_hud: bool) -> Scores {
        decide(self.logits, self.hud_logits, near_hud)
    }
}

pub(crate) fn keep(v: Scores) -> bool {
    v[0] > v[1] && v[0] > v[2]
}

fn run_raw(
    session: &mut Session,
    mut batch: Vec<f32>,
    n: usize,
    rows: usize,
) -> Result<(Vec<Heads>, f32)> {
    ensure!(
        n > 0 && n <= rows && batch.len() == n * ROW_LEN,
        "输入尺寸错误"
    );
    batch.resize(rows * ROW_LEN, 0.0);
    let input = Tensor::from_array(([rows, 3, SIZE, SIZE], batch))?;
    let start = Instant::now();
    let out = session.run(ort::inputs![input])?;
    let elapsed_ms = start.elapsed().as_secs_f32() * 1000.;
    let read_head = |i: usize| -> Result<&[Scores]> {
        let (shape, values) = out[i].try_extract_tensor::<f32>()?;
        ensure!(
            shape[..] == [rows as i64, 3] && values.iter().all(|v| v.is_finite()),
            "无效的三分类 logits，输出索引 {i}"
        );
        Ok(&values.as_chunks::<3>().0[..n])
    };
    let primary = read_head(0)?;
    let hud = (out.len() == 2).then(|| read_head(1)).transpose()?;
    let answers = primary
        .iter()
        .enumerate()
        .map(|(i, &logits)| Heads {
            logits,
            hud_logits: hud.map(|v| v[i]),
        })
        .collect();
    Ok((answers, elapsed_ms))
}

fn decide(primary: Scores, hud: Option<Scores>, near_hud: bool) -> Scores {
    // 主网络已确认的标牌始终保留。遮挡网络仅在顶栏区域补判，敌军后验需达到 90%。
    if near_hud
        && !keep(primary)
        && let Some(v) = hud
        && (v[1] - v[0]).exp() + (v[2] - v[0]).exp() <= 1.0 / 9.0
    {
        return v;
    }
    primary
}

pub struct CandidateClassifier {
    session: Option<(Backend, Session)>,
    fixed: Option<Session>,
    pub input_batch_size: usize,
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
        Self::with_backend(path, "auto")
    }

    pub fn with_backend(path: &Path, backend: &str) -> Self {
        let start = Instant::now();
        // 固定 16 行离线对照中，游戏占用 GPU 时 CPU 的尾延迟更低。
        // auto 采用实测策略，运行时无需查询或监控其他进程。
        let backend = match backend {
            "auto" | "cpu" => Backend::Cpu,
            _ => Backend::DirectML,
        };
        let loaded = std::panic::catch_unwind(|| load(path, backend, false))
            .unwrap_or_else(|_| Err(anyhow::anyhow!("运行库初始化异常")));
        let (session, status) = match loaded {
            Ok(s) => {
                let name = match backend {
                    Backend::Cpu => "CPU",
                    Backend::DirectML => "DirectML",
                };
                (Some((backend, s)), name.into())
            }
            Err(e) => (None, format!("geometry: {e:#}")),
        };
        let fixed = session.as_ref().and_then(|_| {
            std::panic::catch_unwind(|| load(path, backend, true))
                .ok()?
                .ok()
        });
        Self {
            session,
            fixed,
            input_batch_size: 0,
            status,
            last_ms: 0.,
            batches: 0,
            last_batch_size: 0,
            verdicts: None,
            startup_ms: start.elapsed().as_secs_f32() * 1000.,
        }
    }

    pub fn backend(&self) -> &'static str {
        match &self.session {
            Some((Backend::Cpu, _)) => "cpu",
            Some((Backend::DirectML, _)) => "directml",
            None => "geometry",
        }
    }

    pub(crate) fn infer_raw(&mut self, batch: Vec<f32>, n: usize) -> Result<Vec<Heads>> {
        let rows = input_rows(n, self.fixed.is_some());
        let s = match &mut self.fixed {
            Some(fixed) if n <= FIXED_BATCH => fixed,
            _ => &mut self.session.as_mut().context("模型会话未就绪")?.1,
        };
        self.input_batch_size = rows;
        let (heads, elapsed_ms) = run_raw(s, batch, n, rows)?;
        self.last_ms = elapsed_ms;
        Ok(heads)
    }

    fn infer_batch(&mut self, batch: Vec<f32>, n: usize, near_hud: &[bool]) -> Result<Vec<Scores>> {
        ensure!(near_hud.len() == n, "候选与顶栏标记数量应一致");
        Ok(self
            .infer_raw(batch, n)?
            .into_iter()
            .zip(near_hud)
            .map(|(heads, &eligible)| heads.selected(eligible))
            .collect())
    }
    pub fn filter(&mut self, dets: &mut Vec<Detection>, patches: &[PackedRoiPatch], screen_h: u32) {
        self.last_ms = 0.;
        self.last_batch_size = dets.len();
        self.input_batch_size = 0;
        if let Some(v) = &mut self.verdicts {
            v.clear();
        }
        if self.session.is_none() || dets.is_empty() {
            return;
        }
        let near_hud: Vec<_> = dets
            .iter()
            .map(|d| d.cy < screen_h as f32 * 0.135)
            .collect();
        match self.infer_batch(crops(dets, patches), dets.len(), &near_hud) {
            Ok(logits) => {
                self.batches += 1;
                for (d, v) in dets.iter_mut().zip(logits) {
                    d.classification = Some(v);
                    if let Some(verdicts) = &mut self.verdicts {
                        verdicts.push(d.clone());
                    }
                }
                dets.retain(|d| keep(d.classification.unwrap_or_default()));
            }
            Err(e) => {
                self.fixed = None;
                self.session = None;
                self.status = format!("geometry: {e:#}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_model_preserves_geometry() {
        for backend in ["auto", "cpu", "directml"] {
            let mut model = CandidateClassifier::with_backend(Path::new(""), backend);
            assert_eq!(model.backend(), "geometry");
            assert!(model.status.starts_with("geometry:"));
            let mut dets = Vec::new();
            model.filter(&mut dets, &[], 1080);
            assert_eq!(model.batches, 0);
            assert_eq!(model.input_batch_size, 0);
        }
    }

    #[test]
    fn padding_never_truncates_candidates() {
        for n in [0, 1, 9, 15, 16, 17, 33, 128] {
            assert_eq!(input_rows(n, false), n);
            assert_eq!(
                input_rows(n, true),
                if (1..=16).contains(&n) { 16 } else { n }
            );
        }
    }

    #[test]
    fn hud_head_only_rescues_confident_near_hud_candidates() {
        let primary_bg = [0.7, -9.8, 4.1];
        let primary_enemy = [9.0, -4.0, -8.0];
        let hud_confident = [18.5, -8.2, -13.9];
        let hud_borderline = [2.0, -5.0, 0.5]; // 后验 ~81.7% < 90%
        assert_eq!(decide(primary_bg, Some(hud_confident), false), primary_bg);
        assert_eq!(decide(primary_bg, Some(hud_confident), true), hud_confident);
        assert_eq!(decide(primary_bg, Some(hud_borderline), true), primary_bg);
        assert_eq!(
            decide(primary_enemy, Some(hud_borderline), true),
            primary_enemy
        );
        assert_eq!(decide(primary_bg, None, true), primary_bg);
    }

    #[test]
    #[ignore = "需要 Windows DirectML、运行库和独显"]
    fn fixed_batch_matches_dynamic_session() -> Result<()> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("models/lastseen.onnx");
        assert_eq!(CandidateClassifier::new(&path).backend(), "cpu");
        for backend in ["cpu", "directml"] {
            let model = CandidateClassifier::with_backend(&path, backend);
            assert_eq!(model.backend(), backend);
            assert_eq!(model.batches, 0);
            assert_eq!(model.last_ms, 0.);
            check_fixed_batch(model)?;
        }
        Ok(())
    }

    fn check_fixed_batch(mut model: CandidateClassifier) -> Result<()> {
        let fast = model.fixed.take().context("未创建固定批会话")?;
        let mut reference = Vec::new();
        let cases = [1, 9, 15, 16, 17, 33];
        let samples = |n: usize| {
            (0..n * 3 * PLANE)
                .map(|i| ((i * 31 + 7) % 251) as f32 / 250.0)
                .collect::<Vec<f32>>()
        };
        for n in cases {
            reference.push(model.infer_batch(samples(n), n, &vec![true; n])?);
        }
        model.fixed = Some(fast);
        for (n, expected) in cases.into_iter().zip(reference) {
            let got = model.infer_batch(samples(n), n, &vec![true; n])?;
            assert_eq!(got.len(), n);
            assert_eq!(model.input_batch_size, n.max(FIXED_BATCH));
            for (a, b) in got.iter().flatten().zip(expected.iter().flatten()) {
                assert!((a - b).abs() <= 1e-4 * (1.0 + b.abs()), "n={n}, {a} vs {b}");
            }
        }
        Ok(())
    }
}
