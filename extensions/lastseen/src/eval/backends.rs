//! 同进程交替运行两种执行器，只使用可重建的合成张量。
use crate::vision::classifier::{
    CPU_THREADS, CandidateClassifier, FIXED_BATCH, Heads, ROW_LEN, Scores, keep,
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

const CASES: [usize; 6] = [1, 9, 15, 16, 17, 33];
const LIMIT: f32 = 1e-4;
const ROUNDS: usize = 3;
const PAIRS: usize = 2500;

fn samples(n: usize) -> Vec<f32> {
    (0..n * ROW_LEN)
        .map(|i| ((i * 31 + 7) % 251) as f32 / 250.)
        .collect()
}

fn model(path: &Path, backend: &str) -> Result<CandidateClassifier> {
    let mut model = CandidateClassifier::with_backend(path, backend);
    ensure!(model.backend() == backend, "{backend}: {}", model.status);
    // 16 行本身无法区分动态会话和固定会话，用单行输入确认真实路径。
    model.infer_raw(samples(1), 1)?;
    ensure!(
        model.input_batch_size == FIXED_BATCH,
        "{backend} 固定批会话未就绪"
    );
    Ok(model)
}

#[derive(Default, Debug, Serialize)]
struct Comparison {
    rows: usize,
    max_abs_logits: f32,
    max_abs_hud_logits: f32,
    decision_mismatches: usize,
}

fn max_abs(a: Scores, b: Scores) -> f32 {
    a.into_iter()
        .zip(b)
        .map(|(x, y)| (x - y).abs())
        .fold(0., f32::max)
}

impl Comparison {
    fn check(&mut self, cpu: &[Heads], dml: &[Heads], n: usize) -> Result<()> {
        ensure!(
            cpu.len() == n && dml.len() == n,
            "候选数量错误，期望 {n} 行"
        );
        for (a, b) in cpu.iter().zip(dml) {
            self.rows += 1;
            self.max_abs_logits = self.max_abs_logits.max(max_abs(a.logits, b.logits));
            self.max_abs_hud_logits = self.max_abs_hud_logits.max(max_abs(
                a.hud_logits.context("CPU 缺少 hud_logits")?,
                b.hud_logits.context("DirectML 缺少 hud_logits")?,
            ));
            for near_hud in [false, true] {
                if keep(a.selected(near_hud)) != keep(b.selected(near_hud)) {
                    self.decision_mismatches += 1;
                }
            }
        }
        Ok(())
    }

    fn passed(&self) -> bool {
        self.rows > 0
            && self.max_abs_logits < LIMIT
            && self.max_abs_hud_logits < LIMIT
            && self.decision_mismatches == 0
    }
}

fn parity(cpu: &mut CandidateClassifier, dml: &mut CandidateClassifier) -> Result<Comparison> {
    let mut comparison = Comparison::default();
    for n in CASES {
        let batch = samples(n);
        let a = cpu.infer_raw(batch.clone(), n)?;
        let b = dml.infer_raw(batch, n)?;
        ensure!(
            cpu.input_batch_size == n.max(FIXED_BATCH)
                && dml.input_batch_size == n.max(FIXED_BATCH),
            "错误的批次尺寸，候选数 {n}"
        );
        comparison.check(&a, &b, n)?;
    }
    Ok(comparison)
}

fn timings(times: &mut [f32]) -> Value {
    times.sort_by(f32::total_cmp);
    let pct = |p: usize| times[(times.len() * p).div_ceil(100) - 1];
    json!({"n": times.len(), "median_ms": times[times.len()/2], "p95_ms": pct(95),
           "p99_ms": pct(99), "max_ms": pct(100), "ge_2ms": times.iter().filter(|&&v| v >= 2.).count()})
}

pub(super) fn compare(path: &Path) -> Result<Value> {
    let mut cpu = model(path, "cpu")?;
    let mut dml = model(path, "directml")?;
    let mut comparison = parity(&mut cpu, &mut dml)?;
    let input = samples(FIXED_BATCH);
    let mut cpu_ms = Vec::with_capacity(ROUNDS * PAIRS);
    let mut dml_ms = Vec::with_capacity(ROUNDS * PAIRS);
    let mut rounds = Vec::new();
    let started = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
    for _ in 0..ROUNDS {
        let begin = cpu_ms.len();
        for i in 0..PAIRS {
            let run = |model: &mut CandidateClassifier| model.infer_raw(input.clone(), FIXED_BATCH);
            let (a, b) = if i % 2 == 0 {
                (run(&mut cpu)?, run(&mut dml)?)
            } else {
                let b = run(&mut dml)?;
                (run(&mut cpu)?, b)
            };
            cpu_ms.push(cpu.last_ms);
            dml_ms.push(dml.last_ms);
            comparison.check(&a, &b, FIXED_BATCH)?;
        }
        rounds.push(json!({"cpu": timings(&mut cpu_ms[begin..]), "directml": timings(&mut dml_ms[begin..])}));
    }
    let ended = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
    Ok(json!({
        "model": path.file_name().and_then(|name| name.to_str()), "release": !cfg!(debug_assertions),
        "timing": "Session::run", "input_nchw": [FIXED_BATCH,3,48,48],
        "input_f32": "((i * 31 + 7) % 251) / 250.0", "order": "AB BA",
        "started_unix_ms": started, "ended_unix_ms": ended,
        "cpu_intra_threads": CPU_THREADS, "inter_threads": 1,
        "startup_ms": {"cpu":cpu.startup_ms, "directml":dml.startup_ms},
        "cpu": timings(&mut cpu_ms), "directml": timings(&mut dml_ms), "rounds": rounds,
        "parity_cases": CASES, "strict_abs_limit": LIMIT, "comparison": comparison,
        "parity_passed": comparison.passed()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "需要 Windows DirectML、运行库和独显"]
    fn cpu_directml_raw_heads_and_decisions() -> Result<()> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("models/lastseen.onnx");
        let mut cpu = model(&path, "cpu")?;
        let mut dml = model(&path, "directml")?;
        let result = parity(&mut cpu, &mut dml)?;
        println!("{result:?}");
        assert_eq!(result.rows, CASES.into_iter().sum::<usize>());
        assert!(result.max_abs_logits < 1e-4);
        assert!(result.max_abs_hud_logits < 1e-4);
        assert_eq!(result.decision_mismatches, 0);
        Ok(())
    }
}
