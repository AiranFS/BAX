import { computed, ref, watch } from "vue";
import type { Snapshot } from "../../shared/bindings/Snapshot";

const sections = [
  ["language", "general", "语言 language english 中文 简体 英文"],
  ["startup", "general", "随游戏启动与退出 启动与性能 自动 轻量模式 性能 后台 动画 autostart launch startup exit game lightweight mode performance background"],
  ["app-update", "general", "应用更新 自动更新 检查更新 下载 安装 版本说明 发布页 update version release automatic install download"],
  ["hotkeys", "overlay", "快捷键 热键 显示 隐藏 锁定 解锁 悬浮窗 keyboard shortcuts hotkeys overlay lock toggle"],
  ["overlay-window", "overlay", "悬浮窗 窗口 布局 锁定 解锁 显示 隐藏 吸附边缘 游戏画面采集 对局中的布局 游戏自适应 自由侧栏 分阶段缩放 重置全部位置 游戏主菜单 准备状态下方 菜单位置 加载名单 加载位置 部署与战斗 赛后摘要 顶部计分栏 overlay hud window lock snap layout capture adaptive free sidebar stage scale reset positions menu loading battle summary"],
  ["overlay-layout", "overlay", "悬浮窗 窗口宽度 尺寸与外观 缩放 背景不透明度 透明度 渐变 overlay hud window width size scale opacity transparency fade"],
  ["overlay-behavior", "overlay", "悬浮窗 自动展开与收起 随比赛阶段展开与收起 准备剩余秒数 赛后展示 动效 overlay hud expand collapse animation postmatch"],
  ["overlay-alerts", "overlay", "悬浮窗 提醒时 声音 响铃 显示被隐藏的悬浮窗 overlay hud alert sound"],
  ["player-display", "players", "玩家信息显示 悬浮窗 评级 标签 曾标记 历史标签 单位偏好 昵称 封禁监测 batrace elo players display overlay rating tags badges bans"],
  ["radar", "players", "玩家雷达图基准 校准 players radar baseline calibration"],
  ["skin", "appearance", "外观 皮肤 主题 断箭 经典 热成像 轨道 任务简报 信号框 appearance skin theme broken arrow classic thermal ironbow orbital mission briefing signal frame"],
  ["colors", "appearance", "外观 颜色 对比度 appearance color contrast"],
  ["report-colors", "appearance", "外观 颜色 比赛记录玩家配色 自定义配色 appearance color player report history"],
  ["replay-colors", "appearance", "外观 颜色 回放与轨迹图配色 回放配色 导入颜色代码 appearance color replay timeline import"],
  ["type", "appearance", "外观 文字 字号与间距 字体 大小 密度 恢复默认 appearance font size spacing density reset"],
  ["logs", "data", "游戏日志 目录 路径 导入日志 历史日志 自动定位 game logs gamelogs folder path directory import history"],
  ["data-health", "data", "数据健康 记录 缺报 缺失战报 补取 队列 取消 缓存 data health reports missing retry queue cancelled cache"],
  ["data-storage", "data", "数据存储与备份 存储路径 文件夹 备份 导出 迁入 data storage backup folder path export import restore"],
  ["sources", "data", "数据源 接口 请求 状态 stb batrace api data sources requests status"],
  ["diagnostics", "data", "诊断日志 导出诊断包 记录档位 diagnostics logs export"],
  ["experimental", "general", "展示实验性功能 experimental features"],
] as const;
type Group = "all" | typeof sections[number][1];
type Section = typeof sections[number][0];

export function findSettings(group: Group, query: string, experimental = false) {
  const words = query.trim().toLowerCase().split(/\s+/);
  const visible = new Set<Section>();
  for (const [id, category, keywords] of sections) {
    if (group !== "all" && category !== group) continue;
    const text = experimental && id === "player-display" ? keywords + " 空军预测 air prediction forecast" : keywords;
    if (words.every(word => text.includes(word))) visible.add(id);
  }
  return visible;
}

export function usePreferences(experimental: () => boolean) {
  const page = ref<Group>("general");
  const query = ref("");
  const searching = computed(() => query.value.trim() !== "");
  const scope = ref<Group>("all");
  watch(searching, () => { scope.value = "all"; }, { flush: "sync" });
  const group = computed({
    get: () => searching.value ? scope.value : page.value,
    set: (value: Group) => {
      if (searching.value) scope.value = value;
      else page.value = value;
    },
  });
  const visible = computed(() => findSettings(group.value, query.value, experimental()));
  function reset() {
    page.value = "general";
    query.value = "";
  }
  return { group, query, visible, reset };
}

/** 旧版没有引导标记；已有设置、提醒或比赛时，保留手动入口。 */
export async function shouldOpenGuide(snapshot: Snapshot, mode: "manual" | "auto", history: () => Promise<unknown[]>) {
  if (mode === "manual") return true;
  if (snapshot.selfId != null || snapshot.current || snapshot.replay || snapshot.reminders.length || Object.keys(snapshot.ui).length) return false;
  try { return (await history()).length === 0; }
  catch { return false; }
}
