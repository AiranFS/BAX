<script setup lang="ts">
import { locale, tr } from "../i18n/vue";
import { computed, defineAsyncComponent, nextTick, ref } from "vue";

import { useAppStatus, useSnapshot } from "../shared/engine";
import { errorNames } from "../shared/format";
import { logStatus } from "../shared/match-presentation";
import { useSkin } from "../shared/skin";
import HistoryPanel from "./HistoryPanel.vue";
import MatchPanel from "./MatchPanel.vue";
import SpecialNoticeDialog from "./SpecialNoticeDialog.vue";
import { canGoBack, currentTab as tab, goBack, openTab, tabs, type Tab } from "./navigation";
import PlayersPanel from "./PlayersPanel.vue";
import RemindersPanel from "./RemindersPanel.vue";
import ReplayPanel from "./ReplayPanel.vue";
import SettingsPanel from "./SettingsPanel.vue";
import SetupGuide from "./settings/SetupGuide.vue";

const settings = ref<InstanceType<typeof SettingsPanel>>();
const guide = ref<InstanceType<typeof SetupGuide>>();

const snapshot = useSnapshot();
const appStatus = useAppStatus();
useSkin(snapshot);
const dismissedVersion = ref<string | null>(null);
const updateVersion = computed(() => {
  const update = appStatus.value?.update;
  return !update?.automatic && update?.state === "available" && update.version !== dismissedVersion.value ? update.version : null;
});
async function openUpdate() {
  dismissedVersion.value = appStatus.value?.update.version ?? null;
  openTab("settings");
  await nextTick();
  await settings.value?.showUpdate();
}
const CareerPanel = defineAsyncComponent(() => import("./CareerPanel.vue"));
const LastSeenTab = defineAsyncComponent(() => import("./custom/LastSeenTab.vue"));
const panels = { lastseen: LastSeenTab, match: MatchPanel, career: CareerPanel, history: HistoryPanel, replay: ReplayPanel, players: PlayersPanel, reminders: RemindersPanel };
/** 导航与刊头上的页名；英文代号只在皮肤打开刊头时显示 */
const pages: Record<Tab, { title: string; code: string }> = {
  match: { get title() { return tr("当前对局"); }, code: "LIVE MATCH" },
  career: { get title() { return tr("我的战绩"); }, code: "RANKED STATS" },
  history: { get title() { return tr("比赛记录"); }, code: "MATCH LOG" },
  replay: { get title() { return tr("对局回放"); }, code: "REPLAY" },
  players: { get title() { return tr("玩家"); }, code: "PLAYER FILES" },
  reminders: { get title() { return tr("提醒与计时"); }, code: "TIMERS" },
  lastseen: { get title() { return locale.value === "en" ? "Last seen" : "最后目击"; }, code: "LAST SEEN" },
  settings: { get title() { return tr("设置"); }, code: "CONFIGURATION" },
};
const pageNumber = computed(() => String(tabs.indexOf(tab.value) + 1).padStart(2, "0"));

const logLine = computed(() => logStatus(snapshot.value?.log).text);

const apiLine = computed(() => {
  const api = snapshot.value?.api;
  if (!api) return "";
  if (api.inFlight + api.queued > 0) return tr("正在查询 {0} 人", api.inFlight + api.queued);
  if (api.lastError) return tr("上次查询失败：{0}", errorNames[api.lastError.kind]);
  return "";
});
</script>

