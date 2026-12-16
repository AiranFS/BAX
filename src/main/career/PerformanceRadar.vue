<script setup lang="ts">
import { computed, useId } from "vue";
import { locale, tr } from "../../i18n/vue";
import { useSnapshot } from "../../shared/engine";
import { calibratedAxes, combatAxes, preferenceAxes } from "../../shared/player-analysis";
import { useRadarBaselines } from "../../shared/settings";
import HoverTip from "../../shared/HoverTip.vue";
import type { CareerRadar } from "../../shared/bindings/CareerRadar";
import { useRadarTips } from "../../shared/useRadarTips";
import { radarSeries } from "./performance";

const props = defineProps<{
  preference?: boolean;
  values: (number | null)[];
  samples?: CareerRadar;
  history?: boolean;
  comparison?: (number | null)[];
  primaryColor?: string;
  secondaryColor?: string;
  primaryLabel?: string;
  comparisonLabel?: string;
  compare: boolean;
  referenceLabel: string;
}>();
const gradient = useId();
const settings = useRadarBaselines(useSnapshot());
const axes = computed(() => calibratedAxes(props.preference ? preferenceAxes : combatAxes, settings.value));
const { tips, tipOpen } = useRadarTips(() => ({
  ...props.samples, axes: axes.value, values: props.values, passive: !props.samples,
  games: (props.preference ? props.samples?.preferenceGames : props.samples?.games) ?? 0,
  current: props.history ? props.comparison : undefined,
}));
const paired = computed(() => !!props.comparison && !props.history);
const heading = computed(() => props.preference ? tr("单位偏好") : tr("作战效能"));
const series = computed(() => radarSeries(axes.value, props.values, props.comparison));
const available = computed(() => [...series.value.current, ...series.value.comparison].some(n => n != null));
function point(i: number, radius: number) {
  const angle = 2 * Math.PI * i / axes.value.length;
  return { x: 180 + Math.sin(angle) * radius, y: 141 - Math.cos(angle) * radius };
}
function labelColor(color?: string) {
  return color && `color-mix(in srgb, ${color} 77%, var(--bax-fg))`;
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
const traces = computed(() => [series.value.current, series.value.comparison].filter(row => row.length).map((row, index) => {
  const dots = row.map((v, i) => v == null ? null : point(i, 100 * v));
  return {
    color: index ? props.secondaryColor : props.primaryColor, dots,
    shape: dots.every(p => p != null) ? dots.map(p => p.x + "," + p.y).join(" ") : null,
    partial: path(row),
  };
}));
const labels = computed(() => axes.value.map((axis, i) => {
  const polar = i === 0 || i === axes.value.length / 2;
  const label = point(i, 113);
  const text = (n: number | null, full = false) => n == null ? "–" :
    (full ? f.value.format(n) + " " + axis.unit : f.value.format(props.preference || i === 1 ? n : Math.round(n)) + (props.preference ? "%" : ""));
  const detail = [axis.label, [props.primaryLabel, text(props.values[i], true)].filter(Boolean).join(" ")];
  if (props.comparison) detail.push([props.comparisonLabel, text(props.comparison[i], true)].filter(Boolean).join(" "));
  if (props.compare) detail.push(props.referenceLabel + " " + text(axis.median, true));
  if (axis.lowerIsBetter) detail.push(tr("损失越低，生存轴越长。"));
  const stacked = paired.value && !polar;
  return { axis, label, polar, stacked, value: text(props.values[i]), other: paired.value && text(props.comparison![i]),
    detail: detail.join(" · ") };
}));
</script>

<template>
  <section class="radar-block">
    <div class="axis-heading">
      <h3>{{ heading }}</h3>
      <span>{{ preference ? tr("出兵价值占比") : tr("击毁、损失按 45 分钟折算") }}</span>
    </div>
    <HoverTip v-if="available" v-slot="{ trigger }" :items="samples ? tips : []" @visibility="tipOpen = $event">
      <svg :viewBox="locale === 'en' ? '-18 0 396 282' : '0 0 360 282'" :role="samples ? 'group' : 'img'"
        :aria-label="samples ? heading : [heading, ...labels.map(item => item.detail)].join(' · ')">
        <defs>
          <linearGradient :id="gradient" :style="{ color: primaryColor }" x2="0" y2="1">
            <stop stop-color="currentColor" stop-opacity=".35" />
            <stop offset="1" stop-color="currentColor" stop-opacity=".07" />
          </linearGradient>
        </defs>
        <g class="mesh">
          <polygon v-for="n in 5" :key="n" :points="ring(n / 5)" />
          <line v-for="(_, i) in axes" :key="i" x1="180" y1="141" :x2="point(i, 100).x" :y2="point(i, 100).y" />
        </g>
        <g v-for="(trace, t) in traces" :key="t" :style="{ color: trace.color }">
          <polygon v-if="trace.shape" :points="trace.shape"
            :fill="paired ? 'currentColor' : 'url(#' + gradient + ')'" :fill-opacity="paired ? .14 : 1"
            class="actual" :class="{ 'historical-reference': history && t === 1 }" />
          <path v-else :d="trace.partial" class="actual" :class="{ 'historical-reference': history && t === 1 }" fill="none" />
          <template v-for="(p, i) in trace.dots" :key="i">
            <circle v-if="p && !(history && t === 1)" :cx="p.x" :cy="p.y" r="3.4" fill="currentColor" stroke="var(--bax-surface)" />
          </template>
        </g>
        <polygon v-if="compare" :points="ring(series.reference[0])" class="benchmark" />
        <g v-for="({ axis, label, polar, stacked, value, other, detail }, i) in labels" :key="axis.key"
          v-bind="samples ? trigger(axis.key) : {}" :class="{ 'axis-tip': samples }" :role="samples ? 'img' : undefined"
          :aria-label="samples ? tips[i].title + tr('，') + tips[i].detail : undefined">
          <title v-if="!samples">{{ detail }}</title>
          <circle v-if="samples && traces[0].dots[i]" :cx="traces[0].dots[i]!.x" :cy="traces[0].dots[i]!.y" r="8" fill="transparent" />
          <text :x="label.x" :y="polar ? (i ? 271 : 20) : label.y - (stacked ? 10 : 3)" :text-anchor="polar ? 'middle' : label.x < 180 ? 'end' : 'start'">
            {{ axis.label }}<tspan :style="{ fill: paired ? labelColor(primaryColor) : undefined }"
              :x="polar ? undefined : label.x" :dx="polar ? 7 : 0" :dy="polar ? 0 : 18">{{ value }}</tspan>
            <tspan v-if="other" :style="{ fill: labelColor(secondaryColor) }" :x="polar ? undefined : label.x"
              :dx="polar ? 7 : 0" :dy="polar ? 0 : 17">{{ other }}</tspan>
          </text>
        </g>
      </svg>
    </HoverTip>
    <p v-else class="no-data">{{ preference ? tr("暂无出兵明细") : tr("暂无个人表现记录。") }}</p>
  </section>
</template>

<style scoped>
.radar-block { display: flex; flex-direction: column; min-width: 0; }
.axis-heading { display: flex; align-items: baseline; justify-content: space-between; flex-wrap: wrap; gap: .2em .4em; }
h3 { margin: 0; font-size: 1.1em; font-weight: 670; color: var(--bax-fg); }
.axis-heading:lang(en) { flex-direction: column; }
.axis-heading span { font-size: .86em; color: var(--bax-soft); }
svg { width: 100%; max-height: 20.5em; overflow: visible; margin-block: auto; padding-top: .65em; color: var(--bax-accent-text); }
.mesh { fill: none; stroke: var(--bax-fg); stroke-opacity: .16; }
.actual { stroke: currentColor; stroke-width: 2.4; stroke-linejoin: round; }
.historical-reference { fill: none; stroke: var(--bax-soft); stroke-width: 2; stroke-dasharray: 6 4; }
.axis-tip { cursor: help; }
.axis-tip text { pointer-events: bounding-box; }
.axis-tip:is(:hover, :focus-visible) :is(text, tspan) { fill: var(--bax-accent-text); }
.axis-tip:is(:hover, :focus-visible) circle { stroke: var(--bax-accent-text); stroke-width: 1.5; }
.benchmark { stroke: var(--bax-soft); stroke-width: 1.5; stroke-dasharray: 4 3; fill: none; }
text { fill: var(--bax-soft); font-size: 14px; font-weight: 540; }
tspan { fill: var(--bax-fg); font-size: 15px; font-weight: 690; }
.no-data { color: var(--bax-soft); align-content: center; text-align: center; margin: auto; padding: 3em .5em; }
</style>
