# BAX experimental Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 在独立 Debug 串通本人趋势、比赛检索、战报复盘和长期数据维护。
**Architecture:** SQLite 存原始事实与备注，Rust 按同一过滤条件分页和聚合；Vue 用统一回退栈连接七页。仅在主窗口按需加载图表与回放，所有写操作通过现有 IPC。
**Tech Stack:** Rust 1.88、rusqlite 0.40、Tauri 2.11、Vue 3、TypeScript、ECharts、现有 ReplayViewer。
**Spec:** [设计](../specs/2026-12-16-experimental-design.md)

## Global Constraints

- 仅在 experimental；保留正式版和原 WIP；无发布、外部上传、#16 改动或新检测规则。
- 中文文档、简中/英文 UI、全部 6 套皮肤。保留显式数据路径、便携版、单场自定义/PvE；默认统计只计本人可确认排位，包括本人参赛的纯远端已归档战报，按比赛 ID 合并本机日志去重；所有下钻、翻页、汇总、导出与观察者视角一致。
- 遵守 CLAUDE.md；ts-rs 用 npm run bindings 生成。自动测试用临时库与虚构数据；用户已允许额外离线核对本机库的隔离副本；当前分支逐任务按路径提交。

## Review Focus

- 账号切换和旁观场次：本人样本隔离，未知结果和零分开。
- 过滤范围超过 100 条：分组、日期下钻和导出与完整样本匹配。
- 竞争请求与返回：最后一次选择生效、书签秒与毫秒一致。
- 旧库、多次写入和同局重复刷新：无丢备注、无重复证据，旧标记无伪造日期。
- 130% 字号、浅色主题、英语和隐藏窗口后恢复：控件可达，筛选及最新数据正确。

---

### Task 1: 隔离和基线
- [ ] 先在 `crates/bax-engine/src/config.rs` 测 `assert_ne!(debug_root,release_root)`，显式路径和便携目录优先，运行 `cargo test -p bax-engine config::tests` 观察缺口。
- [ ] 分开默认目录；核对 `src-tauri/src/data_transfer.rs` 一次迁入和回滚，`cargo test -p bax-app data_transfer` 回绿。记录基线，提交 `fix(debug): 隔离默认数据目录`。

### Task 2: 统一比赛查询与存储
- [ ] `crates/bax-store/src/study.rs`、`crates/bax-engine/src/study.rs` 写临时库测试：`assert_eq!(total,121); assert_eq!(rows.len(),100);` 叠加模式、时间 [from,to)、地图/专精/阵营、同场玩家关系、胜负、版本、回放、收藏、标签；重复保存和重开后书签、备注保留，统计隔离不同账号与旁观。先跑 `cargo test -p bax-engine -p bax-store study` 看失败。
- [ ] 在上述文件及 `store.rs`、`lib.rs`、`engine.rs`、`src-tauri/src/commands.rs`、`app.rs` 接通 `StudyFilter → StudyPage` 与 `StudyFilter → CareerSummary`、按 MatchId 读写 `MatchJournal`。记录明确的单排/组排或未知。统一投影、全量聚合后分页；测试本人远端战报、重复来源、他人比赛、缺失日期及本人队伍推导；生成绑定，接 `src/shared/engine.ts`。
- [ ] 跑同组测试与合成 100/1k/10k/50k 基准，记录查询和分页 P95；提交 `feat(study): 统一个人战绩与对局筛选`。

### Task 2b: 大库查询和反复编辑优化（按实测补充）
- [ ] `crates/bax-engine/src/study/tests.rs`：针对同一库另一个连接依次改 `ui.*`、备注/书签、玩家名、比赛、战报、名单、队列和本人 ID。用行为断言验证 UI 改动不重建全部比赛、编辑日志后标签/收藏立即可筛、归档或换人时不串数据。先跑 `cargo test -p bax-engine study` 复现。
- [ ] `crates/bax-engine/src/study.rs`、`crates/bax-store/src/study/` 和必要存储模块：缩小索引更新成本，优先复用大名单和专精推导，保证多连接一致性和受控内存。保留所有 IPC 接口和授权语义；同一账号个人/全部历史切换应尽量复用缓存。范围包括 `match_ratings` / `co_players` 经测量的档案慢查询。仅在实测收益足够时调整结构，禁止靠固定 TTL 交付旧数据。
- [ ] 合成万场库复测变更后首屏、收藏后过滤、切换与档案。目标热首屏 P95 < 100ms，档案本地读取 < 150ms；比对 v17 升级与多账号混合。复跑 fmt、Clippy、Rust 工作区，提交 `perf(study): 缩小战绩索引刷新范围`。

