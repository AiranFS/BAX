# Adaptive Overlay Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkboxes for tracking.

**Goal:** 分阶段布局，保留完整资料的访问路径。
**Architecture:** Rust 提供前台游戏物理矩形和原生定位，Vue 依据比赛阶段与客户区计算形态和缩放，沿用名单、提醒与编辑逻辑。
**Tech Stack:** Tauri / Rust，Vue / TypeScript，Node test。
**Spec:** ../specs/2026-12-15-adaptive-overlay.md

## Global Constraints
不依赖 OCR；1920×1080 基准；保留手动位置和自由模式。独立分支，不发布。

## Review Focus
负坐标副屏、DPI 变化、拖动后更新、单边 PvE、断开后恢复，分别由下列测试覆盖。

### 1. Native geometry
- [x] 在 src-tauri/src/overlay/ 中先测物理坐标定位、缩放、拖动及复位，再接入 overlay.rs、commands.rs、app.rs、placement.rs。get_overlay_viewport 返回物理矩形或 null；fit_overlay 扩展可选 dock，briefing / battle / result；reset_overlay_docks 清空偏移。
- [x] cargo test -p bax-app overlay 验证原生行为，检查自由位置隔离。

### 2. Stage and display
- [x] tests/overlay-layout.test.mjs 先测阶段切换、断开、分辨率、单边名单和估算，src/shared/overlay-layout.ts 实现纯函数。
- [x] src/overlay/OverlayApp.vue 和 src/main/SettingsPanel.vue 接入新布局、锁定、缩放和设置，src/shared/engine.ts 对接命令。验证 npm run test:ui 和 npm run build。

### 3. Fixtures and review
- [x] 在 src/dev/mock.ts 提供普通、自定义、不对称 PvE 的加载、战斗和结算测试入口。以不同视口实测溢出、手动展开和提醒。
- [x] 审查分支差异，在本地提交通过的改动。
