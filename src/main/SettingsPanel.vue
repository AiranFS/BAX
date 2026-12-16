<script setup lang="ts">
import { chooseLanguage } from "../i18n/desktop";
import type { Message } from "../i18n";
import { hotkeyText, nativeText } from "../i18n/feedback";
import { displayLabel, locale, tr } from "../i18n/vue";
import { computed, nextTick, onMounted, ref, watch } from "vue";

import {
  type Appearance,
  type ColorKey,
  colorSlots,
  colorVars,
  densities,
  type Density,
  clampFontScale,
  fontScaleRange,
  isDefaultAppearance,
  normalizeAppearance,
  parseCssColor,
  toHex,
  worstContrast,
} from "../shared/appearance";
import { commands, errorText, useAppStatus, useSnapshot, type DataAction, type SourceCheck } from "../shared/engine";
import { type DiagSettings, saveSetting, useSetting } from "../shared/settings";
import { appearanceRevision } from "../shared/skin";
import { type SkinId, skins } from "../shared/skins";
import PlayerDisplaySettings from "./PlayerDisplaySettings.vue";
import ReportColorSettings from "./ReportColorSettings.vue";
import ReplayColorSettings from "./ReplayColorSettings.vue";
import RadarBaselineSettings from "./RadarBaselineSettings.vue";
import GuideLogs from "./settings/GuideLogs.vue";
import { usePreferences } from "./settings/preferences";
import ApiRequestCounts from "./ApiRequestCounts.vue";
import DataHealth from "./settings/DataHealth.vue";

defineEmits<{ guide: [] }>();

const sourceChecks = ref<SourceCheck[] | null>(null);
const sourcesBusy = ref(false);
const sourcesError = ref<unknown>(null);
async function checkSources() {
  if (sourcesBusy.value) return;
  sourcesBusy.value = true;
  sourcesError.value = null;
  try { sourceChecks.value = await commands.checkDataSources(); }
  catch (error) { sourcesError.value = error; }
  finally { sourcesBusy.value = false; }
}
const snapshot = useSnapshot();
const status = useAppStatus();
const updateMessage = computed(() => {
  const info = status.value?.update;
  if (!info) return "";
  if (info.version && info.state === "available") return tr("发现新版本 {0}", info.version);
  if (info.version && info.state === "ready") return tr("BAX {0} 已下载并验证签名", info.version);
  return nativeText(info.message);
});
const gameLifecycle = useSetting(snapshot, "ui.gameLifecycle");
const gameAutostart = ref(false);
const autostartBusy = ref(true);
const lifecycleError = ref<unknown>(null);
onMounted(async () => {
  try { gameAutostart.value = await commands.getGameAutostart(); }
  catch (error) { lifecycleError.value = error; }
  finally { autostartBusy.value = false; }
});
async function changeAutostart(event: Event) {
  const input = event.target as HTMLInputElement;
  const enabled = input.checked;
  autostartBusy.value = true;
  lifecycleError.value = null;
  try {
    await commands.setGameAutostart(enabled);
    gameAutostart.value = enabled;
  } catch (error) {
    input.checked = gameAutostart.value;
    lifecycleError.value = error;
  } finally { autostartBusy.value = false; }
}
const update = computed(() => status.value?.update);
const updateBusy = computed(() => ["checking", "downloading", "installing"].includes(update.value?.state ?? ""));
const matchActive = computed(() => {
  const s = snapshot.value;
  return !!s && ((!!s.replay && !s.log.selectedFile) ||
    (!!s.current && s.current.phase !== "ended" && s.current.connection !== "disconnected"));
});
const savingUpdateMode = ref(false);
async function changeUpdateMode(event: Event) {
  const input = event.target as HTMLInputElement;
  savingUpdateMode.value = true;
  updateError.value = null;
  try { await commands.setAutomaticUpdates(input.checked); }
  catch (error) { input.checked = update.value?.automatic ?? false; updateError.value = error; }
  finally { savingUpdateMode.value = false; }
}
const updateError = ref<unknown>(null);
async function updateAction(action: () => Promise<void>) {
  updateError.value = null;
  try { await action(); } catch (error) { updateError.value = error; }
}
const appearance = useSetting(snapshot, "ui.overlay");
const efficiency = useSetting(snapshot, "ui.efficiency");
const { group, query, visible, reset } = usePreferences(() => appearance.value.showExperimentalFeatures);
const categories = computed(() => [
  ["general", tr("通用")], ["overlay", tr("悬浮窗")], ["players", tr("玩家")],
  ["appearance", tr("外观")], ["data", tr("数据与诊断")], ["all", tr("全部")],
] as const);
const tools = ref<HTMLElement>();
watch([group, query], () => tools.value?.closest("main")?.scrollTo({ top: 0 }), { flush: "post" });
async function showUpdate() {
  reset();
  await nextTick();
  const card = document.getElementById("app-update");
  card?.focus();
  card?.scrollIntoView({ block: "start" });
}
defineExpose({ showUpdate });

async function changeEfficiency(event: Event) {
  const input = event.target as HTMLInputElement;
  const saved = await run(() => saveSetting(efficiency.value, "ui.efficiency", { enabled: input.checked }));
  if (!saved) input.checked = efficiency.value.enabled;
}

const savingExperiment = ref(false);
async function changeExperiment(key: "showExperimentalFeatures" | "airPredictionEnabled", event: Event) {
  const input = event.target as HTMLInputElement;
  savingExperiment.value = true;
  try {
    const patch = key === "showExperimentalFeatures" && !input.checked
      ? { showExperimentalFeatures: false, airPredictionEnabled: false }
      : { [key]: input.checked };
    await saveSetting(appearance.value, "ui.overlay", patch);
  } catch (error) {
    input.checked = appearance.value[key];
    message.value = { ok: false, get text() { return errorText(error); } };
  } finally {
    savingExperiment.value = false;
  }
}
const battle = useSetting(snapshot, "ui.battle");
const menuAnchors = [
  { value: "menuBelow", label: "准备状态下方" },
  { value: "menu", label: "右下角" },
  { value: "menuLeft", label: "左下角" },
] as const;
const briefingSides = [
  { value: "auto", label: "自动" },
  { value: "left", label: "左上角" },
  { value: "right", label: "右上角" },
] as const;
const overlayStages = [
  { key: "menuScale", label: "游戏主菜单", description: "避开大厅顶部的返回按钮和准备状态。" },
  { key: "briefingScale", label: "加载名单", description: "自动：排位和未知模式靠右，自定义和 PvE 靠左。" },
  { key: "battleScale", label: "部署与战斗", description: "游戏计分栏右侧显示对阵，展开查看名单、计时和提醒。" },
  { key: "resultScale", label: "赛后摘要", description: "右下角显示对局摘要，向上展开详情。" },
] as const;
type StageScale = typeof overlayStages[number]["key"];
const stagePreview = ref<{ key: StageScale; percent: number } | null>(null);
const stagePercent = (key: StageScale) =>
  stagePreview.value?.key === key ? stagePreview.value.percent : Math.round(appearance.value[key] * 100);

