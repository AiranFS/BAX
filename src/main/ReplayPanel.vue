<script setup lang="ts">
import { computed, defineAsyncComponent, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import { tr } from "../i18n/vue";
import { parseReplayLabelCode } from "../replay/label-colors";
import type { ReplayLabelColors } from "../replay/theme";
import type { ReplaySceneFile } from "../shared/bindings/ReplaySceneFile";
import { commands, errorText, useSnapshot } from "../shared/engine";
import { reportPalette } from "../shared/report-player-colors";
import { useSetting } from "../shared/settings";
import { currentTab, openReplay, selectedReplay } from "./navigation";
import { colors, useReportPalette } from "./report-chart";

const MatchReplayView = defineAsyncComponent(() => import("./MatchReplayView.vue"));
const snapshot = useSnapshot();
const scene = shallowRef<ReplaySceneFile | null>(null);
const panel = ref<HTMLElement>();
onMounted(() => { panel.value?.closest("main")?.scrollTo(0, 0); });
const busy = ref("");
const error = ref("");
let revision = 0;

watch(selectedReplay, async target => {
  const request = ++revision;
  busy.value = error.value = "";
  if (target && target.id === scene.value?.match) return;
  scene.value = null;
  if (!target || currentTab.value !== "replay") return;
  busy.value = tr("正在查找本机回放…");
  try {
    const local = await commands.replayScene(target.id);
    if (request === revision && local?.match === target.id) scene.value = local;
  } catch (err) {
    if (request === revision) error.value = errorText(err);
  } finally {
    if (request === revision) busy.value = "";
  }
}, { immediate: true, flush: "sync" });
onBeforeUnmount(() => { revision++; });

async function openFile(source: "file" | "download") {
  const target = selectedReplay.value;
  if (busy.value) return;
  if (source === "download" && !target) return;
  const request = ++revision;
  busy.value = source === "download" ? tr("正在下载回放…") : tr("正在选择并读取回放…");
  try {
    const next = source === "download" && target ? await commands.downloadReplay(target.id) : await commands.importReplay();
    if (!next || request !== revision) return;
    error.value = "";
    scene.value = next;
    if (next.match !== target?.id) openReplay({ id: next.match });
  } catch (err) {
    if (request === revision) error.value = errorText(err);
  } finally {
    if (request === revision) busy.value = "";
  }
}

// 只补可读地图名；地图资源仍由回放自身的场景键 map 定位。
const mapName = computed(() => selectedReplay.value?.map);
const displayScene = computed(() => {
  const file = scene.value;
  return file && mapName.value ? { ...file, mapName: mapName.value } : file;
});

const selfId = computed(() => selectedReplay.value?.selfId ?? snapshot.value?.selfId ?? null);
const observer = computed(() => selectedReplay.value?.observer ?? selfId.value);
const { customEnabled, palette } = useReportPalette();
const labelSettings = useSetting(snapshot, "ui.replayLabelColors");
const gameColors = shallowRef<ReplayLabelColors | null>(null);
const importedColors = computed(() => parseReplayLabelCode(labelSettings.value.code));

watch([scene, () => labelSettings.value.source], async ([replay, source], _, onCleanup) => {
  gameColors.value = null;
  if (!replay || source !== "game") return;
  let active = true;
  onCleanup(() => { active = false; });
  const colors = await commands.replayLabelColors().catch(() => null);
  if (active) gameColors.value = colors;
});

const mapPalette = computed(() => {
  const players = scene.value?.players ?? [];
  const teamOf = (id: number | null) => players.find(p => p.id === id)?.team;
  const team = selectedReplay.value?.team ?? teamOf(observer.value);
  const teams = customEnabled.value && (team === "alpha" || team === "bravo")
    ? { alpha: team === "alpha" ? colors.value.friend : colors.value.foe, bravo: team === "bravo" ? colors.value.friend : colors.value.foe }
    : { alpha: colors.value.alpha, bravo: colors.value.bravo };
  const fallback = reportPalette(selectedReplay.value?.roster ?? [], selfId.value, teamOf(selfId.value) ?? team ?? null,
    customEnabled.value ? palette.value : null, teams);
  const source = labelSettings.value.source;
  const playerColors = source === "game" ? gameColors.value : source === "import" ? importedColors.value : null;
  return playerColors ? { ...fallback, playerColors } : fallback;
});
</script>

<template>
  <section ref="panel" class="card replay-page">
    <header class="row">
      <h2>{{ tr("对局回放") }}</h2>
      <span v-if="selectedReplay && !scene" class="hint num">{{ tr("对局 ID {0}", selectedReplay.id) }}</span>
      <button type="button" :disabled="!!busy" @click="openFile('file')">{{ tr("打开回放文件…") }}</button>
    </header>
    <p v-if="busy" role="status" class="hint">{{ busy }}</p>
    <p v-else-if="error" role="alert" class="error">{{ error }}</p>
    <MatchReplayView v-if="displayScene" :scene="displayScene" :target="selectedReplay" :observer="observer" :palette="mapPalette" />
    <div v-else-if="!busy && selectedReplay" class="empty">
      <p v-if="!error">{{ tr("本机未找到本场回放。") }}</p>
      <button type="button" class="primary" @click="openFile('download')">{{ tr("下载并播放") }}</button>
    </div>
    <p v-else-if="!busy" class="hint">{{ tr("选择 Broken Arrow 回放文件（.replay.zip），或从战报打开一场回放。") }}</p>
  </section>
</template>

<style scoped>
.replay-page { min-width: 0; }
header { flex-wrap: wrap; }
header h2 { margin: 0; }
header button { margin-inline-start: auto; }
.empty { margin-block-start: 16px; }
</style>
