<script setup lang="ts">
import { locale, tr } from "../i18n/vue";
import { computed, ref, shallowRef, watch } from "vue";
import { commands, errorText, useAppStatus, useSnapshot, type BanReminder } from "../shared/engine";
import { useSetting } from "../shared/settings";
import { openPlayer } from "./navigation";
import { badgeGroups, badgeSymbol, badgeNames, displayPages, displaySettings, displaySettingsKey, featureName, overlayModes,
  includesMaggot, includesStrength, pageRating, placement, ratingModes, type DisplayPage, type DisplaySettings, type PageOverride } from "../shared/player-display";
import PlayerDisplayOverrides from "./PlayerDisplayOverrides.vue";
import PlayerRatingBadge from "../shared/PlayerRatingBadge.vue";
import type { StrengthRating } from "../shared/bindings/StrengthRating";
import type { PlayerRating } from "../shared/usePlayerRatings";

const snapshot = useSnapshot();
const appearance = useSetting(snapshot, "ui.overlay");
defineProps<{ savingExperiment: boolean }>();
defineEmits<{ forecast: [event: Event] }>();
const showHistory = ref(false);
const history = shallowRef<BanReminder[]>([]);
const loadingHistory = ref(false);
let historyRequest = 0;
async function loadHistory() {
  if (!showHistory.value) return;
  const request = ++historyRequest;
  loadingHistory.value = true;
  failure.value = "";
  history.value = [];
  try {
    const rows = await commands.banHistory();
    if (request === historyRequest) history.value = rows;
  }
  catch (error) { if (request === historyRequest) failure.value = errorText(error); }
  finally { if (request === historyRequest) loadingHistory.value = false; }
}
async function openBanList() {
  failure.value = "";
  try { await commands.openBatraceBans(); }
  catch (error) { failure.value = errorText(error); }
}
const appStatus = useAppStatus();
watch([() => appStatus.value?.notice?.id, () => appStatus.value?.banMonitorAll], loadHistory);
async function toggleBanMonitor(event: Event, key: "banMonitorEnabled" | "banMonitorAll") {
  if (!appStatus.value) return;
  const input = event.target as HTMLInputElement;
  const next = { ...appStatus.value, [key]: input.checked };
  saving.value = true;
  failure.value = "";
  try { await commands.setBanMonitor(next.banMonitorEnabled, next.banMonitorAll); }
  catch (e) { input.checked = appStatus.value[key]; failure.value = errorText(e); }
  finally { saving.value = false; }
}
const form = shallowRef(displaySettings(snapshot.value));
const saving = ref(false);
const failure = ref("");
watch(() => displaySettings(snapshot.value), next => {
  if (!saving.value) form.value = next;
});
async function save(next: DisplaySettings) {
  if (!snapshot.value || saving.value) return;
  saving.value = true;
  failure.value = "";
  form.value = next;
  try {
    await commands.setUiSetting(displaySettingsKey, next);
  } catch (error) {
    form.value = displaySettings(snapshot.value);
    failure.value = errorText(error);
  } finally {
    saving.value = false;
  }
}
function enabled(key: string) { return !form.value.hidden.includes(key); }
function toggle(keys: string[], event: Event) {
  const checked = (event.target as HTMLInputElement).checked;
  const hidden = new Set(form.value.hidden);
  for (const key of keys) {
    if (checked) hidden.delete(key);
    else hidden.add(key);
  }
  void save({ ...form.value, hidden: [...hidden] });
}
function setOverride(page: DisplayPage, options: PageOverride) {
  const pages = { ...form.value.pages };
  if (Object.keys(options).length) pages[page] = options;
  else delete pages[page];
  void save({ ...form.value, pages });
}
const page = ref<Exclude<DisplayPage, "overlay">>("match");
const otherPages = (Object.keys(displayPages) as DisplayPage[]).filter(id => id !== "overlay");
const exceptions = computed(() => otherPages.filter(id => form.value.pages[id]));
const exampleStrength: StrengthRating = { grade: "B+", score: 67, style: "frontline", smurf: false, matches: 12, summaries: 0, career: true };
const exampleMode = computed(() => pageRating(form.value, "overlay"));
const exampleRating = computed<PlayerRating>(() => ({
  strength: includesStrength(exampleMode.value) ? exampleStrength : undefined,
  maggot: includesMaggot(exampleMode.value) ? "3.8 大腿" : undefined,
}));
const exampleKeys = ["unitPreference", "疑", "标", "车"];
const exampleRow = computed(() => exampleKeys.filter(key => placement(form.value, "overlay", key) === "row"));
const exampleCard = computed(() => {
  const labels = exampleKeys.filter(key => placement(form.value, "overlay", key) === "hover").map(featureName);
  if (form.value.overlay === "compact" && includesStrength(exampleMode.value)) labels.unshift(tr("前线型"));
  return labels;
});
</script>