<template>
  <div class="shell">
    <SpecialNoticeDialog />
    <SetupGuide ref="guide" />
    <nav>
      <div class="brand-row">
        <button type="button" class="back" :disabled="!canGoBack" :title="tr('返回上一页')" :aria-label="tr('返回上一页')" @click="goBack">
          <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.75" aria-hidden="true"><path d="M15 8H1.5m7-7-7 7 7 7" /></svg>
        </button>
        <div class="brand">BAX</div>
      </div>
      <button v-for="t in tabs" :key="t" :class="{ active: tab === t }" :aria-current="tab === t ? 'page' : undefined" @click="openTab(t)">{{ pages[t].title }}</button>
      <div class="status">
        <button v-if="appStatus?.update?.version && (!appStatus.update.automatic || appStatus.update.state === 'ready')" @click="openUpdate">{{ tr("新版本 {0}", appStatus.update.version) }}</button>
        <div :class="{ error: snapshot?.log.error }">{{ logLine }}</div>
        <div v-if="apiLine">{{ apiLine }}</div>
        <div v-if="snapshot?.archive.pending">{{ tr("{0} 场在等战报", snapshot.archive.pending) }}</div>
        <div v-if="appStatus?.update.currentVersion" class="build">BAX　v{{ appStatus.update.currentVersion }}</div>
      </div>
    </nav>
    <main>
      <div class="panel-content">
        <!-- 刊头只是装饰，页名已经在导航里；默认不显示（--bax-masthead） -->
        <header class="masthead" aria-hidden="true">
          <span class="mast-number num">{{ pageNumber }}</span>
          <span class="mast-title">{{ pages[tab].title }}</span>
          <span class="mast-code">{{ pages[tab].code }}</span>
          <span class="mast-geo">GEO　/　BALTIC<br>LAT　　 55 N<br>LON　　 19 E</span>
          <span class="mast-location"><strong>BALTIC</strong><br>UID 0x2fa8</span>
          <span class="mast-index">DB　 LOCAL<br>SYS　 BAX<br>PAGE　 {{ pageNumber }}</span>
          <span class="mast-rule"></span>
          <span class="mast-scale">IRONBOW<span>−40°C</span><span>+150°C</span></span>
        </header>
        <!-- v-else 会生成固定分支键；缓存必须按页签区分，避免档案和提醒共用实例。 -->
        <KeepAlive include="PlayersPanel,RemindersPanel">
          <SettingsPanel v-if="tab === 'settings'" ref="settings" @guide="guide?.open('manual')" />
          <component v-else :is="panels[tab]" :key="tab" />
        </KeepAlive>
      </div>
    </main>
    <aside v-if="updateVersion" class="update-toast" :aria-label="tr('应用更新')">
      <strong role="status">{{ tr("BAX {0} 可更新", updateVersion) }}</strong>
      <button type="button" :aria-label="tr('关闭更新提醒')" class="dismiss" @click="dismissedVersion = updateVersion">×</button>
      <span class="hint">{{ tr("当前版本 {0}", appStatus?.update.currentVersion) }}</span>
      <button type="button" class="primary" @click="openUpdate">{{ tr("查看更新") }}</button>
    </aside>
  </div>
</template>

