# BAX experimental Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 在独立 Debug 串通本人趋势、比赛检索、战报复盘和长期数据维护。
**Architecture:** SQLite 存原始事实与备注，Rust 按同一过滤条件分页和聚合；Vue 用统一回退栈连接七页。仅在主窗口按需加载图表与回放，所有写操作通过现有 IPC。
**Tech Stack:** Rust 1.88、rusqlite 0.40、Tauri 2.11、Vue 3、TypeScript、ECharts、现有 ReplayViewer。
**Spec:** [设计](../specs/2026-12-16-experimental-design.md)

## Global Constraints

- 仅在 experimental；保留正式版和原 WIP；无发布、外部上传、#16 改动或新检测规则。
- 中文文档、简中/英文 UI、全部 6 套皮肤。保留显式数据路径、便携版、单场自定义/PvE；默认统计只计本人可确认排位，包括本人参赛的纯远端已归档战报，按比赛 ID 合并本机日志去重；所有下钻、翻页、汇总、导出与观察者视角一致。
- 遵守 CLAUDE.md；ts-rs 用 npm run bindings 生成。临时库与虚构数据；当前分支逐任务按路径提交。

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

### Task 3: 个人战绩和比赛工作区
- [ ] `tests/study.test.mjs` 测 `assert.deepEqual(restoredFilter, originalFilter)`、跨日、延期响应、空样本和 CSV 注入；先跑 `node --test tests/study.test.mjs` 看失败。
- [ ] `src/main/navigation.ts`、`MainApp.vue`、`CareerPanel.vue`、`HistoryPanel.vue`、`src/dev/mock.ts`、`src/i18n/en.json`：消费 Task 2 接口；远端战报标明来源，打开战报补齐本人视角；新增 career 页、样本下钻、日期/分类趋势、共同战绩、连续记录、筛选、摘要、收藏备注、复制、全量 CSV、两场对比和默认匿名的本地分享图，保留旧入口。验证上一步测试和 `npm run typecheck`，提交 `feat(ui): 独立战绩页与历史数据探索`。

### Task 4: 定点回放与笔记
- [ ] `tests/review.test.mjs`：`assert.equal(leadIn(4),0); assert.equal(leadIn(27),17)`，空时刻、窗口边缘、对局切换与书签无提前量。运行 `node --test tests/review.test.mjs` 看失败。
- [ ] `src/main/ReportView.vue`、`EChart.vue`、`ReplayPanel.vue`、`MatchReplayView.vue`、`navigation.ts`：`ReplayTarget.atSeconds?: number`；曲线/明细定位，viewer.load 成功后 seek 并暂停。排序可核对的变化区间、框选/时间段统计；Task 2 书签、笔记导出和回退恢复。复测含 `tests/report-refresh.test.mjs`，提交 `feat(review): 战报定点复盘与书签`。

### Task 5: 标签依据与数据健康
- [ ] `crates/bax-engine/src/session.rs` 和 `crates/bax-store/src/study.rs` 验证 `assert_eq!(evidence.len(),1)`（同场更新）、旧标记与补取排除已取消/已完成/未结束。跑 `cargo test -p bax-engine -p bax-store` 看失败。
- [ ] 经现有命令层、`PlayerDetailView.vue`、`SettingsPanel.vue` 显示已有标签来源说明、对应对局和时间，沿用隐藏偏好；存储概况与按需、有限量重试，保留限流。复测并提交 `feat(data): 标记依据与长期库健康`。

### Task 6: 设置、引导与轻量模式
- [ ] 在 `tests/preferences.test.mjs` 测 `assert.equal(restored.seq,latest.seq)`、设置关键字、首次跳过；`node --test tests/preferences.test.mjs` 看失败。
- [ ] `src/main/SettingsPanel.vue`、`MainApp.vue`、`src/shared/engine.ts`、`src-tauri/src/app.rs`、`crates/bax-engine/src/diag/mod.rs`：分组检索、首次向导和预览；只合并隐藏主窗口的重复更新，保留提醒，恢复时拿最新快照；资源与耗时采样有界、脱敏。回归 UI 和诊断，提交 `feat(settings): 快速设置、轻量运行和引导`。

### Task 7: 集成验收与 Debug
- [ ] `tests/i18n.test.mjs`、`tests/skins.test.mjs`、浏览器实测核心流程，检查 `scrollWidth <= clientWidth` 和键盘、双语、大字、无数据、请求失败。核对版本同步和迁移测试。
- [ ] 更新 `README.md`、`README.zh-CN.md`、`docs/planning/next-steps.md`、`docs/validation/experimental-checklist.md`。记录实测与手工项，不预勾用户项。
- [ ] `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets`、`cargo test --workspace --locked`、`npm run typecheck`、`npm run test:ui`、`pwsh -File scripts/build.ps1 -Mode Dev -SkipNpmInstall`。确认 EXE、watcher、内置前端和隔离数据根；提交 `docs: 补充实验版验收与实测`，保留本地分支。