async function changeStageScale(key: StageScale, event: Event) {
  const value = (event.target as HTMLInputElement).valueAsNumber / 100;
  await run(() => saveSetting(appearance.value, "ui.overlay", { [key]: value }));
  stagePreview.value = null;
}

const sliders = [
  { key: "scale", get label() { return tr("缩放"); }, min: 80, max: 150, step: 5 },
  { key: "opacity", get label() { return tr("背景不透明度"); }, min: 30, max: 100, step: 1 },
  { key: "fadePosition", get label() { return tr("渐变起点位置"); }, min: 0, max: 100, step: 1 },
  { key: "fadeEndOpacity", get label() { return tr("渐变末端不透明度"); }, min: 0, max: 100, step: 1 },
] as const;
const overlaySliders = computed(() => sliders.filter(slider => slider.key !== "scale" || !appearance.value.adaptiveLayout));
function changeWidth(event: Event) {
  const input = event.target as HTMLInputElement;
  if (!input.value || !input.validity.valid) {
    input.value = String(appearance.value.width);
    return;
  }
  void run(() => saveSetting(appearance.value, "ui.overlay", { width: input.valueAsNumber }));
}
const alerts = useSetting(snapshot, "ui.alerts");
const hotkeys = useSetting(snapshot, "ui.hotkeys");
const skin = useSetting(snapshot, "ui.skin");
const skinSettings = computed(() => normalizeAppearance(skin.value));
const currentSkin = computed(() => skinSettings.value.id);
const currentSkinName = computed(() => skins.find((s) => s.id === currentSkin.value)?.name ?? "");
const message = ref<{ ok: boolean; text: string } | null>(null);
const transferring = ref<DataAction | null>(null);
async function transfer(action: DataAction) {
  if (transferring.value) return;
  transferring.value = action;
  message.value = null;
  try {
    const result = await commands.dataTransfer(action);
    if (result) message.value = { ok: true, get text() { return action === "export" ? tr("备份已导出：{0}", result) : result; } };
  } catch (error) {
    message.value = { ok: false, get text() { return errorText(error); } };
  } finally {
    transferring.value = null;
  }
}

async function run(action: () => Promise<void>, done: Message = "已保存") {
  try {
    await action();
    message.value = { ok: true, get text() { return tr(done); } };
    return true;
  } catch (error) {
    message.value = { ok: false, get text() { return errorText(error); } };
    return false;
  }
}

// ---------------------------------------------------------------- 皮肤与个人调整

const saveAppearance = (patch: Partial<Appearance>, done: Message = "已保存") =>
  run(() => saveSetting(skinSettings.value, "ui.skin", patch), done);

const chooseSkin = (id: SkinId) => saveAppearance({ id }, "已切换皮肤");

const rootVar = (name: string) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();

/** 当前皮肤上每个颜色的实际取值（改过的，或者皮肤自带的），以及作文字时对比度不足的提示。 */
const colorRows = computed(() => {
  // 依赖外观：皮肤或颜色变了以后重新从变量取值
  void appearanceRevision.value;
  const own = skinSettings.value.colors[skinSettings.value.id] ?? {};
  const grounds = { bg: rootVar("--bax-bg-rgb"), surface: rootVar("--bax-surface"), surface2: rootVar("--bax-surface-2") };
  return colorSlots.map((slot) => {
    const custom = own[slot.key];
    const parsed = parseCssColor(custom ?? rootVar(slot.vars[0]));
    const value = parsed ? toHex(parsed) : "#000000";
    // 作文字时的颜色可能是另一个变量（强调色文字），对比度按它算
    const text = parseCssColor(custom ?? rootVar("text" in slot ? slot.text : slot.vars[0]));
    const ratio = worstContrast(text ? toHex(text) : value, grounds);
    return { key: slot.key, name: slot.name, usage: slot.usage, value, custom: custom != null, low: ratio != null && ratio < 4.5 ? ratio : null };
  });
});

function setColor(key: ColorKey, value: string | null) {
  const id = skinSettings.value.id;
  const own = { ...skinSettings.value.colors[id] };
  if (value == null) delete own[key];
  else own[key] = value;
  const colors = { ...skinSettings.value.colors, [id]: own };
  if (Object.keys(own).length === 0) delete colors[id];
  return saveAppearance({ colors }, value == null ? "已恢复皮肤颜色" : "已保存");
}

const setFontScale = (value: string) => saveAppearance({ fontScale: clampFontScale(Number(value)) });
const setDensity = (density: Density) => saveAppearance({ density });

/** 恢复当前皮肤的颜色和字号、间距；其他皮肤上改过的颜色保留。 */
function resetAppearance() {
  const colors = { ...skinSettings.value.colors };
  delete colors[skinSettings.value.id];
  return saveAppearance({ colors, fontScale: 1, density: "standard" }, "已恢复默认外观");
}

// ---------------------------------------------------------------- 快捷键

const toggleOverlayKey = ref("");
const toggleLockKey = ref("");
watch(
  [() => hotkeys.value.toggleOverlay, () => hotkeys.value.toggleLock],
  ([overlay, lock]) => {
    toggleOverlayKey.value = overlay;
    toggleLockKey.value = lock;
  },
  { immediate: true },
);

const saveHotkeys = () =>
  run(() =>
    saveSetting(hotkeys.value, "ui.hotkeys", {
      toggleOverlay: toggleOverlayKey.value.trim(),
      toggleLock: toggleLockKey.value.trim(),
    }),
  );

// ---------------------------------------------------------------- 诊断

const diag = useSetting(snapshot, "ui.diag");
const diagLevels = [
  { level: "off", get label() { return tr("停用"); } },
  { level: "standard", get label() { return tr("标准"); } },
  { level: "verbose", get label() { return tr("详细（复现问题时打开）"); } },
] as const;
const setDiagLevel = (level: DiagSettings["level"]) =>
  run(() => saveSetting(diag.value, "ui.diag", { level }));

async function exportDiag() {
  try {
    const path = await commands.exportDiag();
    message.value = { ok: true, get text() { return tr("诊断包已导出：{0}", path); } };
  } catch (error) {
    message.value = { ok: false, get text() { return errorText(error); } };
  }
}
</script>

