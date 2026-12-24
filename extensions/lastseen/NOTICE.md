# 来源登记

## 原生视觉引擎移植

本扩展的原生 Rust 引擎取自本机只读参考工程 lastseen-rs，只移植原生计算与图形模块，保留原目录。common、capture、vision、tracker、overlay 以及静态、动态和实机评测文件头均保留来源注释。

- common 的来源为 crates/common，类型、地图预设和遥测。
- capture 的来源为 crates/capture，D3D11、DXGI Desktop Duplication、WGC 与窗口几何适配。
- vision 的来源为 crates/vision，D3D11 Compute Shader、候选几何、运动估计与小地图。
- tracker 的来源为 crates/tracker，多目标跟踪、渲染平滑和流水线。
- overlay 的来源为 crates/overlay，Direct2D 1.1 与 DirectComposition 绘制。
- eval 的来源为 crates/app/src/eval_static.rs、eval_dynamic.rs、bench_live.rs，不包含 crates/app 的 GUI 主入口。

## 本次扩展新增与调整

新增 lastseen::Settings / lastseen::Runtime 安全桥接契约、lastseen-eval 命令行、11 槽最近 RGB 判定、保留原始 RGB 的打包掩码、ort DirectML 动态批推理与几何回退、物理屏幕信息窗排除区、128 个运动估计脏区与膨胀、长遮挡重现验收。原生覆盖层不使用 WS_EX_LAYERED。Windows FFI 仅在 capture、overlay、vision/gpu_cs 和 eval/bench_live 中隔离，其余计算模块 forbid(unsafe_code)。

## 模型与验证数据

models/lastseen.onnx 由本任务的模型组生成，冻结 SHA256 为 28b54662f5a421dc6bec4f2d0bc3a731ad855fe3a54a0f6b8719010449255a35。参考图和标注来自只读历史素材及 .local/vision 的独立高难图，未将其复制进本扩展源码。
