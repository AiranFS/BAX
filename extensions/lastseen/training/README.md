# 标牌三分类训练

从仓库根运行。需要项目的前端依赖、Chrome（可通过 CHROME 指定）、Python 3.13、PyTorch 2.7.1 CUDA、NumPy 2.2.6、Pillow 12、ONNX 1.18 与 protobuf 5。已有依赖可直接复用，缺少 ONNX 时在本地目录安装。

~~~powershell
New-Item -ItemType Directory -Force .local/vision/tmp | Out-Null
$env:TMP=$env:TEMP=(Resolve-Path .local/vision/tmp).Path
python -m pip install --target .local/vision/pydeps --no-cache-dir --no-compile --only-binary=:all: --disable-pip-version-check --no-deps onnx==1.18.0 'protobuf>=5,<6'
$env:PYTHONPATH=(Resolve-Path .local/vision/pydeps).Path
node extensions/lastseen/training/preview.mjs
python -B -u extensions/lastseen/training/train.py
~~~

预览只读取 dev/overlay.html 虚构数据。先核对 .local/vision 中 train.png 为计时条、test.png 为展开阵容，均为 1100×740。若预览布局变化，应同步修订 synth.py 内的裁块。禁止替换成对局截图。训练会重写 extensions/lastseen/models/lastseen.onnx，权重检查点与 metrics.json 仅留本地。

追加对照记录：第二版（追加程序合成 HUD 遮挡组）在冻结版检测器上将 shot1 静态召回提升至 2K 13/16、1080p 14/16（0 FP），但高难图由 0 FP 升至 1 FP，且 shot1 严格动态评测失败（3/5 场景未通过）；第三版独立合成准确率降至 90.62%。两者均仅保留在本地实验目录，仓库内脚本与最终交付模型均保持第一版（28b54662...），shot1 顶部 HUD 遮挡召回限制随验收记录保留。整图复测仍暴露误报或动态回归时不得用固定候选召回替代验收。

合成器按 src/replay/unit-labels.ts 的 56×44 局部坐标组合 unit-label-assets 中的底板、边框、血条、状态与剪影，另加载 public/unit-icons。所有剪影透明度缩至 52×27，以余弦相似度至少 0.975 的连通分量分组。地图按目录排序每五张留一张验证。训练与验证各使用单独的随机种子与虚构浮窗场景。除浮窗外，地形来自仓库地图，火光、尾迹、建筑、计时、占点和顶部 HUD 等干扰由程序模拟。各组共享渲染规则，无法据此估计真实场景的候选召回或整图误报率。

模型仅针对脚本所列顺序的十一色训练。以完整候选框中心为中心将宽高各乘 1.2，按输出像素中心最近邻采样，越界补零。输入 rgb 为 float32 RGB [N,3,48,48]，值域 [0,1]。输出 logits 为 [N,3]，顺序为敌、友、背景。按组记录最大值对应类别的计数。固定十二轮后验证，导出前对比 CUDA 与 ONNX 参考实现。真实截图、标注和检测结果须独立留存本机，整图验收由检测器完成。
