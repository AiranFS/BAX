# 标牌三分类训练

从仓库根运行。需要项目的前端依赖、Chrome（可通过 CHROME 指定）、Python 3.13、PyTorch 2.7.1 CUDA、NumPy 2.2.6、Pillow 12、ONNX 1.18 与 protobuf 5。已有依赖可直接复用，缺少 ONNX 时在本地目录安装。

~~~powershell
New-Item -ItemType Directory -Force .local/vision/tmp | Out-Null
$env:TMP=$env:TEMP=(Resolve-Path .local/vision/tmp).Path
python -m pip install --target .local/vision/pydeps --no-cache-dir --no-compile --only-binary=:all: --disable-pip-version-check --no-deps onnx==1.18.0 'protobuf>=5,<6'
$env:PYTHONPATH=(Resolve-Path .local/vision/pydeps).Path
node extensions/lastseen/training/preview.mjs
python -B -u extensions/lastseen/training/train.py --variant dual
~~~

预览只读取 dev/overlay.html 虚构数据。先核对 .local/vision 中 train.png 为计时条、test.png 为展开阵容，均为 1100×740。若预览布局变化，应同步修订 synth.py 内的裁块。禁止替换成对局截图。训练会重写 extensions/lastseen/models/lastseen.onnx，权重检查点与 metrics.json 仅留本地。

## 双头单图架构（base + hud → merge.py）

- **主分支 `base`（v1，`logits`）**：33,600 合成训练 / 5,040 独立合成验证（准确率 99.66%，深紫 `#8000FF` 误判 0/240，151,241 B，SHA256 `28b54662…`），负责全画面常规标牌与背景终审。
- **顶栏遮挡分支 `hud`（v2，`hud_logits`）**：62,400 合成训练 / 8,880 独立合成验证（准确率 99.58%，6 个友军槽含深紫误判 0，151,241 B，SHA256 `b26887c4…`），额外加入程序合成头像窄缝、侧边覆盖、计分栏与纯 HUD 负例；仅当候选位于屏幕顶部 HUD 带（`cy < 0.135 * H`）、主分支未判敌、且 `hud_logits` 敌军后验概率 ≥ 90% 时补判为敌。
- **单图合并 `merge.py`**：共享同一个 `rgb [N,3,48,48]` 输入输出 `logits` 与 `hud_logits`，总大小 **302,613 B（< 500 KB）**，SHA256 `e7c022200868934c7b94037686d8fb280a7c457d7e89a67fbe095682c1fade87`，推理端同时向下兼容单输出 `logits` 模型。

合成器按 src/replay/unit-labels.ts 的 56×44 局部坐标组合 unit-label-assets 中的底板、边框、血条、状态与剪影，另加载 public/unit-icons。所有剪影透明度缩至 52×27，以余弦相似度至少 0.975 的连通分量分组。地图按目录排序每五张留一张验证。训练与验证各使用单独的随机种子与虚构浮窗场景。除浮窗外，地形来自仓库地图，火光、尾迹、建筑、计时、占点和顶部 HUD 等干扰由程序模拟。各组共享渲染规则，无法据此估计真实场景的候选召回或整图误报率。

单卡 RTX 3090 固定随机种子 8513，禁止 TF32 并启用 cuDNN 确定性，各训练 12 轮。独立复训已逐字节复现 `v1`（`28b54662…`）与 `v2`（`b26887c4…`）。全部参考图、高难图与实拍样本仅用于冻结后的离线端到端评测，不参与训练或拟合。
