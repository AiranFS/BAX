mod backends;
#[allow(unsafe_code)]
mod bench_live;
mod eval_dynamic;
mod eval_static;
use anyhow::{Context, Result, bail, ensure};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

fn read_image(path: &Path) -> Result<image::RgbaImage> {
    Ok(image::ImageReader::open(path)?
        .with_guessed_format()?
        .decode()?
        .to_rgba8())
}

pub fn run_eval(args: impl Iterator<Item = OsString>) -> Result<()> {
    let mut args = args.peekable();
    let mut image = None;
    let mut gt = None;
    let mut out = None;
    let mut dynamic = false;
    let mut compare_backends = false;
    let mut inference_backend = None;
    let mut live = None;
    let mut capture_only = false;
    let mut settings = crate::Settings {
        target_fps: 90,
        ..Default::default()
    };
    if let Ok(exe) = std::env::current_exe()
        && let Some(base) = exe.parent()
    {
        settings.model_path = base.join("models/lastseen.onnx");
    }
    if !settings.model_path.is_file() {
        settings.model_path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("models/lastseen.onnx");
    }
    while let Some(key) = args.next() {
        let arg = key.to_str().context("参数名应为 UTF-8")?;
        match arg {
            "--help" | "-h" => {
                println!(
                    "lastseen-eval --image FILE --gt FILE [--dynamic] [--model FILE] [--out FILE]
lastseen-eval --live [SECONDS] [--capture-only] [--backend dxgi|wgc] [--model FILE] [--out FILE]
lastseen-eval --compare-backends [--model FILE] [--out FILE]
静态、动态和实测均支持 --inference-backend auto|cpu|directml。
默认静态评测。--dynamic 可省略 --gt，--live 默认 20 秒。省略 --out 时仅向标准输出写 JSON。"
                );
                return Ok(());
            }
            "--image" => image = Some(PathBuf::from(args.next().context("缺少图片路径")?)),
            "--gt" => gt = Some(PathBuf::from(args.next().context("缺少标注路径")?)),
            "--out" => out = Some(PathBuf::from(args.next().context("缺少 JSON 路径")?)),
            "--model" => settings.model_path = PathBuf::from(args.next().context("缺少模型路径")?),
            "--inference-backend" => {
                inference_backend = Some(
                    args.next()
                        .context("缺少推理后端")?
                        .to_string_lossy()
                        .into_owned(),
                );
            }
            "--backend" => {
                settings.backend = args
                    .next()
                    .context("缺少采集后端")?
                    .to_string_lossy()
                    .into_owned()
            }
            "--compare-backends" => compare_backends = true,
            "--dynamic" => dynamic = true,
            "--capture-only" => capture_only = true,
            "--live" => {
                let seconds =
                    if let Some(value) = args.next_if(|v| !v.to_string_lossy().starts_with('-')) {
                        value.to_string_lossy().parse::<u64>()?
                    } else {
                        20
                    };
                ensure!(seconds > 0, "采样秒数须大于零");
                live = Some(seconds)
            }
            _ => bail!("未知参数 {arg}，查看 --help"),
        }
    }
    ensure!(
        !capture_only || (live.is_some() && settings.backend == "dxgi"),
        "--capture-only 仅适用于 --live 和 DXGI"
    );
    ensure!(
        !compare_backends || inference_backend.is_none(),
        "后端对照会同时运行 CPU 和 DirectML，参数互斥"
    );
    if let Some(backend) = inference_backend {
        settings.inference_backend = backend;
    }
    let cfg = settings.config()?;
    let value = if compare_backends {
        ensure!(
            live.is_none() && !dynamic && image.is_none() && gt.is_none(),
            "后端对照仅使用固定合成输入"
        );
        backends::compare(&settings.model_path)?
    } else if let Some(seconds) = live {
        ensure!(
            !dynamic && image.is_none() && gt.is_none(),
            "实测与离线参数互斥"
        );
        bench_live::run_live_benchmark(seconds, cfg, capture_only)?
    } else {
        let path = image.context("需要 --image、--compare-backends 或 --live，查看 --help")?;
        if dynamic {
            eval_dynamic::run_dynamic_eval_with_gt(
                &path,
                gt.as_deref(),
                &settings.model_path,
                &cfg.detector.inference_backend,
            )?
        } else {
            eval_static::run_static_eval(
                &path,
                &gt.context("静态评测需要 --gt")?,
                cfg,
                &settings.model_path,
            )?
        }
    };
    let json = serde_json::to_string_pretty(&value)?;
    if let Some(path) = out {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, &json)?;
    }
    println!("{json}");
    if compare_backends {
        ensure!(value["parity_passed"] == true, "两后端输出或判决超出容差");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comparison_requires_both_backends_and_synthetic_inputs() {
        for args in [
            ["--compare-backends", "--inference-backend", "cpu"],
            ["--compare-backends", "--image", "unused.png"],
        ] {
            let err = run_eval(args.into_iter().map(OsString::from)).unwrap_err();
            assert!(err.to_string().contains("后端对照"));
        }
    }
}