<style scoped>
.update-toast { position: fixed; z-index: 10; right: 16px; bottom: 16px; max-width: calc(100vw - 32px); box-sizing: border-box;
  width: 280px; display: grid; grid-template-columns: 1fr auto; align-items: center; gap: 6px 16px; padding: 12px 16px;
  background: var(--bax-surface); border: 1px solid var(--bax-border); border-left: 3px solid var(--bax-accent);
  border-radius: var(--bax-radius-sm); box-shadow: 0 6px 24px #0005; }
.dismiss { justify-self: end; padding: 0; width: 28px; height: 28px; background: transparent; border: none; color: var(--bax-muted); font-size: calc(20px * var(--bax-font-scale)); }
.shell {
  /* 双行刊头、左栏分界和吸顶玩家名单共用同一高度。 */
  --mast-height: calc(var(--bax-mast-height) * var(--bax-font-scale));
  --mast-line: calc(var(--mast-height) * .815);
  display: grid;
  grid-template-columns: calc(var(--bax-nav-width) * var(--bax-font-scale)) minmax(0, 1fr);
  height: 100vh;
}

nav {
  /* 导航栏里的文字与控件改用导航栏自己的一套颜色；默认就是全局的那一套，皮肤可以做成深色侧板 */
  --bax-fg: var(--bax-nav-fg);
  --bax-muted: var(--bax-nav-muted);
  --bax-surface-2: var(--bax-nav-surface);
  --bax-border: var(--bax-nav-border);
  --bax-bad: var(--bax-nav-bad);
  display: flex;
  flex-direction: column;
  gap: calc(4px * var(--bax-density));
  padding: calc(16px * var(--bax-density)) 10px;
  background: var(--bax-nav-bg);
  color: var(--bax-fg);
  border-right: 1px solid var(--bax-border);
  box-shadow: var(--bax-nav-shadow);
  counter-reset: bax-nav;
  min-height: 0;
  overflow-y: auto;
}

.brand-row {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr);
  align-items: center;
  column-gap: 4px;
  padding-bottom: 12px;
  font-size: calc(var(--bax-brand-size) * var(--bax-font-scale));
  font-weight: 700;
  font-stretch: var(--bax-display-stretch);
  line-height: 1;
}
nav .back { display: grid; place-items: center; min-width: 30px; min-height: 30px; padding: 0; font: inherit; color: var(--bax-fg); }
.back svg { display: block; width: .75em; height: .75em; width: 1cap; height: 1cap; }
nav .back:hover:enabled { background: var(--bax-surface-2); }
.brand {
  padding: 0;
  text-box-trim: trim-both;
  text-box-edge: cap alphabetic;
  letter-spacing: var(--bax-brand-spacing);
  color: var(--bax-brand);
}

/* 皮肤可以在 BAX 字样下加一行说明，上沿带一条色带；--bax-brand-caption 为 none 时不生成 */
.brand-row::after {
  content: var(--bax-brand-caption);
  display: block;
  grid-column: 1 / -1;
  margin-top: 8px;
  padding-top: 11px;
  background: var(--bax-brand-ribbon);
  color: var(--bax-muted);
  font-family: var(--bax-mono);
  font-size: calc(9px * var(--bax-font-scale));
  font-weight: 500;
  line-height: 1.5;
  font-stretch: normal;
  letter-spacing: 0.12em;
  white-space: nowrap;
}

nav button {
  text-align: left;
  border: none;
  background: transparent;
  color: var(--bax-muted);
}

/* 导航项前的编号，--bax-nav-index 为 none 时不生成 */
nav > button {
  counter-increment: bax-nav;
  flex-shrink: 0;
}

nav > button::before {
  content: var(--bax-nav-index);
  margin-right: 0.75em;
  font-family: var(--bax-mono);
  font-size: 0.82em;
  letter-spacing: 0.04em;
  color: var(--bax-nav-index-color);
}

nav > button.active::before {
  color: var(--bax-nav-active-edge);
}

nav button.active {
  background: var(--bax-nav-active-bg);
  box-shadow: inset var(--bax-nav-active-edge-width) 0 0 var(--bax-nav-active-edge);
  color: var(--bax-fg);
}

.status {
  margin-top: auto;
  padding: 0 8px;
  font-size: calc(12px * var(--bax-font-scale));
  color: var(--bax-muted);
}

main {
  overflow: auto;
}

.panel-content {
  container: workspace / inline-size;
  padding: calc(20px * var(--bax-density)) calc(24px * var(--bax-density));
}

.masthead {
  display: var(--bax-masthead);
  align-items: baseline;
  gap: calc(14px * var(--bax-density));
  margin: 0 0 calc(18px * var(--bax-density));
  padding-bottom: calc(10px * var(--bax-density));
  border-bottom: 2px solid var(--bax-fg);
}

.mast-number {
  font-size: calc(44px * var(--bax-font-scale));
  font-weight: 800;
  font-stretch: var(--bax-display-stretch);
  line-height: 0.9;
  letter-spacing: -0.02em;
}