<template>
  <div ref="tools" class="preference-tools">
    <div class="categories" role="radiogroup" :aria-label="tr('设置分组')">
      <label v-for="[id, title] of categories" :key="id">
        <input v-model="group" type="radio" name="settings-group" :value="id" />
        {{ title }}
      </label>
    </div>
    <div class="row tools-row">
      <label class="search">
        <svg viewBox="0 0 20 20" aria-hidden="true"><circle cx="8" cy="8" r="5.8" /><path d="M12.3 12.3 18 18" /></svg>
        <input v-model="query" type="search" :aria-label="tr('搜索设置')" :placeholder="tr('搜索全部设置')" />
      </label>
      <button :disabled="!snapshot" @click="$emit('guide')">{{ tr("使用引导") }}</button>
    </div>
  </div>
  <div v-if="!visible.size" class="row empty-results" role="status">
    {{ tr("没有匹配的设置。") }}
    <button @click="query = ''">{{ tr("清除筛选") }}</button>
  </div>

  <section v-show="visible.has('language')" class="card language-card">
    <div>
      <h2 id="language-heading">{{ tr("语言") }}</h2>
      <p id="language-scope" class="hint">{{ tr("应用于主窗口和悬浮窗。") }}</p>
    </div>
    <div class="language-options" role="radiogroup" aria-labelledby="language-heading" aria-describedby="language-scope">
      <label v-for="[code, name] in ([['zh-CN', '简体中文'], ['en', 'English']] as const)" :key="code">
        <input type="radio" name="interface-language" :value="code" :checked="locale === code" @change="chooseLanguage(code)" />
        <span :lang="code">{{ name }}</span>
      </label>
    </div>
  </section>

  <section v-show="visible.has('startup')" class="card">
    <h2>{{ tr("启动与性能") }}</h2>
    <div class="setting-row">
      <label>{{ tr("启动 Broken Arrow 时打开 BAX") }}
        <input type="checkbox" aria-describedby="launch-hint" :checked="gameAutostart" :disabled="autostartBusy" @change="changeAutostart" />
      </label>
      <p id="launch-hint" class="hint">{{ tr("开启后，Windows 登录时会运行轻量监听程序。游戏期间手动退出 BAX 后，下次启动游戏时再打开。") }}</p>
    </div>
    <div class="setting-row">
      <label>{{ tr("退出 Broken Arrow 时关闭 BAX") }}
        <input type="checkbox" :checked="gameLifecycle.exitWithGame" :disabled="!snapshot"
          @change="run(() => saveSetting(gameLifecycle, 'ui.gameLifecycle', { exitWithGame: ($event.target as HTMLInputElement).checked }))" />
      </label>
    </div>
    <div class="setting-row">
      <label>{{ tr("轻量模式") }}
        <input type="checkbox" :checked="efficiency.enabled" :disabled="!snapshot" aria-describedby="efficiency-hint" @change="changeEfficiency" />
      </label>
      <p id="efficiency-hint" class="hint">{{ tr("减少主窗口在后台的刷新和动画，保留悬浮窗和提醒。") }}</p>
    </div>
    <p v-if="lifecycleError" role="alert" class="error">{{ errorText(lifecycleError) }}</p>
  </section>

  <section v-show="visible.has('app-update')" v-if="update" id="app-update" class="card" tabindex="-1">
    <div class="row update-heading">
      <h2>{{ tr("应用更新") }}</h2>
      <span class="hint">BAX {{ update.currentVersion }} · {{ displayLabel(update.build) }}</span>
    </div>
    <label v-if="update.canInstall" class="auto-update">
      <input type="checkbox" :checked="update.automatic" :disabled="savingUpdateMode" @change="changeUpdateMode" />
      {{ tr("自动更新") }}
    </label>
    <p role="status" aria-live="polite" :class="update.state === 'error' ? 'error' : 'hint'">{{ updateMessage }}</p>
    <p v-if="update.state === 'downloading'" class="hint num">
      {{ tr("已下载 {0} MB", (update.downloaded / 1048576).toFixed(1)) }}<span v-if="update.total"> / {{ (update.total / 1048576).toFixed(1) }} MB</span>
    </p>
    <p v-if="update.build === '便携版'" class="hint">{{ tr("从发布页下载新版 ZIP，保留原来的 data 文件夹。") }}</p>
    <p v-else-if="!update.canInstall" class="hint">{{ tr("开发版仅检查正式版本。发布页的安装版支持自动更新。") }}</p>
    <p v-else-if="update.automatic" class="hint">{{ tr("后台下载新版。退出 BAX 时，若游戏已关闭，将静默安装。下次启动即为新版。") }}</p>
    <p v-else class="hint">{{ tr("可手动检查新版并选择安装时间。") }}</p>
    <div class="row">
      <button :disabled="updateBusy" @click="updateAction(commands.checkUpdate)">{{ update.state === 'checking' ? tr("正在检查…") : tr("检查更新") }}</button>
      <button v-if="update.version && update.canInstall" class="primary" :disabled="updateBusy || matchActive" @click="updateAction(commands.installUpdate)">{{ update.state === 'ready' ? tr("立即更新并重启") : tr("下载并安装") }} {{ update.version }}</button>
      <button @click="updateAction(commands.openReleases)">{{ tr("打开发布页") }}</button>
    </div>
    <p v-if="update.version && matchActive && update.canInstall" class="hint">{{ tr("比赛或回放结束后可立即安装。") }}</p>
    <p v-if="updateError" class="error" role="alert">{{ errorText(updateError) }}</p>
    <details v-if="update.notes"><summary>{{ tr("版本说明") }}</summary><p class="release-notes">{{ update.notes }}</p></details>
  </section>

  <section v-show="visible.has('overlay-window')" id="overlay-window" class="card" aria-labelledby="overlay-settings-heading">
    <h2 id="overlay-settings-heading">{{ tr("悬浮窗") }}</h2>
    <h3 id="overlay-layout-heading">{{ tr("对局中的布局") }}</h3>
    <div class="layout-choice" role="radiogroup" aria-labelledby="overlay-layout-heading">
      <label class="layout-option" :class="{ chosen: appearance.adaptiveLayout }">
        <input type="radio" name="overlay-layout" :checked="appearance.adaptiveLayout" @change="run(() => saveSetting(appearance, 'ui.overlay', { adaptiveLayout: true }))" />
        <svg viewBox="0 0 32 22" aria-hidden="true">
          <rect x="1" y="1" width="30" height="20" rx="2" />
          <path class="fill" d="M4 4h5v7H4zM10 4h5v7h-5zM21 4h7v3h-7zM18 14h10v4H18z" />
        </svg>
        <span><b>{{ tr("游戏自适应") }}</b><small>{{ tr("随游戏窗口大小和比赛阶段调整，无需采集画面。") }}</small></span>
      </label>
      <label class="layout-option" :class="{ chosen: !appearance.adaptiveLayout }">
        <input type="radio" name="overlay-layout" :checked="!appearance.adaptiveLayout" @change="run(() => saveSetting(appearance, 'ui.overlay', { adaptiveLayout: false }))" />
        <svg viewBox="0 0 32 22" aria-hidden="true"><rect x="1" y="1" width="30" height="20" rx="2" /><rect class="fill" x="21" y="3.5" width="8" height="15" rx="1" /></svg>
        <span><b>{{ tr("自由侧栏") }}</b><small>{{ tr("全程使用同一侧栏。窗口宽度、整体缩放和贴边仅在此模式生效。") }}</small></span>
      </label>
    </div>
    <template v-if="appearance.adaptiveLayout">
      <div class="row stage-heading">
        <h3 id="stage-scales">{{ tr("分阶段缩放") }}</h3>
        <span class="hint">{{ tr("解锁后拖动悬浮窗，各阶段分别记住位置。") }}</span>
        <button class="small" @click="run(commands.resetOverlayDocks, '已重置全部位置，保留缩放比例')">{{ tr("重置全部位置") }}</button>
      </div>
      <div role="group" aria-labelledby="stage-scales">
        <div v-for="stage in overlayStages" :key="stage.key" class="stage-row">
          <div class="stage-caption">
            <label :for="`overlay-${stage.key}`">{{ tr(stage.label) }}</label>
            <div :id="`hint-${stage.key}`" class="hint">
              {{ stage.key === 'resultScale' && !appearance.showPostMatch ? tr("赛后展示已关闭，可在下方开启。") : tr(stage.description) }}
            </div>
            <div v-if="stage.key === 'menuScale'" class="language-options anchor-options" role="radiogroup" :aria-label="tr('菜单位置')">
              <label v-for="option in menuAnchors" :key="option.value">
                <input type="radio" name="menu-anchor" :value="option.value" :checked="appearance.menuAnchor === option.value"
                  @change="run(() => saveSetting(appearance, 'ui.overlay', { menuAnchor: option.value }))" />
                {{ tr(option.label) }}
              </label>
            </div>
            <div v-if="stage.key === 'briefingScale'" class="language-options anchor-options" role="radiogroup" :aria-label="tr('加载位置')">
              <label v-for="option in briefingSides" :key="option.value">
                <input type="radio" name="briefing-side" :value="option.value" :checked="appearance.briefingSide === option.value"
                  @change="run(() => saveSetting(appearance, 'ui.overlay', { briefingSide: option.value }))" />
                {{ tr(option.label) }}
              </label>
            </div>
          </div>
          <div class="stage-control">
            <input
              :id="`overlay-${stage.key}`" type="range" min="80" max="130" step="5"
              :disabled="stage.key === 'resultScale' && !appearance.showPostMatch"
              :aria-describedby="`hint-${stage.key}`"
              :value="stagePercent(stage.key)" :aria-valuetext="`${stagePercent(stage.key)}%`"
              @input="stagePreview = { key: stage.key, percent: ($event.target as HTMLInputElement).valueAsNumber }"
              @change="changeStageScale(stage.key, $event)"
            />
            <span class="num">{{ stagePercent(stage.key) }}%</span>
          </div>
        </div>
      </div>
    </template>
    <h3>{{ tr("窗口") }}</h3>
    <div class="grid">
      <label>{{ tr("显示") }}</label>
      <div class="row">
        <button @click="run(() => commands.setOverlayVisible(!status?.overlayVisible), '已切换')">
          {{ status?.overlayVisible ? tr("隐藏悬浮窗") : tr("显示悬浮窗") }}
        </button>
      </div>
      <label>{{ tr("锁定") }}</label>
      <div class="row">
        <span :class="status?.overlayLocked ? 'ok' : 'hint'">
          {{ status?.overlayLocked ? tr("已锁定：操作穿透到游戏，悬浮窗快捷按钮仍可点击") : tr("未锁定：可以拖动、点击悬浮窗上的按钮") }}
        </span>
        <button @click="run(() => commands.setOverlayLocked(!status?.overlayLocked), '已切换')">
          {{ status?.overlayLocked ? tr("解锁") : tr("锁定") }}
        </button>
      </div>
      <template v-if="!appearance.adaptiveLayout">
        <label for="overlay-snap">{{ tr("吸附边缘") }}</label>
        <label class="check"><input id="overlay-snap" type="checkbox" :checked="appearance.snapEdges" @change="run(() => saveSetting(appearance, 'ui.overlay', { snapEdges: ($event.target as HTMLInputElement).checked }))" />{{ tr("拖动松手后靠近屏幕边缘时贴边，展开收起时保持贴边") }}</label>
      </template>
      <!-- Legacy capture controls are retained for the opt-in build. -->
      <template v-if="status?.windowCaptureAvailable">
        <label for="overlay-capture">{{ tr("游戏画面采集") }}</label>
        <label class="check">
          <input id="overlay-capture" type="checkbox" :checked="battle.enabled" @change="run(() => saveSetting(battle, 'ui.battle', { enabled: ($event.target as HTMLInputElement).checked }))" />
          {{ tr("仅读取前台游戏窗口，Windows 可能显示采集边框。关闭后仍显示玩家名单和对局计时。") }}
        </label>
        <label for="overlay-cover">{{ tr("顶部计分栏") }}</label>
        <label class="check">
          <input id="overlay-cover" type="checkbox" :disabled="!battle.enabled" :checked="appearance.coverTopHud" @change="run(() => saveSetting(appearance, 'ui.overlay', { coverTopHud: ($event.target as HTMLInputElement).checked }))" />
          {{ tr("读取到游戏计分栏后，优先用旧版顶部计分栏覆盖。") }}
        </label>
      </template>
    </div>
  </section>

  <section v-show="visible.has('overlay-layout')" id="overlay-layout" class="card">
    <h2>{{ tr("尺寸与外观") }}</h2>
    <div class="grid">
      <template v-if="!appearance.adaptiveLayout">
        <label for="overlay-width">{{ tr("窗口宽度") }}</label>
        <div class="row"><input id="overlay-width" type="number" min="280" max="720" :value="appearance.width" @change="changeWidth" /><span class="hint">px</span></div>
      </template>
      <template v-for="slider in overlaySliders" :key="slider.key">
        <label :for="`overlay-${slider.key}`">{{ slider.label }}</label>
        <div class="row">
          <input
            :id="`overlay-${slider.key}`"
            type="range"
            :min="slider.min"
            :max="slider.max"
            :step="slider.step"
            :value="Math.round(appearance[slider.key] * 100)"
            :aria-valuetext="`${Math.round(appearance[slider.key] * 100)}%`"
            @change="run(() => saveSetting(appearance, 'ui.overlay', { [slider.key]: ($event.target as HTMLInputElement).valueAsNumber / 100 }))"
          />
          <span class="num">{{ Math.round(appearance[slider.key] * 100) }}%</span>
          <span v-if="slider.key === 'fadePosition'" class="hint">{{ appearance.adaptiveLayout ? tr("从靠近屏幕边缘的一侧向内渐隐") : tr("从左边缘量起，起点右侧保持背景不透明度") }}</span>
          <span v-if="!appearance.adaptiveLayout && slider.key === 'fadeEndOpacity'" class="hint">{{ tr("左边缘保留的背景不透明度比例") }}</span>
        </div>
      </template>
    </div>
  </section>

  <section v-show="visible.has('overlay-behavior')" id="overlay-behavior" class="card">
    <h2>{{ tr("展开与收起") }}</h2>
    <div class="grid">
      <label>{{ tr("自动展开") }}</label>
      <label class="check"><input type="checkbox" :checked="appearance.autoExpand" @change="run(() => saveSetting(appearance, 'ui.overlay', { autoExpand: ($event.target as HTMLInputElement).checked }))" />{{ tr("随比赛阶段展开与收起，关闭后保留手动选择。") }}</label>
      <label for="collapse-before">{{ tr("准备剩余秒数") }}</label>
      <div class="row"><input id="collapse-before" type="number" min="0" max="180" :disabled="!appearance.autoExpand || (!appearance.adaptiveLayout && appearance.airPredictionEnabled)" :value="appearance.collapseBeforeBattleSecs" @change="run(() => saveSetting(appearance, 'ui.overlay', { collapseBeforeBattleSecs: Math.max(0, Math.min(180, Number(($event.target as HTMLInputElement).value))) }))" /><span class="hint">{{ appearance.airPredictionEnabled ? tr("空军预测期间保留展开") : tr("默认 60 秒时收起") }}</span></div>
      <label for="overlay-postmatch">{{ tr("赛后展示") }}</label>
      <label class="check"><input id="overlay-postmatch" type="checkbox" :checked="appearance.showPostMatch" @change="run(() => saveSetting(appearance, 'ui.overlay', { showPostMatch: ($event.target as HTMLInputElement).checked }))" />{{ appearance.adaptiveLayout ? tr("显示赛后摘要，点击可展开详情。") : tr("在悬浮窗显示赛后加分，启用自动展开时也展开名单。") }}</label>
      <label>{{ tr("动效") }}</label>
      <label class="check"><input type="checkbox" :checked="appearance.animations" @change="run(() => saveSetting(appearance, 'ui.overlay', { animations: ($event.target as HTMLInputElement).checked }))" />{{ tr("展开过渡、均分计数与加分动效") }}</label>
    </div>
  </section>

  <section v-show="visible.has('overlay-alerts')" id="overlay-alerts" class="card">
    <h2>{{ tr("提醒") }}</h2>
    <div class="grid">
      <label>{{ tr("提醒时") }}</label>
      <div class="row">
        <label class="check">
          <input
            type="checkbox"
            :checked="alerts.sound"
            @change="run(() => saveSetting(alerts, 'ui.alerts', { sound: ($event.target as HTMLInputElement).checked }))"
          />
          {{ tr("响铃") }}
        </label>
        <label class="check">
          <input
            type="checkbox"
            :checked="alerts.showOverlay"
            @change="run(() => saveSetting(alerts, 'ui.alerts', { showOverlay: ($event.target as HTMLInputElement).checked }))"
          />
          {{ tr("显示被隐藏的悬浮窗") }}
        </label>
      </div>
    </div>
  </section>

  <section v-show="visible.has('hotkeys')" class="card">
    <h2>{{ tr("快捷键") }}</h2>
    <p class="hint">{{ tr("例如 Ctrl+Alt+B 或 F8。输入和选词键留给输入法；留空可停用该快捷键。") }}</p>
    <div class="grid hotkeys">
      <label for="toggle-overlay">{{ tr("显示 / 隐藏悬浮窗") }}</label>
      <input id="toggle-overlay" v-model="toggleOverlayKey" type="text" />
      <label for="toggle-lock">{{ tr("锁定 / 解锁悬浮窗") }}</label>
      <input id="toggle-lock" v-model="toggleLockKey" type="text" />
    </div>
    <div class="row actions">
      <button class="primary" @click="saveHotkeys">{{ tr("保存快捷键") }}</button>
    </div>
    <p v-for="error in status?.hotkeyErrors ?? []" :key="error.action" class="error">{{ hotkeyText(error) }}</p>
  </section>

  <PlayerDisplaySettings v-show="visible.has('player-display')" :saving-experiment="savingExperiment" @forecast="changeExperiment('airPredictionEnabled', $event)" />

  <RadarBaselineSettings v-show="visible.has('radar')" />

  <section v-show="visible.has('skin')" class="card" aria-labelledby="skin-heading">
    <h2 id="skin-heading">{{ tr("外观") }}</h2>
    <div class="skins" role="radiogroup" :aria-label="tr('皮肤')">
      <!-- 每个选项带自己的 data-skin，按那个皮肤的变量渲染，当作预览；行内样式叠加这个皮肤上改过的颜色 -->
      <label
        v-for="option in skins"
        :key="option.id"
        class="skin-option"
        :data-skin="option.id"
        :style="colorVars(skinSettings.colors[option.id])"
      >
        <span class="skin-preview" aria-hidden="true">
          <span class="sp-nav"><i /><i class="on" /><i /></span>
          <span class="sp-main">
            <span class="sp-card">
              <span class="sp-head"><i class="sp-title" /><b class="sp-value num">12:34</b></span>
              <span class="sp-row self"><i class="sp-friend" /><i class="sp-line" /></span>
              <span class="sp-row"><i class="sp-foe" /><i class="sp-line" /></span>
            </span>
            <span class="sp-button">{{ tr("保存") }}</span>
          </span>
        </span>
        <span class="skin-name">
          <input type="radio" name="skin" :value="option.id" :checked="currentSkin === option.id" @change="chooseSkin(option.id)" />
          {{ option.name }}
        </span>
        <span class="skin-description">{{ option.description }}</span>
      </label>
    </div>
    <p class="hint">{{ tr("主窗口与悬浮窗同时切换。") }}</p>
  </section>

  <section v-show="visible.has('type')" class="card">
    <h2>{{ tr("字号与间距") }}</h2>
    <div class="grid">
      <label for="font-scale">{{ tr("字号") }}</label>
      <div class="row">
        <input
          id="font-scale"
          type="range"
          :min="fontScaleRange.min"
          :max="fontScaleRange.max"
          :step="fontScaleRange.step"
          :value="skinSettings.fontScale"
          @change="setFontScale(($event.target as HTMLInputElement).value)"
        />
        <span class="num">{{ Math.round(skinSettings.fontScale * 100) }}%</span>
      </div>
      <label id="density-label">{{ tr("间距") }}</label>
      <div class="row" role="radiogroup" aria-labelledby="density-label">
        <label v-for="d in densities" :key="d.id" class="check">
          <input type="radio" name="density" :checked="skinSettings.density === d.id" @change="setDensity(d.id)" />
          {{ d.name }}
        </label>
      </div>
    </div>
    <p class="hint">{{ tr("字号与间距仅影响主窗口。要调整悬浮窗，请在“悬浮窗”中修改缩放。") }}</p>
    <div class="row actions">
      <button :disabled="isDefaultAppearance(skinSettings)" @click="resetAppearance">{{ tr("恢复默认外观") }}</button>
      <span class="hint">{{ tr("恢复「{0}」的颜色和默认字号、间距", currentSkinName) }}</span>
    </div>
  </section>

  <section v-show="visible.has('colors')" class="card">
    <h2>{{ tr("颜色 · {0}", currentSkinName) }}</h2>
    <p class="hint">{{ tr("只改当前皮肤，换皮肤时各自保留；主窗口与悬浮窗同时生效。") }}</p>
    <div class="grid">
      <template v-for="c in colorRows" :key="c.key">
        <label :for="`color-${c.key}`">{{ c.name }}</label>
        <div class="row">
          <input
            :id="`color-${c.key}`"
            type="color"
            class="swatch"
            :value="c.value"
            @change="setColor(c.key, ($event.target as HTMLInputElement).value)"
          />
          <span class="code">{{ c.value }}</span>
          <span class="hint">{{ c.usage }}</span>
          <button v-if="c.custom" class="small" @click="setColor(c.key, null)">{{ tr("恢复皮肤颜色") }}</button>
          <span v-if="c.low" class="low-contrast">{{ tr("对比度只有 {0}:1，作文字时可能看不清", c.low.toFixed(1)) }}</span>
        </div>
      </template>
    </div>
  </section>

  <ReportColorSettings v-show="visible.has('report-colors')" class="card" />
  <ReplayColorSettings v-show="visible.has('replay-colors')" class="card" />

  <section v-show="visible.has('logs')" class="card">
    <h2>{{ tr("游戏日志") }}</h2>
    <GuideLogs />
  </section>

  <DataHealth v-show="visible.has('data-health')" />

  <section v-show="visible.has('data-storage')" id="data-storage" class="card" :aria-busy="!!transferring">
    <h2>{{ tr("数据存储与备份") }}</h2>
    <fieldset :disabled="!status?.dataDir || !!transferring">
      <div class="row">
        <span class="path">{{ status?.dataDir ?? "…" }}</span>
        <button @click="transfer('open')">{{ tr("打开文件夹") }}</button>
        <button :disabled="matchActive" @click="transfer('relocate')">{{ tr("更改存储路径") }}</button>
      </div>
      <p class="hint">{{ tr("选择空文件夹后，BAX 会复制长期库并重启，原目录保留。") }}</p>
      <div class="row backup-actions">
        <button @click="transfer('export')">{{ tr("导出数据") }}</button>
        <button :disabled="matchActive" @click="transfer('import')">{{ tr("从备份迁入") }}</button>
      </div>
      <p class="hint">{{ tr("备份包含玩家档案、备注、比赛记录、战报和设置。回放文件、缓存和诊断日志留在原处。") }}</p>
      <p class="hint">{{ tr("迁入时会重启 BAX，先备份本机数据，再用所选备份整库替换。") }}</p>
      <p v-if="matchActive" class="hint">{{ tr("比赛或回放结束后可迁入数据或更改路径。") }}</p>
      <p v-if="transferring" role="status">{{ tr("正在处理数据…") }}</p>
    </fieldset>
  </section>

  <section v-show="visible.has('sources')" class="card" aria-labelledby="sources-heading" :aria-busy="sourcesBusy">
    <h2 id="sources-heading">{{ tr("数据源") }}</h2>
    <p>{{ tr("玩家资料、近期比赛和战报来自 STB，社区标记和昵称搜索来自 BATrace。单位目录由 BAX 内置。") }}</p>
    <p class="hint">{{ tr("优先复用缓存。服务异常时暂停重试，已保存的资料与战报仍可查看。") }}</p>
    <ApiRequestCounts :probing="sourcesBusy" />
    <button :disabled="sourcesBusy" @click="checkSources">{{ sourcesBusy ? tr("正在查询…") : tr("查询数据源状态") }}</button>
    <p v-if="!sourceChecks && !sourcesBusy" class="hint">{{ tr("尚未查询。手动检查会请求少量公开样本，结果保留 30 秒。") }}</p>
    <p v-if="sourcesBusy" role="status">{{ tr("正在分别检查各接口，通常需要几秒钟…") }}</p>
    <p v-if="sourcesError" class="error" role="alert">{{ errorText(sourcesError) }}</p>
    <div v-if="sourceChecks" class="source-results" aria-live="polite">
      <div v-for="source in sourceChecks" :key="source.name" class="source-result">
        <strong>{{ displayLabel(source.name) }}</strong>
        <span :class="source.available ? 'hint' : 'error'">{{ source.available ? tr("可用") : tr("未通过") }} · {{ nativeText(source.message) }} <template v-if="source.retryAfterSecs != null">· {{ tr("查询时还需等待 {0} 秒", source.retryAfterSecs) }}</template></span>
        <span class="hint num">{{ source.latencyMs }} ms · {{ new Date(source.checkedAt * 1000).toLocaleTimeString(locale) }}</span>
      </div>
      <p class="hint">{{ tr("结果仅代表本机此次样本请求。战报样本可能过期；一个接口可用不代表所有功能正常。") }}</p>
    </div>
  </section>

  <section v-show="visible.has('diagnostics')" class="card">
    <h2>{{ tr("诊断") }}</h2>
    <p class="hint">
      {{ tr("BAX 把运行过程记在诊断日志里，出问题时用来排查。日志里有玩家 ID，需要发给别人时请用“导出诊断包”： 导出时玩家 ID、比赛 ID 和 Windows 用户名会被替换，不包含玩家名字。") }}
    </p>
    <div class="grid">
      <label>{{ tr("位置") }}</label>
      <div class="row">
        <span class="path">{{ status?.diagDir || tr("未写入") }}</span>
        <button :disabled="!status?.diagDir" @click="run(() => commands.openDiagDir(), '已打开')">{{ tr("打开目录") }}</button>
      </div>
      <label id="diag-level-label">{{ tr("记录档位") }}</label>
      <div class="row" role="radiogroup" aria-labelledby="diag-level-label">
        <label v-for="option in diagLevels" :key="option.level" class="check">
          <input type="radio" name="diag-level"
            :checked="!status?.diagLockedBy && diag.level === option.level"
            :disabled="!status || !snapshot || !!status.diagLockedBy"
            @change="setDiagLevel(option.level)" />
          {{ option.label }}
        </label>
      </div>
    </div>
    <p v-if="status?.diagLockedBy" class="hint">{{ tr("当前档位由{0}决定。", status.diagLockedBy) }}</p>
    <p v-if="status?.diagError" class="error">{{ nativeText(status.diagError) }}</p>
    <div class="row actions">
      <button class="primary" :disabled="!status?.diagDir" @click="exportDiag">{{ tr("导出诊断包") }}</button>
    </div>
  </section>

  <section v-show="visible.has('experimental')" id="experimental" class="card">
    <label class="check">
      <input type="checkbox" :disabled="!snapshot || savingExperiment" :checked="appearance.showExperimentalFeatures"
        @change="changeExperiment('showExperimentalFeatures', $event)" />
      {{ tr("展示实验性功能") }}
    </label>
    <p v-if="appearance.airPredictionEnabled" class="hint">{{ tr("隐藏实验性功能时，空军预测也会关闭。") }}</p>
  </section>

  <div v-if="message" class="toast">
    <span role="status" :class="message.ok ? 'ok' : 'error'">{{ message.text }}</span>
    <button :aria-label="tr('关闭反馈')" @click="message = null">{{ tr("关闭") }}</button>
  </div>
