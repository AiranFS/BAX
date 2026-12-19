# 来源与许可声明

## Broken Arrow 单位图标

空军预测的挂载剪影（`public/ui-icons/air/forecast-loadouts.png`）来自本地 BA-DeckEditor 的游戏武器及弹药 HUD 图标，权利归游戏原权利人所有。挂载分类表和图标索引由 BA-Units 的 1.5.0.1 数据离线生成。

`public/spec-icons/` 原样复制自本地 BA-DeckEditor 的专精图标；ID 与单位可用性映射来自 BA-Units 1.2.2.1 的 Specializations / SpecializationAvailabilities 表。图标权利归游戏原权利人，不属于 MIT 许可范围。

`public/unit-icons/` 与回放剪影图集 `src/replay/caption-icons.webp` 的单位缩略图来自用户本地 BA-DeckEditor 项目已提取的游戏资源；`src/main/unit-icons.json` 的名称与 ID 映射由 BA-Units 的 Units 表生成。导入脚本为 `scripts/import-unit-icons.mjs`，未复制这两个项目的实现代码。

信号框主题的湖区背景 `src/shared/skins/signal-lake.jpg` 来自 Steel Balalaika / Slitherine 的 [Broken Arrow: Baltic Battalion 商店截图](https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/4151720/6980c7e9dd8627fad82df7ef449037563a19c85a/ss_6980c7e9dd8627fad82df7ef449037563a19c85a.1920x1080.jpg?t=1776680429)。

这些游戏美术资源的权利归原权利人所有，不属于 BAX 的 MIT 许可范围。图标按目录 ID 和名称核对，缺失或无法确认的名称使用兵种类别标记。

`public/ui-icons/back-to-base.png` 原样复制自本地 BATV 的游戏解包资源 `Assets/Prefabs/GUI/HUD/Images/ActionPanel/Order_BackToBase.png`，按透明度遮罩显示，用于已回收状态的右下角标记，同样不属于 MIT 许可范围。

`public/ui-icons/types/` 同样来自 BATV 游戏解包资源。原始路径逐项记录于 `scripts/import-unit-types.mjs`；图片原样复制，以透明度遮罩显示，不属于 BAX 的 MIT 许可范围。步战、运输和其他类别的文字与色条是 BAX 的展示补充。

## BA-ELO-Overlay

BAX 以 BA-ELO-Overlay 原型为基础重新实现，已取得原作者同意。原型采用 MIT 许可，版权声明为 `Copyright (c) 2026 BA-ELO-Overlay contributors`。

BAX 自身采用 MIT 许可（见 [LICENSE](LICENSE)）。BAX 中移植自原型或对其进行实质性改写的代码，同时受下面的许可条款约束，分发时须保留这份版权声明和许可声明。

### 移植登记

移植或实质性改写原型代码时，在这里登记。

| BAX 文件 | 原型来源（`src/ba_elo_overlay.py`） | 说明 |
|---|---|---|
| `crates/bax-gamelog/src/discovery.rs` | `_steam_library_dirs`、`find_game_logs` | 注册表与 `libraryfolders.vdf` 定位 Steam 库，候选目录与兜底路径 |
| `crates/bax-gamelog/src/parse.rs` | `LogWatcher` 及其正则 `RE_FIGHT`、`RE_CLIENT`、`RE_PLAYER`、`RE_PERSONA` | 改为按记录解析并带时间；保留空名字；增加生命周期、加载、场景就绪、结束与重连 |
| `crates/bax-gamelog/src/tail.rs` | `LogWatcher.run`、`_latest` | 按偏移量增量读取最新日志；改为按字节切行并处理截断与换文件 |
| `crates/bax-batrace/src/client.rs` | `fetch_json` | 接口路径、请求头、默认不走代理、检查返回的是 JSON |
| `crates/bax-engine/src/session.rs`、`config.rs` | `EloService`、`_warm`、`_fill_levels`，常量 `WORKERS`、`INFO_TIMEOUT` | 5 路并发、单人请求 8 秒超时、旧资料兜底、换局后丢弃旧结果、12 秒与 24 秒后重试 |
| `src-tauri/src/snap.rs`、`overlay.rs` | `_drag_end`、`_snap`、`_apply_dock`、`_work_area`，常量 `SNAP_PX` | 拖动松手后离工作区边缘 18 像素内贴边，改变大小时重新贴边；改为各条边分别判断，按显示器工作区与物理像素计算 |

## BriefingAtlas-Replay 设计预览

回放渲染器的几处写法参考本项目自己的回放设计稿 BriefingAtlas-Replay（本机设计目录，未入库）中 `preview/src/` 下的 three.js 预览，改写后放进 `src/replay/`；回放解码脚本先移植成 Python 导出工具，再改写成引擎里的 Rust 模块。独立查看器 BA-Replay 复制了 `src/replay/`，并把 Rust 模块移植成 TypeScript，在它自己的 NOTICE.md 里登记。