.mast-title {
  font-size: calc(22px * var(--bax-font-scale));
  font-weight: 700;
}

.mast-code {
  margin-left: auto;
  color: var(--bax-muted);
  font-family: var(--bax-mono);
  font-size: calc(10px * var(--bax-font-scale));
  font-weight: 500;
  letter-spacing: 0.16em;
  white-space: nowrap;
}

.mast-geo, .mast-location, .mast-index, .mast-rule, .build { display: none; }

/* 全宽导航项。窄窗口沿用顶部的横排导航。 */
@media (min-width: 651px) {
  @container style(--bax-nav-layout: rail) {
    nav { gap: 0; padding: 0 0 18px; overflow-y: auto; }
    .brand-row {
      min-height: calc(var(--mast-line) + 1px);
      padding: 0;
      margin-bottom: calc(13px * var(--bax-density));
      justify-content: center;
      grid-template-columns: auto auto;
      border-bottom: 1px solid var(--bax-divider);
    }
    .brand { font: italic 900 1em/1 "Inter Variable", sans-serif; text-shadow: var(--bax-brand-glow); }
    nav > button {
      position: relative;
      min-height: calc(45px * var(--bax-font-scale));
      padding-inline: 13% 6%;
      border-block: 1px solid transparent;
    }
    nav > button:lang(en) { font-family: "Barlow Semi Condensed", var(--bax-font); }
    nav > button:hover:not(.active) { background: var(--bax-row-hover); }
    nav > button.active {
      border-color: color-mix(in srgb, var(--bax-accent) 22%, transparent);
      font-weight: 600;
      box-shadow: none;
    }
    nav > button.active::after {
      content: "";
      position: absolute;
      inset: 7% auto 7% 0;
      width: var(--bax-nav-active-edge-width);
      background: var(--bax-value);
      box-shadow: var(--bax-nav-edge-glow);
    }
    .status { padding-inline: 12%; overflow-wrap: anywhere; }
    .status::before {
      content: "";
      display: block;
      height: clamp(0px, 100vh - 540px * var(--bax-font-scale), 90px);
      margin-block: 14px;
      background: var(--bax-nav-status-grid);
      mask-image: linear-gradient(transparent, #0008);
      border-bottom: 1px solid var(--bax-muted);
    }
    .build { display: block; margin-top: 6px; font: 0.92em var(--bax-mono); color: var(--bax-faint); }
  }
}

/* 双行刊头：背景铺到工作区两侧，正文保留自己的内边距。 */
@container style(--bax-masthead: grid) {
  .panel-content {
    --panel-inset: calc(17px * var(--bax-density));
    padding: 0 var(--panel-inset) var(--panel-inset);
  }
  .masthead {
    position: relative;
    isolation: isolate;
    overflow: hidden;
    grid-template-columns: auto 1fr;
    align-content: center;
    align-items: center;
    row-gap: 2px;
    min-height: var(--mast-height);
    margin: 0 calc(-1 * var(--panel-inset));
    padding: 0 2.6% calc(10px * var(--bax-font-scale));
    border: none;
    color: var(--bax-nav-fg);
    text-shadow: var(--bax-mast-text-glow);
  }
  .masthead::before {
    content: "";
    position: absolute;
    inset: 0;
    z-index: -1;
    background: var(--bax-mast-art) center / 100% 100% no-repeat;
    mask-image: linear-gradient(90deg, transparent 2%, black 22% 92%, transparent);
  }
  .mast-number {
    grid-row: 1 / 3;
    padding-right: calc(14px * var(--bax-density));
    border-right: 1px solid color-mix(in srgb, var(--bax-value) 50%, transparent);
    font: 500 calc(38px * var(--bax-font-scale))/.96 var(--bax-mono);
    font-variant-numeric: tabular-nums slashed-zero;
    letter-spacing: -.07em;
    color: var(--bax-value);
  }
  .mast-title { font-size: calc(19px * var(--bax-font-scale)); font-weight: 600; letter-spacing: .1em; line-height: 1.1; }
  .mast-title:lang(en) { font-family: "Barlow Semi Condensed", var(--bax-font); letter-spacing: .025em; }
  .mast-code { margin-left: 0; color: var(--bax-fg); font-size: calc(11px * var(--bax-font-scale)); }
  /* 标注锚点跟随底图，字形独立于刊头的宽高比。 */
  .mast-geo, .mast-location {
    display: block;
    position: absolute;
    font: calc(10px * var(--bax-font-scale))/1.35 var(--bax-mono);
    white-space: nowrap;
    text-shadow: none;
  }
  .mast-geo {
    top: 10%;
    left: max(26%, calc(215px * var(--bax-font-scale)));
    color: var(--bax-muted);
    font-size: calc(9px * var(--bax-font-scale));
    line-height: 1.25;
    opacity: .7;
  }
  .mast-location {
    left: 75.33%;
    top: 6%;
    padding-left: 14px;
    color: var(--bax-nav-fg);
    -webkit-text-stroke: 2px var(--bax-surface);
    paint-order: stroke fill;
    text-shadow: 0 0 5px var(--bax-surface);
  }
  .mast-location strong { color: var(--bax-value); font-size: 1.1em; }
  .mast-location::before {
    content: "";
    position: absolute;
    top: 7px;
    left: 0;
    height: calc(var(--mast-height) * .557 - 7px);
    width: 10px;
    border: solid var(--bax-value);
    border-width: 1px 0 0 1px;
  }
  .mast-index {
    display: block;
    position: absolute;
    top: 13%;
    right: 2.6%;
    text-align: right;
    color: var(--bax-muted);
    font: 10px/1.4 var(--bax-mono);
    letter-spacing: .07em;
    text-shadow: none;
  }
  .mast-rule {
    display: block;
    position: absolute;
    inset: var(--mast-line) 0 auto;
    height: 1px;
    background: var(--bax-mast-rule);
    box-shadow: var(--bax-mast-rule-glow);
  }
  .mast-rule::after {
    content: "";
    position: absolute;
    inset: -4px 2%;
    background: repeating-linear-gradient(90deg, currentColor 0 1px, transparent 1px 5.56%);
    opacity: .65;
  }
  @container workspace (max-width: 900px) {
    .mast-geo { display: none; }
  }
  @container workspace (max-width: 680px) {
    .mast-index, .mast-location { display: none; }
    .masthead::before { inset-inline: -12% -23%; mask-image: linear-gradient(90deg, transparent 18%, black 55%); }
  }
}

/* 铁虹刻度与山脊分层，窄窗口优先保留页名。 */
.mast-scale { display: none; }
@container style(--bax-panel-finish: ironbow) {
  .brand::after { content: "/"; color: var(--bax-accent); margin-left: 3px; }
  nav > button.active, nav > button.active::before { color: #ffda62; }
  .mast-geo, .mast-index, .mast-location { display: none; }
  .masthead::before {
    inset: 0 10% auto 19%;
    height: var(--mast-line);
    background-size: 100% 290%;
    mask-image: linear-gradient(90deg, transparent, black 16% 84%, transparent);
  }
  .mast-rule::after {
    inset: -9px 2% 0;
    background: repeating-linear-gradient(90deg, currentColor 0 1px, transparent 1px 60px),
                repeating-linear-gradient(90deg, currentColor 0 1px, transparent 1px 12px) bottom / 100% 4px no-repeat;
  }
  @container workspace (min-width: 680px) {
    .mast-scale {
      display: block;
      position: absolute;
      top: 10%;
      right: 1.6%;
      width: 10%;
      min-width: 95px;
      text-align: center;
      font: 11px/1.2 var(--bax-mono);
      letter-spacing: .16em;
    }
    .mast-scale::before { content: ""; position: absolute; inset: 17px 0 auto; height: 8px; background: var(--bax-spectrum); }
    .mast-scale span { position: absolute; top: 29px; left: 0; letter-spacing: normal; }
    .mast-scale span + span { left: auto; right: 0; }
  }
  @container workspace (max-width: 680px) {
    .masthead::before { inset-inline: 25% -8%; mask-image: linear-gradient(90deg, transparent, black 50%); }
  }
}

/* 透景单行刊头：让画面连续穿过页名与两侧面板之间的空隙。 */
@container style(--bax-panel-finish: glass) {
  .panel-content {
    --panel-inset: calc(18px * var(--bax-density));
    padding: 0 var(--panel-inset) var(--panel-inset);
  }
  .masthead {
    height: var(--mast-height);
    align-items: center;
    margin: 0;
    padding: 0;
    border: 0;
    gap: .9em;
  }
  .brand { font: 800 1em/1 var(--bax-title-font); }
  @media (min-width: 651px) {
    .brand-row { min-height: var(--mast-height); gap: 10px; margin: 0; border: 0; }
    nav > button.active { border-color: transparent; }
    nav > button.active::after { inset-block: 0; }
    .status::before { height: 0; border-color: var(--bax-divider); }
  }
}

/* 从无刊头的皮肤切入时，查询始终可见的工作区，避免依赖原先 display:none 的 header。 */
@container workspace style(--bax-panel-finish: glass) {
  .mast-number { display: none; }
  .mast-title {
    padding-inline-start: .42em;
    border-inline-start: 3px solid var(--bax-accent);
    font: 800 calc(28px * var(--bax-font-scale))/1.05 var(--bax-title-font);
    letter-spacing: -.025em;
  }
  .mast-code { margin: .45em 0 0; font-size: .92em; color: var(--bax-fg); letter-spacing: .09em; }
}

/* 最小窗口仍看得到七个入口，状态区可继续向下滚动。 */
@media (min-width: 651px) and (max-height: 560px) {
  nav { gap: 1px; padding-block: 6px; }
  .brand-row { padding-bottom: 3px; }
  .brand-row::after { display: none; }
  @container style(--bax-nav-layout: rail) {
    nav { padding-block: 0; }
    .brand-row { margin-bottom: 5px; }
    nav > button { min-height: calc(35px * var(--bax-font-scale)); padding-inline: 8% 3%; }
    .status::before { height: 0; margin-block: 5px; }
  }
}
@media (max-width: 650px) {
  .shell { grid-template-columns: minmax(0, 1fr); grid-template-rows: auto minmax(0, 1fr); }
  nav { flex-direction: row; align-items: center; flex-wrap: wrap; padding: 8px; border-right: 0; border-bottom: 1px solid var(--bax-border); box-shadow: none; }
  .brand-row { padding: 0; font-size: calc(16px * var(--bax-font-scale)); }
  .brand { padding: 0 4px; }
  .brand-row::after { display: none; }
  nav button { padding: 5px 7px; font-size: calc(12px * var(--bax-font-scale)); }
  nav button.active { box-shadow: inset 0 -2px 0 var(--bax-nav-active-edge); }
  .status { display: none; }
  .panel-content { padding: calc(12px * var(--bax-density)); }
  @container style(--bax-panel-finish: glass) {
    .panel-content { padding-top: 0; --mast-height: calc(46px * var(--bax-font-scale)); }
  }
  @container style(--bax-masthead: grid) {
    .panel-content { --panel-inset: calc(12px * var(--bax-density)); padding-top: 0; }
    .mast-title { grid-row: 1 / 3; }
  }
  .mast-number { font-size: calc(30px * var(--bax-font-scale)); }
  .mast-title { font-size: calc(18px * var(--bax-font-scale)); }
  .mast-code { display: none; }
}
</style>
