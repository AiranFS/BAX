<script setup lang="ts">
import { invoke } from "@tauri-apps/api/core";
import { computed, onMounted, onUnmounted, ref, shallowRef } from "vue";
import { locale } from "../../i18n/vue";
import { errorText } from "../../shared/engine";

import { validList, type Options, type RGB, type Status, type ControlAction as Action } from "./lastseen-model";
import LastSeenHistory from "./LastSeenHistory.vue";
import LastSeenPreview from "./LastSeenPreview.vue";

const text = (zh: string, en: string) => locale.value === "en" ? en : zh;
const status = shallowRef<Status>();
const runtime = computed(() => status.value?.runtime);
const draft = ref<Options>();
const baseline = ref("");
const dirty = computed(() => !!draft.value && baseline.value !== JSON.stringify(draft.value));
const conflict = computed(() => dirty.value && baseline.value !== JSON.stringify(status.value?.options));
const busy = ref(false);
const pollError = ref("");
const actionError = ref("");
const saved = ref(false);
let timer: number | undefined;
let generation = 0;
let disposed = false;

function reset() {
  const options = status.value?.options;
  if (!options) return;
  baseline.value = JSON.stringify(options);
  draft.value = structuredClone(options);
  saved.value = false;
  actionError.value = "";
}

async function request(action?: Action) {
  if (disposed || busy.value) return;
  window.clearTimeout(timer);
  const id = ++generation;
  if (action) {
    busy.value = true;
    saved.value = false;
    actionError.value = "";
  }
  try {
    const next = action ? await invoke<Status>("lastseen_control", { action }) : await invoke<Status>("lastseen_status");
    if (disposed || id !== generation) return;
    const saving = typeof action === "object" && "save" in action;
    next.options = Object.assign({ inferenceBackend: "auto", exclusions: [] }, next.options);
    status.value = next;
    pollError.value = "";
    if (saving) { reset(); saved.value = true; }
    else if (!dirty.value && baseline.value !== JSON.stringify(next.options)) reset();
  } catch (error) {
    if (disposed || id !== generation) return;
    if (action) actionError.value = errorText(error);
    else pollError.value = errorText(error);
  } finally {
    if (!disposed && id === generation) {
      busy.value = false;
      timer = window.setTimeout(() => request(), pollError.value ? 5000 : 1000);
    }
  }
}

onMounted(() => { void request(); });
onUnmounted(() => { disposed = true; window.clearTimeout(timer); });

const caption = computed(() => {
  if (!status.value?.enabled) return text("已关闭", "Off");
  if (!runtime.value) return text("休眠 · 等待实战", "Idle · waiting for a live match");
  if (!runtime.value.running) return text("运行已中断", "Interrupted");
  return runtime.value.focused ? text("运行中", "Running") : text("等待游戏回到前台", "Waiting for game focus");
});
const source = computed(() => ({
  game: text("游戏配色", "Game colors"), cached: text("读取失败，沿用上次配色", "Read failed, using last known colors"),
  default: text("未读取到游戏配色，使用默认值", "Game colors unavailable, using defaults"),
})[status.value?.source ?? "default"]);
function slotName(i: number) {
  if (i === 0) return text("自己", "Player");
  if (i === 1) return text("转交", "Transferred");
  return i < 6 ? text("友军 ", "Ally ") + (i - 1) : text("敌军 ", "Enemy ") + (i - 5);
}
function hex(rgb: RGB) {
  return "#" + rgb.map(n => n.toString(16).padStart(2, "0")).join("").toUpperCase();
}
function setColor(i: number, event: Event) {
  const color = (event.target as HTMLInputElement).value;
  const byte = (start: number) => parseInt(color.slice(start, start + 2), 16);
  if (draft.value) draft.value.overrides[i] = [byte(1), byte(3), byte(5)];
}
function submit() {
  if (draft.value && !busy.value && validList(draft.value.exclusions) && !conflict.value && dirty.value) void request({ save: draft.value });
}
</script>