<template>
  <section id="player-display" class="card display-card" aria-labelledby="player-display-heading">
    <h2 id="player-display-heading">{{ tr("玩家信息显示") }}</h2>
    <fieldset class="settings-body" :disabled="!snapshot || saving">
      <div class="display-grid">
        <div class="global-settings">
          <h3>{{ tr("全局显示") }}</h3>
          <fieldset class="rating-choice">
            <legend>{{ tr("玩家评级") }}</legend>
            <div class="segments">
              <label v-for="(label, mode) in ratingModes" :key="mode">
                <input type="radio" name="global-rating" :checked="form.rating === mode" @change="save({ ...form, rating: mode })" />
                <span>{{ label }}</span>
              </label>
            </div>
          </fieldset>
          <div class="groups">
            <div v-for="group in badgeGroups" :key="group.name" class="group">
              <label class="group-toggle">
                <input type="checkbox" :checked="group.symbols.every(enabled)"
                  :indeterminate="group.symbols.some(enabled) && !group.symbols.every(enabled)" @change="toggle(group.symbols, $event)" />
                {{ group.name }}
              </label>
              <details v-if="group.symbols.length > 1">
                <summary :aria-label="tr('细调{0}标签', group.name)">{{ group.symbols.map(badgeSymbol).join(" · ") }}</summary>
                <div class="members">
                  <label v-for="symbol in group.symbols" :key="symbol">
                    <input type="checkbox" :checked="enabled(symbol)" @change="toggle([symbol], $event)" />
                    <span>{{ badgeSymbol(symbol) }} · {{ badgeNames[symbol] }}</span>
                  </label>
                </div>
              </details>
              <small v-else>{{ badgeSymbol(group.symbols[0]) }} · BATrace</small>
            </div>
            <div class="group">
              <label class="group-toggle"><input type="checkbox" :checked="form.showPreviousTags"
                aria-describedby="previous-tags-description" @change="save({ ...form, showPreviousTags: !form.showPreviousTags })" />{{ tr("曾标记") }}</label>
              <small id="previous-tags-description"><span class="sample-badge previous" aria-hidden="true">{{ badgeSymbol("疑") }}</span>
                {{ tr("玩家列表和档案中用虚线框显示历史标签") }}</small>
            </div>
            <div class="group">
              <label class="group-toggle" :title="tr('场均出兵价值占比超过兵种高值门槛时显示。多项超过时，取占比与门槛比值最高的一项。')"><input type="checkbox" :checked="enabled('unitPreference')" @change="toggle(['unitPreference'], $event)" />{{ tr("单位偏好") }}</label>
              <small>{{ tr("兵种标签") }}</small>
            </div>
          </div>
        </div>

        <div class="overlay-settings">
          <h3>{{ tr("悬浮窗") }}</h3>
          <div class="segments" role="radiogroup" :aria-label="tr('悬浮窗显示模式')">
            <label v-for="(label, mode) in overlayModes" :key="mode">
              <input type="radio" name="overlay-mode" :checked="form.overlay === mode" @change="save({ ...form, overlay: mode })" /><span>{{ label }}</span>
            </label>
          </div>
          <p class="mode-hint" v-if="form.overlay === 'compact'">{{ tr("昵称旁保留评级和已开启的「挂、疑、标」，其余已开启的信息可悬停查看。") }}</p>
          <p class="mode-hint" v-else-if="form.overlay === 'custom'">{{ tr("可单独指定评级，以及每个标签出现的位置。") }}</p>
          <p class="mode-hint" v-else>{{ tr("昵称旁使用全局选择的评级和标签。") }}</p>
          <div v-if="appearance.showExperimentalFeatures" class="group forecast-setting">
            <label class="group-toggle"><input id="overlay-air-prediction" type="checkbox" :disabled="savingExperiment"
              :checked="appearance.airPredictionEnabled" aria-describedby="forecast-description" @change="$emit('forecast', $event)" />{{ tr("空军预测") }}</label>
            <small id="forecast-description">{{ tr("在玩家名单下显示敌方首波、后续挂载与整局核弹预估。对局中保留展开。") }}</small>
          </div>
          <div class="preview" :aria-label="tr('悬浮窗昵称示例')">
            <small>{{ tr("昵称预览") }}</small>
            <div class="sample-row">
              <strong>{{ tr("北辰") }}</strong>
              <span v-for="key in exampleRow" :key="key" class="sample-badge" :data-kind="key" :title="featureName(key)">{{ key === "unitPreference" ? tr("侦") : badgeSymbol(key) }}</span>
              <PlayerRatingBadge compact :grade-only="form.overlay === 'compact'" :rating="exampleRating" />
            </div>
            <p v-if="exampleCard.length" class="sample-card"><span>{{ tr("昵称卡") }}</span>{{ exampleCard.join(" · ") }}</p>
          </div>
        </div>
      </div>
      <div v-if="form.overlay === 'custom'" class="custom-overlay">
        <h4>{{ tr("悬浮窗自定义") }}</h4>
        <PlayerDisplayOverrides page="overlay" :settings="form" @change="setOverride('overlay', $event)" />
      </div>
      <details class="page-exceptions">
        <summary><strong>{{ tr("页面例外") }}</strong><small>{{ exceptions.length ? exceptions.map(id => displayPages[id]).join(tr("、")) : tr("其余页面均跟随全局") }}</small></summary>
        <div class="page-picker" role="group" :aria-label="tr('选择例外页面')">
          <button v-for="id in otherPages" :key="id" type="button" :aria-pressed="page === id" @click="page = id">{{ displayPages[id] }}</button>
        </div>
        <PlayerDisplayOverrides :page="page" :settings="form" @change="setOverride(page, $event)" />
      </details>
      <div class="page-exceptions">
        <div class="ban-controls">
          <label class="group-toggle"><input type="checkbox" :checked="appStatus?.banMonitorEnabled ?? false" :disabled="!appStatus"
            aria-describedby="ban-monitor-description" @change="toggleBanMonitor($event, 'banMonitorEnabled')" />{{ tr("封禁监测") }}</label>
          <label class="group-toggle"><input type="checkbox" :checked="appStatus?.banMonitorAll ?? false" :disabled="!appStatus"
            aria-describedby="ban-monitor-description" @change="toggleBanMonitor($event, 'banMonitorAll')" />{{ tr("监测全部封禁榜") }}</label>
          <button type="button" :aria-expanded="showHistory" aria-controls="ban-history" @click="showHistory = !showHistory; loadHistory()">
            {{ tr("本机封禁记录") }}
          </button>
          <button type="button" @click="openBanList" :title="tr('在浏览器中打开 BATrace 公开封禁榜')">
            {{ tr("BATrace 公开榜") }}
            <svg width="12" height="12" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" aria-hidden="true">
              <path d="M7 3H2v11h11V9M9 2h5v5M14 2l-8 8" />
            </svg>
          </button>
        </div>
        <p id="ban-monitor-description" class="mode-hint">
          {{ appStatus?.banMonitorAll ? tr("提醒和记录涵盖全榜玩家。") : tr("仅提醒和显示本机有同场记录的玩家。") }}
          {{ tr("开启监测后每 6 小时检查一次 BATrace 封禁榜。首次只建立基线，此后有玩家新上榜时在对局外提醒一次。") }}
        </p>
        <div v-if="showHistory" id="ban-history" :aria-busy="loadingHistory">
          <p v-if="loadingHistory" class="hint" role="status">{{ tr("正在读取封禁记录…") }}</p>
          <template v-else-if="history.length">
            <p class="hint">{{ tr("本机曾提醒的玩家 · {0} 人", history.length) }}</p>
            <ul>
              <li v-for="player in history" :key="player.id">
                <a :href="`?tab=players&player=${player.id}`" @click.exact.prevent="openPlayer(player.id)">
                  <bdi v-if="player.name">{{ player.name }}</bdi> <span class="num">#{{ player.id }}</span>
                </a>
                <small>{{ player.checkedAt == null ? tr("旧版记录") : tr("本机检查时间：{0}", new Date(player.checkedAt * 1000).toLocaleString(locale)) }}</small>
              </li>
            </ul>
          </template>
          <p v-else-if="!failure" class="hint" role="status">{{ tr("当前范围内暂无封禁提醒记录。") }}</p>
        </div>
      </div>
    </fieldset>
    <p v-if="failure" class="error" role="alert">{{ failure }}</p>
  </section>
