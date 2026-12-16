<script setup lang="ts">
import { computed, onBeforeUnmount, ref, useId } from "vue";
import type { CareerSummary } from "../../shared/bindings/CareerSummary";
import { tr } from "../../i18n/vue";
import { openStudyHistory } from "../navigation";
import { ratingLabel } from "../study/labels";
import { localDay } from "../study/filters";
import type { eloSeries } from "./performance";

const props = defineProps<{ summary: CareerSummary; points: ReturnType<typeof eloSeries> }>();
const cursor = defineModel<number | null>({ required: true });
onBeforeUnmount(() => { cursor.value = null; });
const gradient = useId();
const active = ref<number>();
const chart = computed(() => {
  const { points } = props;
  if (points.length < 2) return null;
  const low = points.reduce((n, p) => Math.min(n, p.value), Infinity);
  const high = points.reduce((n, p) => Math.max(n, p.value), -Infinity);
  const ticks = [...new Set([high, (low + high) / 2, low].map(n => Math.round(n)))];
  const data = points.map((p, i) => ({ ...p, x: i * 1000 / (points.length - 1),
    y: low === high ? 55 : 5 + 100 * (high - p.value) / (high - low) }));
  return { data, ticks, line: data.map(p => p.x + "," + p.y).join(" ") };
});
const index = computed(() => cursor.value ?? props.points.length - 1);
const locked = computed(() => cursor.value != null && index.value < props.points.length - 1);
function scrub(event: Event) {
  const next = (event.target as HTMLInputElement).valueAsNumber;
  active.value = undefined;
  cursor.value = next < props.points.length - 1 ? next : null;
}
const current = computed(() => {
  const data = chart.value?.data;
  return data?.[active.value ?? index.value] ?? data?.at(-1);
});
function select(e: PointerEvent) {
  const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
  const fraction = Math.min(1, Math.max(0, (e.clientX - rect.left) / rect.width));
  active.value = Math.round(fraction * ((chart.value?.data.length ?? 1) - 1));
}
function move(step: number) {
  const end = (chart.value?.data.length ?? 1) - 1;
  active.value = Math.max(0, Math.min(end, (active.value ?? index.value) + step));
}
function describe(p?: typeof props.points[number]) {
  return p ? [localDay(p.at), p.phase === "before" ? tr("赛前") : tr("赛后"), ratingLabel(Math.round(p.value))].join(" ") : "";
}
const caption = computed(() => describe(current.value));
</script>

<template>
  <div v-if="chart && current" class="elo-history">
    <label :for="gradient + '-range'">{{ tr("回看") }}</label>
    <input :id="gradient + '-range'" type="range" min="0" :max="points.length - 1" :value="index"
      :aria-valuetext="describe(points[index])" :title="tr('拖动查看当时的雷达和场均数据，拖到最右端恢复当前区间。')"
      :style="{ '--progress': (index * 100 / (points.length - 1)) + '%' }"
      @input="scrub" @keydown.esc="cursor = null" />
    <div class="scale">
      <span v-for="tick in chart.ticks" :key="tick">{{ ratingLabel(tick) }}</span>
    </div>
    <button type="button" class="plot" :aria-label="caption + ' · ' + tr('查看比赛')"
      @pointermove="select" @pointerdown="select" @pointerleave="active = undefined" @blur="active = undefined"
      @keydown.left.prevent="move(-1)" @keydown.right.prevent="move(1)" @click="openStudyHistory(summary.filter, current.matchId)">
      <svg viewBox="0 0 1000 110" preserveAspectRatio="none" aria-hidden="true">
        <defs><linearGradient :id="gradient" x2="0" y2="1">
          <stop stop-color="currentColor" stop-opacity=".27" />
          <stop offset="1" stop-color="currentColor" stop-opacity="0" />
        </linearGradient></defs>
        <path d="M0 5H1000 M0 55H1000 M0 105H1000" stroke="var(--bax-border)" stroke-width="1" />
        <polygon :points="'0,110 ' + chart.line + ' 1000,110'" :fill="'url(#' + gradient + ')'" />
        <polyline :points="chart.line" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round" vector-effect="non-scaling-stroke" />
        <g v-if="locked">
          <rect :x="chart.data[index].x" y="0" :width="1000 - chart.data[index].x" height="110" fill="var(--bax-surface)" opacity=".7" />
          <line :x1="chart.data[index].x" :x2="chart.data[index].x" y1="0" y2="110" stroke="currentColor" stroke-dasharray="4 3" vector-effect="non-scaling-stroke" />
        </g>
        <line v-if="active != null" :x1="current.x" :x2="current.x" y1="0" y2="110" stroke="currentColor" opacity=".65" />
      </svg>
      <i :style="{ left: current.x / 10 + '%', top: current.y / 1.1 + '%' }" />
      <span v-if="active != null || locked" class="caption" :class="{ below: current.y < 55 }" :style="{ left: 'clamp(0px, ' + current.x / 10 + '% - 6em, 100% - 12em)' }">{{ caption }}</span>
    </button>
  </div>
</template>

<style scoped>
.elo-history { display: grid; grid-template-columns: auto minmax(0, 1fr); grid-template-rows: auto clamp(6.8em, 11cqi, 11em); gap: .24em .8em; margin: .45em .55em 0 0; }
label { color: var(--bax-soft); font-size: .9em; text-align: right; align-self: center; }
input[type=range] { appearance: none; width: 100%; height: 1.7em; padding: 0; margin: 0; cursor: ew-resize; border: none; background: transparent; }
input::-webkit-slider-runnable-track {
  height: 4px; border-radius: 2px;
  background: linear-gradient(to right, var(--bax-accent-text) var(--progress), var(--bax-border) var(--progress));
}
input::-webkit-slider-thumb { appearance: none; width: 14px; height: 14px; margin-top: -5px; border-radius: 50%; background: var(--bax-accent-text); border: 2px solid var(--bax-surface-solid); outline: 1px solid var(--bax-accent-text); }
input:is(:hover, :focus-visible)::-webkit-slider-thumb { outline-width: 2px; }
.scale { display: flex; flex-direction: column; justify-content: space-between; text-align: right; font-size: .88em; color: var(--bax-soft); }
.scale span:only-child { margin-block: auto; }
.plot { margin-inline: 7px; min-width: 0; position: relative; background: none; border: 0; color: var(--bax-accent-text); padding: 0; }
.plot svg { width: 100%; height: 100%; display: block; }
.plot i { position: absolute; width: .55em; height: .55em; transform: translate(-50%, -50%); border-radius: 50%; background: currentColor; }
.caption.below { top: auto; bottom: 0; }
.caption { position: absolute; top: 0; width: min(100%, 12em); pointer-events: none; text-wrap: balance; font-size: .9em; background: var(--bax-surface-solid); border: 1px solid var(--bax-border); padding: .3em .2em; color: var(--bax-fg); }
</style>