### Task 3: 比赛探索和共用导航
- [ ] `tests/study.test.mjs` 测 `assert.deepEqual(restoredFilter, originalFilter)`、跨日、分页、清除玩家范围、延期响应、组合筛选、草稿切换、收藏与保存失败。先跑 `node --test tests/study.test.mjs` 看失败。
- [ ] `src/main/navigation.ts`、`HistoryPanel.vue`、`ReportView.vue`、`src/main/study/`、`src/dev/mock.ts`、`src/i18n/en.json`：消费 Task 2 commands.studyPage、matchJournal/saveMatchJournal；导出 openStudyHistory(filter: Partial<StudyFilter>)（可选加比赛号），刷新/回退保留当前完整条件。保留原搜索、缺 ID 按需获取、玩家筛选、翻页与可见回放探测；展示来源与完整摘要。所有 Task 2 过滤维度可通过组合面板或列表上下文选择，复用同一日期与账号口径，操作可清空。将远端战报 StudyRow 的 selfId/selfTeam/map 合入详情与回放视角，保留指定观察者。
- [ ] 提供收藏、备注、标签、手动组排/单排/未知、复制 ID；CAS 遇冲突提示，保留草稿，保证书签字段安全。独立复用的 journal 访问逻辑供任务 4 使用。开发预览提供可交互的本地/远端演示集并包含空状态，复用后端数据模型。验证 `npm run test:ui` 和 `npm run typecheck`、默认与窄窗口。提交 `feat(history): 统一比赛筛选与收藏备注`。

### Task 3a: 真实库和高基数场景的性能回归
- [ ] `crates/bax-store/src/study.rs`、`crates/bax-engine/src/study/tests.rs`：先以合成战报测试旧库升级含缺省、缺失、零值、异常 JSON，以及有名单和无交集的玩家首次补档、改名、删除后检索；检查未改变的记录可复用。执行 `cargo test -p bax-engine -p bax-store study`，验证现有全量失效和索引代价。
- [ ] `crates/bax-store/src/study/index-ratings.sql` 及相邻存储模块：基于项目 bundled SQLite 的实测，缩短 v17 迁移，保留备份、异常数据处理、事务和现有接口。使用真实业务写入条件缩小姓名变更失效，避免补齐一人导致重建万场。尽量不扩大表结构，兼容已存在的 v19 实验库，迁移仅允许追加。
- [ ] `crates/bax-store/src/archive.rs`、`crates/bax-engine/src/session.rs`、`src/main/PlayerDetailView.vue` 等有证据的热点：复核五千名交替出现的同场者，保持完整性、顺序和同场去重，减少档案重复读取与长列表初始渲染开销。保留按需查看完整名单、交互与各语言。收益不足时记录具体取舍，禁止用截断、TTL、非事务备份或全库映射达标。
- [ ] 用合成样本复测高基数档案（热读 P95 目标 <150ms）、单个新玩家补档、筛选、混合账号与 v17/v19 升级；`cargo test --workspace --locked`、fmt、Clippy、如改 UI 则跑前端套件。提交 `perf(archive): 加快大库升级和档案刷新`。真实库复核由控制者独立执行。

### Task 3b: 独立我的战绩
- [ ] `tests/career.test.mjs` 覆盖 `assert.equal(drill.accountId, summary.filter.accountId)`、本地今天在内的 7/30/90 天和全部、回退保持分类、平局不进分母、缺失 ELO 和真零区别。先跑 `node --test tests/career.test.mjs` 看失败。
- [ ] `src/main/navigation.ts`、`MainApp.vue`、`CareerPanel.vue`、`src/main/career/`、`src/dev/mock.ts`、`src/i18n/en.json`：新增独立 career 页，放在对局和历史中间。用 commands.careerSummary 显示账号和覆盖、胜负与平、净 ELO/峰值、连胜负、近期走势、每日战绩与收益、个人表现；地图、阵营、专精、版本、队友、组排和日期均通过 Task 3 openStudyHistory 精确下钻；最近比赛可打开、本人档案可互访。保留未知状态、显示真实样本和缺失说明。支持未识别账号、无样本、仅远端、双语、6 主题与 130% 字号、键盘交互及等价文本。验证 `npm run typecheck`、`npm run test:ui`、六主题桌面截图和窄窗。提交 `feat(career): 独立个人战绩与分组趋势`。

