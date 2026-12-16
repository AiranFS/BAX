# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Users

在 Windows 上玩《Broken Arrow／断箭》的玩家。对局中关注当前比赛、名单和提醒；赛后希望找到影响表现的具体对局和时刻。

## Product Purpose

从长期战绩追到比赛列表，再从单场战报进入同一场回放。统计要说清样本和来源，打开明细后可以回到原来的上下文。

## Operating Context

BAX 使用 Tauri 与 WebView2，主窗口和游戏悬浮窗分别工作。应用在托盘常驻。简体中文和英文界面，内置皮肤、字号和密度设置。历史数据来自本机游戏日志和已归档的战报。

## Capabilities and Constraints

以本人账号为战绩视角；仅有远端战报但可确认本人参赛的记录也要收录，按比赛号去重。玩家查询保留他人视角。缺失数据与真实零值分开表达。长期数据、书签和个人备注在本机保存。导出与分享由用户主动操作。

## Evidence on Hand

[数据口径](docs/reference/match-modes.md)与[皮肤变量](docs/reference/skins.md)随项目维护。[开发预览](docs/guides/development.md)使用虚构数据。