</template>

<style scoped>
.preference-tools {
  position: sticky;
  top: 0;
  z-index: 2;
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: .4rem 1rem;
  padding-block: calc(6px * var(--bax-density));
  margin-bottom: calc(14px * var(--bax-density));
  background: rgb(var(--bax-bg-rgb));
  border-bottom: 1px solid var(--bax-border);
}
.categories { display: flex; flex-wrap: wrap; gap: 0 .3rem; }
.categories label {
  position: relative;
  padding: .55em .75em;
  cursor: pointer;
  color: var(--bax-muted);
  border-bottom: 2px solid transparent;
}
.categories input { position: absolute; inset: 0; margin: 0; width: 100%; height: 100%; opacity: 0; cursor: pointer; }
.categories label:hover { background: var(--bax-surface-2); color: var(--bax-fg); }
.categories label:has(:checked) { color: var(--bax-accent-text); border-color: var(--bax-accent); font-weight: 600; }
.categories label:has(:focus-visible), .tools-row :focus-visible { outline: 2px solid var(--bax-accent); outline-offset: 1px; }
.tools-row { flex: 1 1 20rem; justify-content: flex-end; }
.search { position: relative; flex: 1; min-width: 11em; max-width: 24em; }
.search input { width: 100%; padding-left: 2.2em; }
.search svg {
  position: absolute; top: 50%; left: .7em; transform: translateY(-50%);
  width: 1em; fill: none; stroke: var(--bax-muted); stroke-width: 1.6; pointer-events: none;
}
@container workspace (max-width: 62rem) {
  .tools-row { flex-basis: 100%; order: -1; }
  .search { max-width: none; }
}
.empty-results { justify-content: center; padding-block: 2rem; }
.card, .card :deep(:focus-visible) { scroll-margin-top: 8rem; }
.setting-row + .setting-row {
  margin-top: calc(10px * var(--bax-density));
  padding-top: calc(10px * var(--bax-density));
  border-top: 1px solid var(--bax-divider);
}
.setting-row label, .auto-update {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 1em;
  min-height: 1.8em;
  cursor: pointer;
}
.setting-row input, .auto-update input { width: 1.15em; height: 1.15em; margin: 0; cursor: pointer; }
.setting-row p { margin: .2em 2rem 0 0; }
.update-heading { margin-bottom: calc(12px * var(--bax-density)); }
.update-heading h2 { margin: 0; }
.auto-update { flex-direction: row-reverse; }
#app-update p { margin: .45rem 0; }
#app-update .row:not(.update-heading) { margin-top: .8rem; }
#app-update summary { cursor: pointer; }
.grid.hotkeys { max-width: 38rem; }
#overlay-layout input[type="range"] { flex: 0 1 15rem; min-width: 0; }
#overlay-layout .num { min-width: 3.4em; text-align: right; }
.grid > input { min-width: 0; }
@container workspace (max-width: 540px) {
  .card .grid { grid-template-columns: minmax(0, 1fr); }
  .card .grid > label:not(.check) { font-weight: 600; }
  .card, .card :deep(:focus-visible) { scroll-margin-top: 11rem; }
}
#data-storage fieldset { border:0; margin:0; padding:0; min-width:0; }
#data-storage .row { flex-wrap:wrap; }
#data-storage .hint, #experimental .hint { margin:8px 0 0; }
.backup-actions { margin-top:14px; padding-top:14px; border-top:1px solid var(--bax-border); }
.source-results { margin-top: 1rem; }
.source-result { display: grid; grid-template-columns: minmax(10rem, 1fr) minmax(0, 2fr); gap: .35rem 1rem; padding: .75rem 0; border-bottom: 1px solid var(--bax-border); overflow-wrap: anywhere; }
.source-result > :last-child { grid-column: 2; }
@media (max-width: 640px) {
  .source-result { grid-template-columns: minmax(0, 1fr); }
  .source-result > :last-child { grid-column: 1; }
}