### Task 3c: 导出、对比与分享
- [ ] `tests/study-export.test.mjs` 覆盖 `assert.equal(exportedCount,121)`、Unicode、公式注入、引号换行、默认脱敏、缺少战报、两场视角与异步切换。先跑 `node --test tests/study-export.test.mjs` 看失败。
- [ ] `src/main/HistoryPanel.vue`、`CareerPanel.vue`、`src/main/study/`、`src/i18n/en.json`：用 commands.studyExport 导出完整筛选 CSV；支持同视角两场战报可读对比与清空、对比期间切换/返回。提供本地生成的战报分享图和所选战绩范围总结图，默认匿名，包含地图/总量、时间范围、胜负/样本与有据可查的指标，不输出私人标记。覆盖 WebView2 和普通预览页实际保存、取消、失败状态，导出逻辑复用给 Task 4。通过 `npm run test:ui`、`npm run typecheck`、实际打开下载物核对；提交 `feat(study): 双场对比与本地战绩导出`。

### Task 4: 定点回放与笔记
- [ ] `tests/review.test.mjs`：`assert.equal(leadIn(4),0); assert.equal(leadIn(27),17)`，空时刻、窗口边缘、对局切换与书签无提前量。运行 `node --test tests/review.test.mjs` 看失败。
- [ ] `src/main/ReportView.vue`、`EChart.vue`、`ReplayPanel.vue`、`MatchReplayView.vue`、`navigation.ts`：`ReplayTarget.atSeconds?: number`；曲线/明细定位，viewer.load 成功后 seek 并暂停。排序可核对的变化区间、框选/时间段统计；Task 2 书签、笔记导出和回退恢复。复测含 `tests/report-refresh.test.mjs`，提交 `feat(review): 战报定点复盘与书签`。

### Task 5: 标签依据与数据健康
- [ ] `crates/bax-engine/src/session.rs` 和 `crates/bax-store/src/study.rs` 验证 `assert_eq!(evidence.len(),1)`（同场更新）、旧标记与补取排除已取消/已完成/未结束。跑 `cargo test -p bax-engine -p bax-store` 看失败。
- [ ] 经现有命令层、`PlayerDetailView.vue`、`SettingsPanel.vue` 显示已有标签来源说明、对应对局和时间，沿用隐藏偏好；存储概况与按需、有限量重试，保留限流。复测并提交 `feat(data): 标记依据与长期库健康`。

### Task 6: 设置和引导
- [ ] 在 `tests/preferences.test.mjs` 测设置关键字、更新入口、首次跳过后重开和已用用户免打扰；`node --test tests/preferences.test.mjs` 看失败。
- [ ] `src/main/SettingsPanel.vue`、`MainApp.vue`、`src/main/settings/`、`src/shared/settings.ts`、`src/i18n/en.json`：分组检索、首次向导和预览；保留原有深链接与刻意隐藏的实验项。手动引导能再次打开，显式触发导入。验证双语六主题，重跑 `npm run test:ui`、`npm run typecheck`，提交 `feat(settings): 设置检索与首次引导`。

### Task 6b: 轻量运行与诊断
- [ ] `tests/efficiency.test.mjs` 测 `assert.equal(restored.revision,latest.revision)`、隐藏与恢复、重复订阅、提醒不中断；Rust 测定长采样无身份字段。先跑 `node --test tests/efficiency.test.mjs` 和诊断测试观察失败。
- [ ] `src/main/SettingsPanel.vue`、`src/shared/engine.ts`、`src/shared/useNow.ts`、`src-tauri/src/app.rs`、`crates/bax-engine/src/diag/mod.rs` 及必要同层模块：轻量模式合并不可见主窗口重复更新，减少无效轮询和动效，恢复时显示最新快照，保留关键提醒和日志。资源与耗时采样有界、脱敏，可从诊断包追踪。验证隐藏恢复、提示与原工作流。回归 UI 和诊断，提交 `perf(app): 轻量运行和有界诊断`。

### Task 7: 集成验收与 Debug
- [ ] `tests/i18n.test.mjs`、`tests/skins.test.mjs`、浏览器实测核心流程，检查 `scrollWidth <= clientWidth` 和键盘、双语、大字、无数据、请求失败。核对版本同步和迁移测试。
- [ ] 更新 `README.md`、`README.zh-CN.md`、`docs/planning/next-steps.md`、`docs/validation/experimental-checklist.md`。记录实测与手工项，不预勾用户项。
- [ ] `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets`、`cargo test --workspace --locked`、`npm run typecheck`、`npm run test:ui`、`pwsh -File scripts/build.ps1 -Mode Dev -SkipNpmInstall`。确认 EXE、watcher、内置前端和隔离数据根；提交 `docs: 补充实验版验收与实测`，保留本地分支。