<template>
  <div class="lastseen">
    <section class="card">
      <div class="row header">
        <h2>{{ text("最后目击", "Last seen") }}</h2>
        <span v-if="status" role="status" :class="runtime?.focused ? 'ok' : 'hint'">{{ caption }}</span>
        <span v-else-if="!pollError" role="status" class="hint">{{ text("正在读取状态…", "Loading…") }}</span>
        <div v-if="status" class="row actions" :aria-busy="busy">
          <button :disabled="busy || !runtime" @click="request('clear')">{{ text("清除标记", "Clear markers") }}</button>
          <button class="primary" :disabled="busy" @click="request({ enable: !status.enabled })">
            {{ status.enabled ? text("停用", "Disable") : text("启用", "Enable") }}
          </button>
        </div>
      </div>
      <p class="hint">{{ text("仅标记曾经看见的位置。部署或交战时自动启动，离开对局后清空。每次打开 BAX 需重新启用。", "Marks previously seen locations during deployment and battle. Clears after each match. Enable once per BAX session.") }}</p>
      <div v-if="pollError" class="row error" role="alert">{{ pollError }} <button :disabled="busy" @click="request()">{{ text("重试", "Retry") }}</button></div>
      <p v-if="status?.error || status?.trayError || runtime?.error" class="error" role="alert">{{ [status?.error, status?.trayError, runtime?.error].filter(Boolean).join(' · ') }}</p>
      <dl v-if="runtime" class="metrics">
        <div><dt>{{ text("采集 / 绘制", "Capture / render") }}</dt><dd>{{ Math.round(runtime.capture_fps) }} / {{ Math.round(runtime.render_fps) }} FPS</dd></div>
        <div><dt>{{ text("标记数", "Markers") }}</dt><dd>{{ runtime.markers }}</dd></div>
        <div><dt>{{ text("实际采集", "Capture") }}</dt><dd>{{ runtime.actual_backend || runtime.backend }}</dd></div>
        <div><dt>{{ text("地图预设", "Map preset") }}</dt><dd>{{ runtime.preset }}</dd></div>
        <div><dt>{{ text("识别模型", "Model") }}</dt><dd>{{ runtime.model || '—' }}</dd></div>
        <div><dt>{{ text("信息窗排除区 (px)", "Excluded HUD (px)") }}</dt><dd>{{ status?.exclusion?.join(', ') || '—' }}</dd></div>
        <div><dt>{{ text("实际推理后端", "Active inference backend") }}</dt><dd>{{ runtime.inference_backend || '—' }}</dd></div>
      </dl>
      <LastSeenHistory v-if="runtime" :rows="runtime.history ?? []" :text="text" />
    </section>
    <form v-if="draft && status" class="card" @submit.prevent="submit" @input="saved = false">
      <h2>{{ text("采集与标记", "Capture and markers") }}</h2>
      <fieldset :disabled="busy">
        <div class="row fields">
          <label>{{ text("采集方式", "Backend") }}
            <select v-model="draft.backend"><option value="dxgi">DXGI</option><option value="wgc">WGC</option></select>
          </label>
          <label>{{ text("推理后端", "Inference backend") }}
            <select v-model="draft.inferenceBackend">
              <option value="auto">{{ text("自动", "Auto") }}</option><option value="cpu">CPU</option><option value="directml">DirectML</option>
            </select>
          </label>
          <label>{{ text("目标帧率 (FPS)", "Target FPS") }}
            <input v-model.number="draft.targetFps" type="number" required min="15" max="240" step="1" />
          </label>
          <label>{{ text("保留时间 (秒)", "Duration (s)") }}
            <input v-model.number="draft.ttlSec" type="number" required min="1" max="120" step="0.1" />
          </label>
        </div>
        <div class="row palette-head">
          <h3>{{ text("单位标签颜色", "Unit label colors") }}</h3>
          <span class="hint">{{ source }}</span>
          <button type="button" class="actions" @click="request('refresh')">{{ text("重新读取", "Refresh") }}</button>
          <button type="button" :disabled="!draft.overrides.some(Boolean)" @click="draft.overrides.fill(null)">{{ text("全部跟随游戏", "Reset all") }}</button>
        </div>
        <p class="hint">{{ text("开局及对局中每 10 秒读取一次。点色块可手动覆盖单个槽位，点“还原”恢复自动跟随。", "Read at match start and every 10 seconds during play. Select a swatch to override a slot. Reset restores the game color.") }}</p>
        <div class="groups">
          <div v-for="(indices, group) in [[0,1,2,3,4,5], [6,7,8,9,10]]" :key="group">
            <div v-for="i in indices" :key="i" class="slot">
              <label :for="'ls-color-' + i">{{ slotName(i) }}</label>
              <input :id="'ls-color-' + i" type="color" :value="hex(draft.overrides[i] ?? status.gameColors[i])" @input="setColor(i, $event)" />
              <span class="num">{{ hex(draft.overrides[i] ?? status.gameColors[i]) }}</span>
              <button v-if="draft.overrides[i]" type="button" :aria-label="text('还原 ', 'Reset ') + slotName(i)" @click="draft.overrides[i] = null">{{ text("还原", "Reset") }}</button>
              <span v-else class="hint">{{ text("自动", "Auto") }}</span>
            </div>
          </div>
        </div>
        <LastSeenPreview :text="text" :slot-name="slotName" :busy="busy" :running="!!runtime?.running"
          v-model:rects="draft.exclusions" @pick="(i, rgb) => { if (draft && !busy) draft.overrides[i] = rgb }" />
      </fieldset>
      <p v-if="conflict" class="error" role="alert">{{ text("设置已在别处更改，请重新载入后再编辑。", "Settings changed elsewhere. Reload before editing again.") }}</p>
      <p v-if="actionError" class="error" role="alert">{{ actionError }}</p>
      <div class="row footer">
        <span role="status" class="hint">{{ busy ? text("正在处理…", "Applying…") : dirty ? text("有未保存的更改", "Unsaved changes") : saved ? text("已保存", "Saved") : '' }}</span>
        <button type="button" class="actions" :disabled="busy || !dirty" @click="reset">{{ conflict ? text("重新载入", "Reload") : text("撤销修改", "Revert") }}</button>
        <button class="primary" :disabled="busy || !dirty || conflict || !validList(draft.exclusions)">{{ text("保存设置", "Save settings") }}</button>
      </div>
    </form>
  </div>
