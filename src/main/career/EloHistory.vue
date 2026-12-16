<script setup lang="ts">
import { computed, ref, useId } from "vue";
import type { CareerSummary } from "../../shared/bindings/CareerSummary";
import { tr } from "../../i18n/vue";
import { openStudyHistory } from "../navigation";
import { ratingLabel } from "../study/labels";
import { localDay } from "../study/filters";
import { eloSeries } from "./performance";

const props = defineProps<{ summary: CareerSummary }>();
const gradient = useId();
const active = ref<number>();
const chart = computed(() => {
  const points = eloSeries(props.summary.ratings);
  if (points.length < 2) return null;
  const low = points.reduce((n, p) => Math.min(n, p.value), Infinity);
  const high = points.reduce((n, p) => Math.max(n, p.value), -Infinity);
  const ticks = [...new Set([high, (low + high) / 2, low].map(n => Math.round(n)))];
  const data = points.map((p, i) => ({ ...p, x: i * 1000 / (points.length - 1),
    y: low === high ? 55 : 5 + 100 * (high - p.value) / (high - low) }));
  return { data, ticks, line: data.map(p => p.x + "," + p.y).join(" ") };
});
const current = computed(() => {
  const data = chart.value?.data;
  return data?.[active.value ?? data.length - 1] ?? data?.at(-1);
});
function select(e: PointerEvent) {
  const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
  const fraction = Math.min(1, Math.max(0, (e.clientX - rect.left) / rect.width));
  active.value = Math.round(fraction * ((chart.value?.data.length ?? 1) - 1));
}
function move(step: number) {
  const end = (chart.value?.data.length ?? 1) - 1;
  active.value = Math.max(0, Math.min(end, (active.value ?? end) + step));
}
const caption = computed(() => {
  const p = current.value;
  return p ? [localDay(p.at), p.phase === "before" ? tr("赛前") : tr("赛后"), ratingLabel(Math.round(p.value))].join(" ") : "";
});
</script>

<template>
  <div v-if="chart && current" class="elo-history">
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
        <line v-if="active != null" :x1="current.x" :x2="current.x" y1="0" y2="110" stroke="currentColor" opacity=".65" />
      </svg>
      <i :style="{ left: current.x / 10 + '%', top: current.y / 1.1 + '%' }" />
      <span v-if="active != null" class="caption" :style="{ left: 'clamp(0px, ' + current.x / 10 + '% - 6em, 100% - 12em)' }">{{ caption }}</span>
    </button>
  </div>
</template>

<style scoped>
.elo-history { display: flex; height: clamp(7em, 12cqi, 11em); gap: 1.1em; margin: 1em .55em 0 0; }
.scale { display: flex; flex-direction: column; justify-content: space-between; text-align: right; font-size: .88em; color: var(--bax-soft); }
.scale span:only-child { margin-block: auto; }
.plot { margin-inline: 4px; flex: 1; position: relative; background: none; border: 0; color: var(--bax-accent-text); padding: 0; }
.plot svg { width: 100%; height: 100%; display: block; }
.plot i { position: absolute; width: .55em; height: .55em; transform: translate(-50%, -50%); border-radius: 50%; background: currentColor; }
.caption { position: absolute; top: 0; width: 12em; font-size: .9em; background: var(--bax-surface-solid); border: 1px solid var(--bax-border); padding: .3em .2em; color: var(--bax-fg); }
</style>
