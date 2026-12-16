<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { tr } from "../../i18n/vue";
import type { CareerSummary } from "../../shared/bindings/CareerSummary";
import { openStudyHistory } from "../navigation";
import { ratingLabel } from "../study/labels";
import { dailyAxis } from "./trend";

const props = defineProps<{ summary: CareerSummary; showLink?: boolean }>();
defineEmits<{ daily: [] }>();
const chart = ref<HTMLElement>();
const width = ref(40);
let observer: ResizeObserver | undefined;
onMounted(() => {
  observer = new ResizeObserver(([entry]) => {
    width.value = entry.contentRect.width / parseFloat(getComputedStyle(entry.target).fontSize);
  });
  if (chart.value) observer.observe(chart.value);
});
onBeforeUnmount(() => observer?.disconnect());

const active = ref<string>();
// 每个柱位对应一个有记录的比赛日。按可读字号截取最近几天，更早的日期从明细进入。
const recent = computed(() => {
  const tail = props.summary.daily.slice(-14);
  const cellWidth = Math.max(4.4, ...tail.map(d => ratingLabel(d.totals.ratingDelta, true).length * .75 + .8));
  return tail.slice(-Math.max(1, Math.floor(width.value / cellWidth)));
});
const hasElo = computed(() => recent.value.some(d => d.totals.ratingDelta != null));
const days = computed(() => recent.value.map(({ key, totals: t }) => {
  const value = hasElo.value ? t.ratingDelta : t.total;
  const label = ratingLabel(value, hasElo.value);
  const details = [key, tr("{0} 胜 {1} 负 {2} 平", t.wins, t.losses, t.draws)];
  if (t.cancelled || t.unknown) details.push(tr("取消 {0} · 未判定 {1}", t.cancelled, t.unknown));
  details.push(tr("净 ELO") + " " + ratingLabel(t.ratingDelta, true) + " (" + t.rated + "/" + t.total + ")");
  return { key, value, label, text: details.join(" · ") };
}));
const axis = computed(() => dailyAxis(days.value.map(d => d.value)));
const selected = computed(() => days.value.find(d => d.key === active.value) ?? days.value.at(-1));
</script>

<template>
  <section ref="chart" class="trend">
    <div class="row">
      <h2>{{ hasElo ? tr("每日净 ELO") : tr("每日场次") }}</h2>
      <span v-if="days.length" class="hint">{{ tr("最近 {0} / {1} 个比赛日", days.length, summary.daily.length) }}</span>
      <button v-if="showLink !== false && days.length" type="button" class="link" @click="$emit('daily')">{{ tr("查看逐日战绩") }}</button>
    </div>
    <p v-if="!days.length" class="hint">{{ tr("时间未知，暂无逐日战绩。") }}</p>
    <div v-else-if="days.length <= 2" class="sparse">
      <button v-for="day in days" :key="day.key" class="day" type="button"
        @click="openStudyHistory({ ...summary.filter, day: day.key })">{{ day.text }}</button>
    </div>
    <template v-else>
      <div class="plot" :style="{ '--zero': axis.zero + '%' }" :class="{ counts: !hasElo, negative: axis.zero === 100 }" @mouseleave="active = undefined" @focusout="active = undefined">
        <button v-for="day in days" :key="day.key" class="day" type="button" :aria-label="day.text"
          :class="{ selected: day.key === selected?.key }" @focus="active = day.key" @mouseenter="active = day.key"
          @click="openStudyHistory({ ...summary.filter, day: day.key })">
          <span class="track">
            <span v-if="day.value != null" class="bar" :class="{ loss: day.value < 0 || axis.zero === 100, flat: day.value === 0 }"
              :style="{ height: axis.height(day.value) + '%' }">
              <span>{{ day.label }}</span>
            </span>
            <span v-else class="missing">–</span>
          </span>
          <span class="date">{{ day.key.slice(5).replace("-", "/") }}</span>
        </button>
      </div>
      <div class="caption">{{ selected?.text }}</div>
    </template>
  </section>
</template>

<style scoped>
.trend { min-width: 0; display: flex; flex-direction: column; }
h2 { margin: 0; }
.sparse { display: grid; margin-block: auto; gap: .5em; padding-block: 1em; }
.sparse button { text-align: left; padding: .9em; }
.plot {
  flex: 1;
  display: flex;
  margin: .45em 0;
  font-size: calc(12px * var(--bax-font-scale));
  --zero: 50%;
  --axis: color-mix(in srgb, var(--bax-muted) 62%, transparent);
  --bar: var(--bax-good);
}
.counts { --bar: var(--bax-accent-text); }
.plot .day {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-width: 0;
  min-height: 14em;
  padding: 0;
  border: 0;
  background: none;
  color: var(--bax-soft);
  font-variant-numeric: tabular-nums;
}
.plot .day.selected { background: var(--bax-row-hover); color: var(--bax-fg); }
.track {
  position: relative;
  width: 100%;
  flex: 1;
}
.track::before {
  content: "";
  position: absolute;
  inset-inline: 0;
  bottom: min(var(--zero), 100% - 1px);
  border-bottom: 1px solid var(--axis);
}
.bar {
  position: absolute;
  bottom: var(--zero);
  left: 50%;
  transform: translateX(-50%);
  width: min(52%, 3em);
  min-height: 2px;
  background: color-mix(in srgb, var(--bar) 50%, transparent);
  border-top: 2px solid var(--bar);
}
.loss { --bar: var(--bax-bad); bottom: auto; top: calc(100% - var(--zero)); border: 0; border-bottom: 2px solid var(--bar); }
.flat { --bar: var(--bax-muted); }
.selected .bar { background: color-mix(in srgb, var(--bar) 82%, transparent); }
.bar span, .missing { position: absolute; left: 50%; transform: translateX(-50%); bottom: calc(100% + .15em); white-space: nowrap; font-weight: 600; color: var(--bax-fg); }
.loss span { top: calc(100% + .15em); bottom: auto; }
.missing { bottom: calc(var(--zero) + .3em); color: var(--bax-muted); }
.negative .missing { bottom: auto; top: .3em; }
.date { padding-block: .35em; }
.caption { text-align: center; font-size: .95em; }
</style>