| BAX 文件 | 设计预览来源 | 说明 |
|---|---|---|
| `src/replay/trails.ts` | `tracks.js` | 轨迹截面的亮芯加柔光；改为四顶点加索引的四边形，所有轨迹一次绘制 |
| `src/replay/effects.ts` | `fire-flashes.js`、`effects.js` | 开火星芒与击毁圆环的片元写法；改为由事件时间直接求值，并改成实例化绘制 |
| `src/replay/objectives.ts` | `terrain.js`（`objectiveRim`） | 目标区亮边的几何；颜色改为 uniform，换归属不重建网格 |
| `crates/bax-engine/src/replay_scene.rs` | `replay_wire.py`、`full_match.py` | 回放格式 1 的记录解码与整场整理；经 Python 导出工具（已删除）改写为 Rust，补上开火记录、弹药分类、目标区占领、搭载时段和逐场时钟对齐 |

## Inter 字体

“断箭”皮肤的英文字体 Inter 来自 npm 包 `@fontsource-variable/inter`（5.3.0），woff2 文件随前端打包进应用。字体采用 SIL Open Font License 1.1，版权声明为 `Copyright 2016 The Inter Project Authors (https://github.com/rsms/inter)`；许可全文见该包的 `LICENSE`，也可在 https://openfontlicense.org 查阅。字体不属于 BAX 的 MIT 许可范围。

### 许可全文

```text
MIT License

Copyright (c) 2026 BA-ELO-Overlay contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Barlow Semi Condensed 字体

“热成像”皮肤的英文字体 Barlow Semi Condensed 来自 npm 包 `@fontsource/barlow-semi-condensed`（5.3.0），woff2 与 woff 文件随前端打包进应用。字体采用 SIL Open Font License 1.1，版权声明为 `Copyright 2017 The Barlow Project Authors (https://github.com/jpt/barlow)`；许可全文见该包的 `LICENSE`，也可在 https://openfontlicense.org 查阅。字体不属于 BAX 的 MIT 许可范围。

## Archivo 字体

“轨道”皮肤的英文字体 Archivo 来自 npm 包 `@fontsource-variable/archivo`（5.3.0），引入其中带宽度轴的 `wdth.css`，woff2 文件随前端打包进应用。字体采用 SIL Open Font License 1.1，版权声明为 `Copyright 2020 The Archivo Project Authors (https://github.com/Omnibus-Type/Archivo)`；许可全文见该包的 `LICENSE`，也可在 https://openfontlicense.org 查阅。字体不属于 BAX 的 MIT 许可范围。

## IBM Plex Mono 字体

“轨道”皮肤的等宽字体 IBM Plex Mono 来自 npm 包 `@fontsource/ibm-plex-mono`（5.3.0），引入 400、500 两个字重，woff2 与 woff 文件随前端打包进应用。字体采用 SIL Open Font License 1.1，版权声明为 `Copyright 2017 IBM Corp. All rights reserved.`；许可全文见该包的 `LICENSE`，也可在 https://openfontlicense.org 查阅。字体不属于 BAX 的 MIT 许可范围。

## 回放音效

回放音效包 `src/replay-soundbank/combat.ogg` 和 `smoke.ogg` 中的战斗、点选、占领、履带、旋翼与烟幕声由《Broken Arrow》的 UI、武器和单位音效采样加工或测音重合成。分类依据游戏的弹药、武器和底盘预设。相关素材权利归原权利人所有，不在 BAX 的 MIT 许可范围内。

## 回放视频导出

回放视频导出使用 Mediabunny 1.66.5 封装 MP4。该库采用 MPL-2.0。[源码与许可](https://www.npmjs.com/package/mediabunny/v/1.66.5)

## 回放地图资源

`public/replay-maps/` 由 `tools/replay-maps/` 的脚本从本机游戏安装导出并打包：地图底图（`minimap.jpg`）、地形高度网格与地表分类（`terrain-heights.bin`、`terrain-classes.png`）、目标区轮廓与开局布局（`map.json`），以及全部正式地图的房区建筑和大型地物（Airbase 收在 `terrain.glb`，高度场地图收在 `buildings.glb`）。道路网格（`roads.bin.gz`）取自游戏的道路、桥面和机场模型，未覆盖区域由地表分类补绘。道路网格与分类 SVG 沿用相同的素材权利归属。这些内容取自游戏文件，权利归原权利人所有，不属于 BAX 的 MIT 许可范围。

## 回放单位与弹药表

单位标签贴图和剪影图集（`src/replay/unit-label-assets/`）取自《Broken Arrow》1.5.0.1 的 GUI 资源包及 BA-DeckEditor 的单位剪影。血量和压制上限（`crates/bax-engine/src/replay_scene/status-limits.json`）取自 BA-Units 的游戏数据表。两项资源与 BA-Briefing 共用，权利归原权利人所有。

`crates/bax-engine/src/replay-tables.json` 由 BA-Units 的游戏 1.5.0.1 导出表（Units、Ammunitions）生成，更新命令为 `node scripts/import-replay-tables.mjs`。表里的英文名称与数值取自游戏数据，权利归原权利人所有。

## 战报改型目录

`crates/bax-core/src/unit-catalog/` 由 BA-Units 的游戏单位、改装、专精和本地化导出生成，更新命令为 `node scripts/import-unit-catalog.mjs`。名称与图标的处理规则参考 BA-DeckEditor 的 `src/deck/label.ts`，由 BAX 在 Rust 中实现。改型图标沿用上文的游戏素材来源与权利归属。
