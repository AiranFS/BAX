# BAX

[English](README.md) · **简体中文**

《Broken Arrow／断箭》的对局辅助工具。通过本机游戏日志识别对局，优先从游戏数据源获取玩家基础资料与战报，由 BATrace 补充缺失功能，并保存为本地长期记录。

**Windows x64 稳定版**包含对局悬浮窗、主窗口、托盘、计时提醒、玩家档案和战后分析。从 [GitHub Releases](https://github.com/JohnJinHM/BAX/releases/latest) 下载 Windows x64 安装包或便携版。

## experimental 实验分支

从 **我的战绩** 选择本人账号和日期，点某天、地图、专精或队友即可打开对应的比赛记录。本人排位包括本机日志和已归档战报中能确认本人参赛的对局，即使本机缺少这场日志也计入。按比赛号去重，胜率只用已判胜负的场次计算。

在 **比赛记录** 固定一场做对比，也可以从战报中的时间点进入回放。事件提前 10 秒暂停，书签直达记录时刻。CSV 导出完整筛选结果，保留比赛号；分享图默认隐藏身份、比赛号和私人笔记。**设置** 内可搜索使用引导、数据健康和轻量模式。

验收前先从托盘退出其他 BAX。独立 Debug 默认使用 `%LOCALAPPDATA%\BAX-Debug`，显式 `BAX_DATA_DIR` 和便携数据目录优先。[实验版验收清单与演示样例](docs/validation/experimental-checklist.md)

在「设置 → 语言」中可切换简体中文和 English。首次使用跟随系统语言，之后记住本机选择。主窗口、悬浮窗和回放一起切换。

## 功能

已经实现：

- 自动找到游戏日志，区分 1.3.0 录像播放与实战重连。匿名选卡时悬浮窗保持收起，加载时随日志显示已连接昵称，正式名单到达后按队伍展示
- 每场比赛查询双方玩家的 ELO、等级、排名和排位战绩：先显示本地已有的资料，再刷新
- 本地保存玩家档案、ELO 变化和比赛名单，统计以前同场的次数；可以导入历史日志
- 推算正式开局时刻，与战报的误差在 2 秒以内；可以对照游戏画面手动校准
- 对局悬浮窗：主菜单默认在右下角显示日志状态。加载名单默认在排位和未知模式靠右，自定义和 PvE 靠左，局内在游戏计分栏右侧显示对阵，展开查看计时与提醒，赛后摘要在右下向上展开。位置根据游戏窗口换算，无需截图。解锁后拖动标题栏，四个阶段分别记住位置。在「设置 → 悬浮窗」可选择菜单和加载位置、分阶段缩放、重置位置或切换为自由侧栏。
- 计时提醒：按正式开局后的时间点响铃并闪烁，每场每条只提醒一次
- 玩家页可按昵称、游戏内 ID 或 Steam64 搜索 BATrace 玩家。打开搜索结果后会保存该玩家，并刷新资料和最近 20 场战报。日志收录的玩家首次查询战局前会显示提示。可在档案昵称旁收藏玩家，或在档案中写备注、查看 ELO 历史和作战偏好。雷达图基准可在设置中调整，详见[统计口径](docs/reference/battle-analytics.md)。
- 比赛结束后可查看本局专精。个人页按已归档战报统计专精场次。专精与空军情报共用敌方历史战报，每局最多向 STB 补取 25 份，见[统计口径](docs/reference/player-specializations.md)。
- 在设置中开启「展示实验性功能」后，可在「玩家信息显示 → 悬浮窗」勾选「空军预测」。开启后，部署阶段根据对手历史战报预测首波数量、机型和挂载概率；开战后切换后续机型，优先展示反辐射、对地及远距空空挂载，单列 R-37 / AIM-174。整局保留核弹数量预估并暂停对局内自动收起。每型最多列两种实战挂载的图标、数量和名称，反辐射武器标橙；多余种类显示为「+N」，悬停或点击可看完整组合。窗口画面采集、顶部计分栏、战况提醒和己方冷却已暂时停用。「设置 → 悬浮窗 → 赛后展示」可单独关闭。
- 自定义与 PvE：按实际人数显示双方与旁观者，见[模式识别](docs/reference/match-modes.md)
- 安装版默认在后台下载签名更新，游戏关闭后随 BAX 退出静默安装。设置中可关闭自动更新或立即更新并重启。见[发布指南](docs/guides/releases.md)
- 战后分析提供双方对比、累计净出兵与损失曲线、存续时间和出兵批次。出兵分布与补给消耗树图可下钻至单位型号，补给往来图可对照队友间使用和提供的补给量。
- 「对局回放」可直接打开 `.replay.zip` 文件，也可从战报下载、播放本场回放。从玩家档案打开时，会沿用该玩家的观察视角。
- 主窗口：完整的玩家资料表、提醒与校准、设置；托盘菜单与全局快捷键（默认 Ctrl+Alt+B 显示或隐藏、Ctrl+Alt+L 锁定或解锁）
- 外观默认使用「断箭」，另有「经典」「热成像」「轨道」「任务简报」「信号框」，调整颜色、字号与间距。悬浮窗可调整宽度、拖动吸附屏幕边缘，主窗口记住位置与大小。
- 数据源状态：设置中手动查询各接口的可用性、响应时间和检查时间

玩家单字标签、判定规则与 STB 历史战报见 [ADR-0016](docs/adr/0016-player-labels-and-stb-history.md)。

## 数据来源

| 来源 | 用途 |
|---|---|
| 本机 GameLogs | 识别对局、阶段、正式名单、本机队伍与比赛结束 |
| `api.brokenarrowgame.tech` | 优先获取已知玩家 ID 的基础资料、近期比赛 ID 和部分累计统计 |
| `s3.brokenarrowgame.tech` | 读取完整战报，包括比赛结果、玩家统计和单位挂载。缺失的敌方历史战报也从这里补取 |
| [BATrace](https://bot.batrace.top/) | 提供社区标记、昵称搜索和单位／专精目录 |

BAX 在本机转换字段、合并缺失资料，复用缓存并合并重复请求；各来源分别处理限流和故障暂停。网络失败时保留已有玩家资料和已归档战报。加载时日志给出数字 ID 即可预取资料，仅有昵称时只展示昵称。

目前已验证玩家基础资料及排位、自定义战报。累计价值等统计字段仍需要补充源，PvE 战报覆盖情况尚未确认；接口的正式配额与服务承诺也未确认。可以在**设置 → 数据源 → 查询数据源状态**查看当前检查结果。字段映射与缓存规则见[数据源参考](docs/reference/batrace-api.md)，样本和限制见[兼容性验证](docs/validation/upstream-api-compatibility.md)。

## 技术栈

Rust 后台，SQLite 本地存储，Tauri 桌面外壳，Vue 3＋TypeScript 前端，目标平台为 Windows。选型见 [ADR-0001](docs/adr/0001-desktop-stack.md) 与 [ADR-0006](docs/adr/0006-frontend-stack.md)。

## 试用

需要 Rust 1.88 或更新版本、MSVC 生成工具和 Node.js 22.12 或更新版本，详见[开发指南](docs/guides/development.md)。

```powershell
pwsh -File scripts/build.ps1 -Mode Dev
cargo build --release -p bax-cli
.\target\release\bax.exe logs import   # 可选：导入历史日志，用于统计以前同场的次数
.\target\debug\bax-app.exe # 启动桌面应用，常驻托盘
```

不需要窗口时，`.\target\release\bax.exe run` 在命令行里显示同样的信息。

**设置 → 数据** 可以打开当前目录、导出单个 `.db` 备份，或在新电脑上从备份迁入。备份含玩家档案、备注、比赛记录、战报和设置，请妥善保管。迁入会重启并整库替换，原库自动备份为 `bax-before-import-*.db`。只使用可信备份。

**更改存储路径** 会复制长期库到选定的空文件夹并重启，保留旧目录。回放文件、临时缓存和诊断日志留在原处。原始目录下的 `storage-path.json` 记录新位置，需保留；若目标盘离线，请先重新连接。

安装版数据默认保存在 `%LOCALAPPDATA%\BAX`，便携版双击程序或启动脚本均使用程序旁的 `data` 目录。迁移前退出 BAX，将完整的 `data` 放到新程序旁，或用 `BAX_DATA_DIR` 指定其位置。升级已有数据库结构前，BAX 会在数据目录保存对应旧版本的备份（如 `bax.db.v7.bak`）。回到旧版时需使用对应版本的备份。

## Windows 构建

```powershell
pwsh -File scripts/build.ps1 -Mode Dev       # 独立 Debug EXE
pwsh -File scripts/build.ps1 -Mode Portable  # 便携 ZIP
pwsh -File scripts/build.ps1 -Mode Installer # NSIS 安装包
```

构建依赖、产物位置和增量构建方法见[打包指南](docs/guides/packaging.md)。

## 文档

| 文档 | 内容 |
|---|---|
| [项目规划](docs/planning/project-plan.md) | 范围、数据来源、技术方案与推进顺序 |
| [总体架构](docs/architecture/overview.md) | 模块、数据流、仓库结构 |
| [架构决策记录](docs/adr/README.md) | 关键决定及其理由 |
| [可行性验证](docs/validation/README.md) | 五项验证的进度与记录 |
| [开发指南](docs/guides/development.md) | 环境、构建、测试与命令行工具 |
| [文档索引与约定](docs/README.md) | 文档放在哪里、怎么写、何时更新 |
| [协作约定](CONTRIBUTING.md) | 分支、提交与版本 |

## 致谢

- BA-ELO-Overlay 作者 [零壹ZERONE](https://space.bilibili.com/501523106)（哔哩哔哩）：BAX 以 BA-ELO-Overlay 为基础重新实现，日志识别、玩家查询和悬浮窗都从它起步。
- [BATrace](https://bot.batrace.top/) 数据站：提供玩家资料、战报和单位目录，BAX 的早期验证和补充数据都依靠它。
- [VRCX](https://github.com/vrcx-team/VRCX)：灵感来源，玩家档案、备注与历史记录的组织方式受它启发。

## 来源与许可

BAX 采用 MIT 许可，见 [LICENSE](LICENSE)。

BAX 以 BA-ELO-Overlay 原型为基础重新实现，已取得原作者同意。原型同样采用 MIT 许可。原型、游戏素材与字体的来源与许可声明见 [NOTICE.md](NOTICE.md)。
