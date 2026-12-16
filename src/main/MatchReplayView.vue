<script setup lang="ts">
import { tr } from "../i18n/vue";
// 独立回放页取得场景后才加载查看器和 three.js。
// 界面配色跟随当前皮肤：replay-skin.css 把查看器的 --rv-* 变量接到皮肤上，地图主题由皮肤的 --bax-replay-theme 指定。
import { onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";

import { briefingTheme, replayThemes, type ReplayTheme } from "../replay/theme";
import ReplaySmokeColors from "./ReplaySmokeColors.vue";
import ReplayNotes from "./ReplayNotes.vue";
import type { ReplayTarget } from "./navigation";
import { captureTime, positionReplay } from "./review";
import { ReplayViewer, type ViewerPalette } from "../replay/viewer";
import { errorText } from "../shared/engine";
import { appearanceRevision } from "../shared/skin";
import type { ReplaySceneFile } from "../shared/bindings/ReplaySceneFile";
import "./replay-skin.css";

const props = defineProps<{ scene: ReplaySceneFile; target: ReplayTarget | null; observer: number | null; palette: ViewerPalette }>();
const activeObserver = ref<number | null>(null);

const host = ref<HTMLDivElement | null>(null);
const error = ref("");
const selectedSupply = ref<string | null>(null);
let viewer: ReplayViewer | null = null;
let revision = 0;
const ready = ref(false);
function position(target: ReplayTarget | null) {
  if (viewer && ready.value) positionReplay(viewer, props.scene.match, target ?? { id: props.scene.match });
}
function bookmarkTime() {
  return viewer && ready.value ? captureTime(viewer) : undefined;
}
const mapTheme = shallowRef(briefingTheme);
const colorHost = shallowRef<HTMLElement | null>(null);
function setSmokeColors(smoke: ReplayTheme["smoke"]) {
  viewer?.setTheme({ ...mapTheme.value, smoke });
}

const skinVar = (name: string) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();

/** 当前皮肤指定的回放地图主题；不认识的 id 用简报台。 */
function skinTheme() {
  const id = skinVar("--bax-replay-theme");
  return replayThemes.find(theme => theme.id === id) ?? briefingTheme;
}

/**
 * 回放地图总是深色。战报配色里的队伍色是为页面调的，浅色皮肤的偏暗，画面上换成皮肤给的同色相亮色
 * （--bax-replay-alpha 等，深色皮肤里两者相同，什么也不换）。自定义的玩家色是用户自己选的，不动。
 */
function onMap(palette: ViewerPalette): ViewerPalette {
  const swap = new Map<string, string>();
  for (const key of ["friend", "foe", "alpha", "bravo"]) {
    const page = skinVar(`--bax-${key}`).toLowerCase(), map = skinVar(`--bax-replay-${key}`).toLowerCase();
    if (page && map && page !== map) swap.set(page, map);
  }
  if (!swap.size) return palette;
  const color = (value: string) => swap.get(value.toLowerCase()) ?? value;
  return {
    ...palette,
    teams: { alpha: color(palette.teams.alpha), bravo: color(palette.teams.bravo) },
    stylesFor: players => new Map([...palette.stylesFor(players)].map(([id, style]) => [id, { ...style, color: color(style.color) }])),
  };
}

async function load() {
  if (!viewer) return;
  const request = ++revision;
  error.value = "";
  ready.value = false;
  activeObserver.value = null;
  viewer.clear("正在整理回放…");
  try {
    await viewer.load(props.scene, props.observer);
    if (request === revision && viewer) {
      activeObserver.value = viewer.observer;
      // 载入地图期间，调用方可能已切换到同一场回放的另一位玩家。
      if (props.observer !== null && props.observer !== activeObserver.value) setObserver(props.observer);
      ready.value = true;
      position(props.target);
    }
  } catch (e) {
    if (request !== revision || !viewer) return;
    error.value = errorText(e);
    viewer.clear("回放无法播放。");
  }
}

onMounted(() => {
  try {
    const theme = skinTheme();
    mapTheme.value = theme;
    viewer = new ReplayViewer(host.value!, { maps: `${import.meta.env.BASE_URL}replay-maps/`, palette: onMap(props.palette), theme });
    viewer.onChange = () => { selectedSupply.value = viewer?.selectedSupplyText ?? null; };
    colorHost.value = viewer.root.querySelector(".rv-team-controls");
    void load();
  } catch (e) {
    host.value?.replaceChildren();
    error.value = errorText(e);
  }
});
onBeforeUnmount(() => {
  revision++;
  viewer?.dispose();
  viewer = null;
});
watch(() => props.scene, () => void load());
// 同一场的新定位无需重载；载入期间由 load 成功分支读取最新目标。
watch(() => props.target, target => { if (target?.atSeconds != null) position(target); });
watch(() => props.palette, palette => viewer?.setPalette(onMap(palette)));
function setObserver(id: number) {
  if (!viewer) return;
  viewer.setObserver(id);
  activeObserver.value = viewer.observer;
}
watch(() => props.observer, id => { if (id !== null) setObserver(id); });
// 换皮肤或个人调整后：地图主题与画面上的队伍色可能变了，画布上的读数（击毁报幕、轨迹图图例）要按新配色重画。
// 战报配色本身也依赖外观，上面的 palette 监听通常会先触发；这里再设一次，setPalette 对相同的颜色不做事
watch(appearanceRevision, () => {
  if (!viewer) return;
  viewer.setPalette(onMap(props.palette));
  const theme = skinTheme();
  if (theme.id === mapTheme.value.id) viewer.refreshStyle();
  else mapTheme.value = theme;
});
</script>

<template>
  <div class="match-replay">
    <ReplayNotes v-if="ready" :key="scene.match" :id="scene.match" available :capture="bookmarkTime"
      @jump="position({ id: scene.match, atSeconds: $event })" />
    <label v-if="palette.playerColors && scene.players.length > 1" class="perspective">
      {{ tr("回放配色视角") }}
      <select :value="activeObserver ?? undefined" :disabled="activeObserver === null" @change="setObserver(Number(($event.target as HTMLSelectElement).value))">
        <option v-for="player in scene.players" :key="player.id" :value="player.id">
          {{ player.name || tr("玩家 #{0}", player.id) }}
        </option>
      </select>
    </label>
    <div ref="host" class="viewer bax-replay" />
    <Teleport v-if="colorHost" :to="colorHost">
      <ReplaySmokeColors :match="scene.match" :theme="mapTheme" @change="setSmokeColors" />
    </Teleport>
    <p v-if="selectedSupply" class="hint">{{ selectedSupply }}</p>
    <p v-if="error" class="error" role="alert">{{ error }}</p>
    <p class="hint">{{ tr("回放打开时默认总览本局目标区，点击「回到总览」可恢复初始视角。左键拖动旋转，中键或右键拖动平移。默认点选单位或在单位上向上滚轮即可聚焦跟随，向下滚轮或平移可退出。右上角菜单可打开轨迹图，点击底部「返回回放」即可退出。F1 隐藏或显示回放界面。点一下画面后，空格播放暂停，← → 前后五秒。") }}</p>
  </div>
</template>

<style scoped>
.match-replay { margin-top: 10px; }
.perspective { display: flex; align-items: center; gap: 8px; margin-bottom: 8px; }
.viewer {
  height: max(380px, calc(100dvh - 240px));
  border-radius: var(--bax-radius-sm);
  overflow: hidden;
  border: 1px solid var(--bax-border);
}
.match-replay p { margin: 6px 0 0; }
.viewer :deep(.rv-legend) { order: 1; }
.match-replay:has(.rv-ui-hidden) .hint { visibility: hidden; }
</style>