.skins { display: grid; grid-template-columns: repeat(auto-fill, minmax(220px, 1fr)); gap: 12px; margin-bottom: 8px; }
.skin-option { display: flex; flex-direction: column; gap: 6px; min-width: 0; padding: 10px; border: 1px solid var(--bax-border); border-radius: var(--bax-radius); background: var(--bax-option-bg); color: var(--bax-fg); font-family: var(--bax-font); cursor: pointer; }
.skin-option:hover { border-color: color-mix(in srgb, var(--bax-accent) 50%, var(--bax-border)); }
.skin-option:has(input:checked) { border-color: var(--bax-accent); box-shadow: inset 0 0 0 1px var(--bax-accent); }
.skin-option:has(input:focus-visible) { outline: 2px solid var(--bax-accent); outline-offset: 2px; }
.skin-option input { margin: 0; accent-color: var(--bax-accent); }
.skin-name { display: flex; align-items: center; gap: 6px; font-weight: 600; }
.skin-description { color: var(--bax-muted); font-size: calc(12px * var(--bax-font-scale)); }
.skin-preview { display: grid; grid-template-columns: 28% minmax(0, 1fr); height: 96px; margin-bottom: 4px; border: 1px solid var(--bax-border); border-radius: var(--bax-radius-sm); overflow: hidden; }
.skin-preview i { display: block; }
.sp-nav { display: flex; flex-direction: column; gap: 6px; padding: 10px 6px; background: var(--bax-nav-bg); border-right: 1px solid var(--bax-border); }
.sp-nav i { height: 6px; border-radius: min(2px, var(--bax-radius-xs)); background: var(--bax-faint); }
.sp-nav i.on { background: var(--bax-muted); box-shadow: -3px 0 0 var(--bax-nav-active-edge); }
.sp-main { display: flex; flex-direction: column; gap: 6px; padding: 8px; }
.sp-card { display: flex; flex-direction: column; gap: 4px; padding: 6px; border: 1px solid var(--bax-border); border-radius: var(--bax-radius-xs); background: var(--bax-surface); }
.sp-head { display: flex; align-items: center; justify-content: space-between; gap: 6px; }
.sp-title { width: 40%; height: 5px; background: var(--bax-muted); box-shadow: calc(-1 * var(--bax-heading-mark)) 0 0 var(--bax-heading-mark-color); }
.sp-value { color: var(--bax-value); font-size: 13px; line-height: 1; /* 固定尺寸框，字号不缩放 */ }
.sp-row { display: flex; align-items: center; gap: 6px; padding: 2px 4px; background: transparent; }
.sp-row.self { background: var(--bax-self-bg); box-shadow: inset 2px 0 0 var(--bax-self-edge); }
.sp-friend, .sp-foe { width: 18px; height: 5px; border-radius: min(2px, var(--bax-radius-xs)); background: var(--bax-friend); }
.sp-foe { background: var(--bax-foe); }
.sp-line { flex: 1; height: 4px; background: var(--bax-faint); }
.sp-button { align-self: flex-end; padding: 1px 8px; border-radius: var(--bax-radius-xs); background: var(--bax-accent); color: var(--bax-on-accent); font-size: 10px; font-weight: 600; /* 固定尺寸框，字号不缩放 */ }
@container style(--bax-panel-finish: glass) {
  .skin-preview { background: var(--bax-mast-art) center / cover; }
  .sp-button {
    background: linear-gradient(to top, color-mix(in srgb, var(--bax-interact) 40%, transparent), transparent), var(--bax-surface);
    border-bottom: 1px solid var(--bax-interact);
    color: var(--bax-fg);
  }
}
.swatch { width: 40px; height: 26px; padding: 0; border: 1px solid var(--bax-border); border-radius: var(--bax-radius-xs); background: var(--bax-surface-2); cursor: pointer; }
.swatch::-webkit-color-swatch-wrapper { padding: 3px; }
.swatch::-webkit-color-swatch { border: 0; border-radius: min(2px, var(--bax-radius-xs)); }
.swatch:focus-visible { outline: 2px solid var(--bax-accent); outline-offset: 2px; }
.code { min-width: 4.5em; font-family: var(--bax-mono); font-size: calc(12px * var(--bax-font-scale)); }
button.small { padding: 2px 8px; font-size: calc(12px * var(--bax-font-scale)); }
.low-contrast { flex-basis: 100%; color: var(--bax-warn); font-size: calc(12px * var(--bax-font-scale)); }
.release-notes { white-space: pre-wrap; overflow-wrap: anywhere; }
input[type="number"] { width: 72px; padding: 5px 8px; border: 1px solid var(--bax-border); border-radius: var(--bax-radius-sm); background: var(--bax-surface-2); color: var(--bax-fg); }
input[type="number"]:focus-visible { outline: 2px solid var(--bax-accent); outline-offset: 2px; }
.card + .card {
  margin-top: calc(16px * var(--bax-density));
}