</template>

<style scoped>
.display-card { container-type:inline-size; scroll-margin-block:12px; }
fieldset { border:0; padding:0; margin:0; min-width:0; }
.display-grid { display:grid; grid-template-columns:minmax(0,1.05fr) minmax(0,1fr); gap:clamp(18px,4%,40px); }
h3 { font-size:1.02em; margin:0 0 12px; }
h4 { margin:0; }
.rating-choice legend { float:left; margin:5px 12px 4px 0; padding:0; }
.segments { display:inline-flex; flex-wrap:wrap; gap:2px; padding:2px; border:1px solid var(--bax-border); border-radius:var(--bax-radius-sm); }
.segments label { position:relative; cursor:pointer; }
.segments input { position:absolute; opacity:0; width:1px; height:1px; }
.segments span { display:block; padding:4px 10px; border-radius:var(--bax-radius-xs); color:var(--bax-muted); }
.segments input:checked + span, .page-picker [aria-pressed="true"] { color:var(--bax-fg); background:var(--bax-selected-bg); box-shadow:inset 0 -2px 0 var(--bax-selected-edge); }
.segments input:focus-visible + span { outline:2px solid var(--bax-accent); outline-offset:2px; }
.ban-controls { display:flex; align-items:center; gap:12px; flex-wrap:wrap; }
.ban-controls button { display:inline-flex; align-items:center; gap:6px; font-size:.9em; }
.ban-controls button[aria-expanded=true] { border-color:var(--bax-selected-edge); background:var(--bax-selected-bg); }
#ban-history ul { list-style:none; max-height:16rem; overflow:auto; padding:0; margin:0; }
#ban-history li { display:flex; flex-wrap:wrap; align-items:center; justify-content:space-between; gap:4px 12px; padding:8px 0; border-top:1px solid var(--bax-border); }
#ban-history a { overflow-wrap:anywhere; }
#ban-history small { color:var(--bax-muted); }
.forecast-setting { margin:10px 0; }
.groups { margin-top:10px; }
.group { display:grid; grid-template-columns:auto minmax(0,1fr); align-items:baseline; gap:8px; border-top:1px solid var(--bax-border); padding:7px 0; }
.group-toggle, .members label { display:inline-flex; align-items:center; gap:7px; cursor:pointer; }
.group input, .ban-controls input { accent-color:var(--bax-accent); margin:0; }
.group small, .group summary { text-align:right; color:var(--bax-muted); }
.group summary, .page-exceptions summary { cursor:pointer; }
.members { display:grid; gap:7px; margin-top:7px; }
.overlay-settings { border-inline-start:1px solid var(--bax-border); padding-inline-start:clamp(16px,5%,26px); }
.mode-hint, .sample-card { color:var(--bax-muted); font-size:.9em; line-height:1.5; }
.mode-hint { margin:10px 0; }
.preview { background:var(--bax-surface-2); border:1px solid var(--bax-border); border-inline-start:3px solid var(--bax-selected-edge); border-radius:var(--bax-radius-sm); padding:10px 12px; }
.preview > small, .page-exceptions small { color:var(--bax-muted); }
.sample-row { display:flex; flex-wrap:wrap; align-items:center; gap:4px; margin-top:5px; font-variant-numeric:tabular-nums; }
.sample-row strong { margin-inline-end:5px; }
.sample-badge { display:inline-grid; place-items:center; width:1.45em; height:1.45em; border:1px solid currentColor; border-radius:3px; color:var(--bax-badge); font-size:.86em; line-height:1; }
.sample-badge[data-kind="车"] { color:var(--bax-info); }
.sample-badge.previous { border-style:dashed; margin-inline-end:4px; }
.sample-badge[data-kind="unitPreference"] { color:var(--bax-unit-preference); }
.sample-card { display:flex; gap:8px; border-top:1px solid var(--bax-border); padding-top:7px; margin:8px 0 0; }
.sample-card span { flex:none; }
.page-exceptions, .custom-overlay { margin-top:14px; border-top:1px solid var(--bax-border); padding-top:12px; }
.page-exceptions summary small { margin-inline-start:10px; }
.page-picker { display:flex; flex-wrap:wrap; gap:4px; margin:12px 0 0; }
@container (max-width:670px) {
  .display-grid { grid-template-columns:minmax(0,1fr); gap:14px; }
  .overlay-settings { border-inline-start:0; border-top:1px solid var(--bax-border); padding:12px 0 0; }
}
.sample-badge:lang(en) { width: auto; min-width: 1.45em; padding-inline: .22em; white-space: nowrap; }
</style>
