<script setup lang="ts">
import { computed, useId } from "vue";
import { locale, tr } from "../../i18n/vue";
import { useSnapshot } from "../../shared/engine";
import { calibratedAxes, combatAxes, preferenceAxes } from "../../shared/player-analysis";
import { useRadarBaselines } from "../../shared/settings";
import { radarSeries } from "./performance";

const props = defineProps<{
  preference?: boolean;
  values: (number | null)[];
  baseline?: (number | null)[];
  compare: boolean;
  referenceLabel: string;
}>();
const gradient = useId();
const settings = useRadarBaselines(useSnapshot());
const axes = computed(() => calibratedAxes(props.preference ? preferenceAxes : combatAxes, settings.value));
const heading = computed(() => props.preference ? tr("单位偏好") : tr("作战效能"));
const series = computed(() => radarSeries(axes.value, props.values, props.baseline));
const available = computed(() => series.value.current.some(n => n != null));
function point(i: number, radius: number) {
  const angle = 2 * Math.PI * i / axes.value.length;
  return { x: 180 + Math.sin(angle) * radius, y: 141 - Math.cos(angle) * radius };
}
function ring(fraction: number) {
  return axes.value.map((_, i) => {
    const { x, y } = point(i, fraction * 100);
    return x + "," + y;
  }).join(" ");
}
// 短局或战报字段缺失时，只连相邻有效点，避免把缺失画成低分。
function path(series: (number | null)[]) {
  let result = "";
  series.forEach((v, i) => {
    if (v == null) return;
    const a = point(i, 100 * v);
    const next = series[(i + 1) % series.length];
    if (next == null) return;
    const b = point(i + 1, 100 * next);
    result += "M" + a.x + "," + a.y + "L" + b.x + "," + b.y;
  });
  return result;
}
const f = computed(() => new Intl.NumberFormat(locale.value, { maximumFractionDigits: 1 }));
const labels = computed(() => axes.value.map((axis, i) => {
  const polar = i === 0 || i === axes.value.length / 2;
  const label = point(i, 113);
  const actual = series.value.current[i], reference = series.value.reference[i];
  const text = (n: number | null, full = false) => n == null ? "–" :
    (full ? f.value.format(n) + " " + axis.unit : f.value.format(props.preference || i === 1 ? n : Math.round(n)) + (props.preference ? "%" : ""));
  const value = text(props.values[i]);
  const detail = axis.label + " " + text(props.values[i], true) +
    (props.compare ? " · " + props.referenceLabel + " " + text(props.baseline ? props.baseline[i] : axis.median, true) : "") +
    (axis.lowerIsBetter ? " · " + tr("损失越低，生存轴越长。") : "");
  return { axis, label, polar, value, detail, dot: actual == null ? null : point(i, actual * 100),
    ref: reference == null ? null : point(i, reference * 100) };
}));
</script>

<template>
  <section class="radar-block">
    <div class="axis-heading">
      <h3>{{ heading }}</h3>
      <span>{{ preference ? tr("出兵价值占比") : tr("击毁、损失按 45 分钟折算") }}</span>
    </div>
    <svg v-if="available" :viewBox="locale === 'en' ? '-18 0 396 282' : '0 0 360 282'" role="img"
      :aria-label="[heading, ...labels.map(item => item.detail)].join(' · ')">
      <defs>
        <linearGradient :id="gradient" x2="0" y2="1">
          <stop stop-color="currentColor" stop-opacity=".35" />
          <stop offset="1" stop-color="currentColor" stop-opacity=".07" />
        </linearGradient>
      </defs>
      <g class="mesh">
        <polygon v-for="n in 5" :key="n" :points="ring(n / 5)" />
        <line v-for="(_, i) in axes" :key="i" x1="180" y1="141" :x2="point(i, 100).x" :y2="point(i, 100).y" />
      </g>
      <polygon v-if="series.current.every(v => v != null)" :points="labels.map(({ dot }) => dot!.x + ',' + dot!.y).join(' ')"
        :fill="'url(#' + gradient + ')'" class="actual" />
      <path v-else :d="path(series.current)" class="actual" fill="none" />
      <path v-if="compare" :d="path(series.reference)" class="benchmark" />
      <g v-for="({ axis, label, polar, value, dot, detail, ref: marker }, i) in labels" :key="axis.key">
        <title>{{ detail }}</title>
        <circle v-if="compare && marker && series.reference.includes(null)" :cx="marker.x" :cy="marker.y" r="2.4" fill="var(--bax-soft)" />
        <circle v-if="dot" :cx="dot.x" :cy="dot.y" r="3.5" fill="currentColor" stroke="var(--bax-surface)" />
        <text :x="label.x" :y="polar ? (i ? 271 : 20) : label.y - 3" :text-anchor="polar ? 'middle' : label.x < 180 ? 'end' : 'start'">
          {{ axis.label }}<tspan :x="polar ? undefined : label.x" :dx="polar ? 7 : 0" :dy="polar ? 0 : 18">{{ value }}</tspan>
        </text>
      </g>
    </svg>
    <p v-else class="no-data">{{ preference ? tr("暂无出兵明细") : tr("暂无个人表现记录。") }}</p>
  </section>
</template>

<style scoped>
.radar-block { display: flex; flex-direction: column; min-width: 0; }
.axis-heading { display: flex; align-items: baseline; justify-content: space-between; flex-wrap: wrap; gap: .2em .4em; }
h3 { margin: 0; font-size: 1.1em; font-weight: 670; color: var(--bax-fg); }
.axis-heading span { font-size: .86em; color: var(--bax-soft); }
svg { width: 100%; max-height: 20.5em; overflow: visible; margin-block: auto; padding-top: .65em; color: var(--bax-accent-text); }
.mesh { fill: none; stroke: var(--bax-fg); stroke-opacity: .16; }
.actual { stroke: currentColor; stroke-width: 2.4; stroke-linejoin: round; }
.benchmark { stroke: var(--bax-soft); stroke-width: 1.5; stroke-dasharray: 4 3; fill: none; }
text { fill: var(--bax-soft); font-size: 14px; font-weight: 540; }
tspan { fill: var(--bax-fg); font-size: 15px; font-weight: 690; }
.no-data { color: var(--bax-soft); align-content: center; text-align: center; margin: auto; padding: 3em .5em; }
</style>