.grid {
  display: grid;
  grid-template-columns: calc(150px * var(--bax-font-scale)) minmax(0, 1fr);
  gap: calc(10px * var(--bax-density)) 16px;
  align-items: center;
}

.grid > label {
  color: var(--bax-muted);
  font-size: calc(13px * var(--bax-font-scale));
}

.layout-choice {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(calc(240px * var(--bax-font-scale)), 1fr));
  gap: 10px;
}

.layout-option {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 10px 12px;
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-sm);
  cursor: pointer;
}

.layout-option:has(:focus-visible),
.stage-control input:focus-visible {
  outline: 2px solid var(--bax-accent);
  outline-offset: 2px;
}

.stage-heading {
  margin: calc(18px * var(--bax-density)) 0 calc(8px * var(--bax-density));
}

.stage-heading h3 { margin: 0; }
.stage-heading button { margin-inline-start: auto; }

.stage-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 4px 16px;
  padding-block: calc(8px * var(--bax-density));
  border-top: 1px solid var(--bax-divider);
}

.stage-caption { flex: 1 1 20em; }
.stage-caption > label { font-weight: 600; }
.anchor-options { margin-top: 6px; font-size: calc(12px * var(--bax-font-scale)); }
.stage-control {
  flex: 0 1 16em;
  display: grid;
  grid-template-columns: minmax(0, 1fr) 3.5em;
  align-items: center;
  text-align: end;
}
.stage-control input { min-width: 0; }