</template>

<style scoped>
.lastseen { display: grid; gap: calc(14px * var(--bax-density)); overflow-wrap: anywhere; }
.header h2, .palette-head h3, .metrics dd { margin: 0; }
.actions { margin-inline-start: auto; }
.metrics, .groups { display: grid; gap: 8px 24px; }
.metrics { grid-template-columns: repeat(auto-fit, minmax(min(100%, 13rem), 1fr)); margin-bottom: 0; font-variant-numeric: tabular-nums; }
.metrics dt { color: var(--bax-muted); font-size: .88em; }
fieldset { border: 0; margin: 0; padding: 0; min-width: 0; }
.fields { gap: 12px 24px; }
.fields label { display: grid; gap: 4px; }
.fields input, .fields select { padding: 5px 8px; min-width: 7rem; border: 1px solid var(--bax-border); border-radius: var(--bax-radius-sm); background: var(--bax-surface-2); color: var(--bax-fg); }
.palette-head, .footer { margin-top: calc(16px * var(--bax-density)); padding-top: calc(12px * var(--bax-density)); border-top: 1px solid var(--bax-border); }
.groups { grid-template-columns: repeat(auto-fit, minmax(min(100%, 20rem), 1fr)); }
.slot { display: grid; grid-template-columns: minmax(4em, 1fr) 2.4em 6em 4.5em; align-items: center; gap: 6px; min-height: 2.7em; }
.slot button { padding: 3px 6px; }
.slot .hint { text-align: center; }
.slot input { cursor: pointer; width: 100%; height: 1.8em; padding: 0; border: 0; background: transparent; }
.slot .num { font-family: var(--bax-mono); }
</style>