.layout-option.chosen {
  border-color: var(--bax-accent);
  background: var(--bax-selected-bg);
}

.layout-option svg {
  flex: none;
  width: 44px;
  fill: none;
  stroke: var(--bax-muted);
  stroke-width: 1.5;
}

.layout-option svg .fill {
  fill: var(--bax-muted);
  stroke: none;
}

.layout-option.chosen svg {
  stroke: var(--bax-accent-text);
}

.layout-option.chosen svg .fill {
  fill: var(--bax-accent-text);
}

.layout-option b,
.layout-option small {
  display: block;
}

.layout-option small {
  color: var(--bax-muted);
}

.check {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  margin-right: 12px;
}

.actions {
  margin-top: 12px;
}

.toast {
  position: fixed;
  bottom: 12px;
  right: 16px;
  z-index: 2;
  display: flex;
  align-items: center;
  gap: 12px;
  max-width: min(38em, 80vw);
  padding: 8px 12px;
  overflow-wrap: anywhere;
  background: var(--bax-surface-2);
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-sm);
}

.path {
  font-family: var(--bax-mono);
  font-size: calc(12px * var(--bax-font-scale));
  word-break: break-all;
}
.language-card { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 12px 20px; }
.language-card h2 { margin: 0; }
.language-card p { margin: 4px 0 0; }
.language-options {
  display: inline-flex; flex-wrap: wrap; gap: 2px; padding: 3px;
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-sm);
  background: var(--bax-surface-2);
}
.language-options label {
  flex: 1 0 auto; display: flex; align-items: center; justify-content: center; gap: .5em;
  padding: .45em .8em; border: 1px solid transparent; border-radius: var(--bax-radius-xs);
  color: var(--bax-muted); cursor: pointer;
}
.language-options input { width: 1em; height: 1em; margin: 0; cursor: pointer; }
.language-options label:hover { color: var(--bax-fg); }
.language-options label:has(:checked) { background: var(--bax-selected-bg); border-color: var(--bax-selected-edge); color: var(--bax-fg); }
.language-options label:has(:focus-visible) { outline: 2px solid var(--bax-accent); outline-offset: 1px; }
</style>
