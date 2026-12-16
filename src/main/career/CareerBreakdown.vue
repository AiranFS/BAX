<script setup lang="ts">
import { computed } from "vue";
import CareerTrend from "./CareerTrend.vue";
import { tr } from "../../i18n/vue";
import type { CareerSummary } from "../../shared/bindings/CareerSummary";
import { careerPageSize, careerView as view, openStudyHistory } from "../navigation";
import { careerRows, careerStats, groups, type CareerView } from "./model";

const props = defineProps<{ summary: CareerSummary }>();
const hasTrend = computed(() => props.summary.ratings.length > 1 ||
  (props.summary.ratings[0]?.before != null && props.summary.ratings[0]?.after != null));
const group = computed(() => view.value.group);
const rows = computed(() => careerRows(props.summary, group.value));
const missing = computed(() => group.value === "teammates" ? 0 :
  props.summary.totals.total - rows.value.reduce((sum, r) => sum + r.totals.total, 0));
const limit = computed(() => view.value.limit);
const visible = computed(() => rows.value.slice(0, limit.value).map(row =>
  ({ ...row, ...careerStats(row.totals) })));
const daily = computed(() => !hasTrend.value || view.value.timeScale === "day");

function describe(r: typeof visible.value[number]) {
  const t = r.totals;
  return [tr("{0}：{1} 场", r.label, t.total), tr("{0} 胜 {1} 负 {2} 平", t.wins, t.losses, t.draws),
    tr("取消 {0} · 未判定 {1}", t.cancelled, t.unknown), tr("胜率") + " " + r.winRate,
    tr("净 ELO") + " " + r.change, tr("{0} 场", t.rated), tr("查看比赛")].join(" · ");
}

function choose(key: CareerView["group"]) {
  view.value = { ...view.value, group: key, limit: careerPageSize };
}
function setScale(timeScale: "match" | "day") {
  view.value = { ...view.value, timeScale, limit: careerPageSize };
}
</script>

<template>
  <section class="breakdown">
    <div class="breakdown-tools">
      <div class="groups" role="group" :aria-label="tr('分组')">
        <button v-for="(name, key) in groups" :key="key" type="button" :aria-pressed="group === key"
          @click="choose(key)">{{ key === "daily" ? tr("ELO 走势") : tr(name) }}</button>
      </div>
      <div v-if="group === 'daily'" class="scale-switch" role="group" :aria-label="tr('ELO 走势')">
        <button type="button" :aria-pressed="!daily" :disabled="!hasTrend" @click="setScale('match')">{{ tr("按局") }}</button>
        <button type="button" :aria-pressed="daily" @click="setScale('day')">{{ tr("按天") }}</button>
      </div>
    </div>
    <slot v-if="group === 'daily' && !daily" />
    <template v-else>
      <CareerTrend v-if="group === 'daily'" :summary="summary" />
      <p v-if="group === 'teammates'" class="hint">{{ tr("按共同参赛场次排列，最多显示 50 名队友。") }}</p>
      <p v-if="group === 'queues'" class="hint">{{ tr("按排位前的大厅记录识别，手动标记优先。缺少可靠记录的比赛归入「未识别」。") }}</p>
      <p v-if="missing" class="hint">{{ tr("未收录 {0} 场的分组信息", missing) }}</p>
      <template v-if="visible.length">
        <div class="columns">
          <span>{{ tr(groups[group]) }}</span><span>{{ tr("场次") }}</span><span>{{ tr("胜 / 负 / 平") }}</span>
          <span>{{ tr("胜率") }}</span><span>{{ tr("净 ELO") }}</span><span></span>
        </div>
        <button v-for="r in visible" :key="JSON.stringify(r.filter)" type="button" class="data-row" :aria-label="describe(r)"
          @click="openStudyHistory(r.filter)">
          <span class="name">{{ r.label }}</span>
          <span class="count">{{ r.totals.total }}</span>
          <span class="record" :class="{ large: r.totals.total >= 1000 }">
            {{ tr("{0} 胜 {1} 负 {2} 平", r.totals.wins, r.totals.losses, r.totals.draws) }}
            <span v-if="r.totals.cancelled || r.totals.unknown" class="hint">{{ tr("取消 {0} · 未判定 {1}", r.totals.cancelled, r.totals.unknown) }}</span>
          </span>
          <span class="rate">
            <span v-if="r.totals.winRate != null" class="track" aria-hidden="true">
              <span :style="{ width: r.totals.winRate * 100 + '%' }"></span>
            </span>
            <span class="percent">{{ r.winRate }}</span>
          </span>
          <span class="change" :title="tr('有效对局 {0} 场。', r.totals.rated)">{{ r.change }}</span>
          <svg width="14" height="14" viewBox="0 0 16 16" aria-hidden="true"><path d="m6 3 5 5-5 5" /></svg>
        </button>
        <button v-if="rows.length > view.limit" type="button" @click="view = { ...view, limit: view.limit + careerPageSize }">
          {{ tr("加载更多") }} ({{ visible.length }} / {{ rows.length }})
        </button>
      </template>
      <p v-else-if="!missing" class="hint">{{ tr("暂无这项分组记录") }}</p>
    </template>
  </section>
</template>

<style scoped>
.breakdown :deep(.trend) { margin-top: 1em; }
.breakdown-tools { display: flex; align-items: center; flex-wrap: wrap; gap: .4em; border-bottom: 1px solid var(--bax-border); }
.groups { display: flex; flex-wrap: wrap; }
.scale-switch { margin-left: auto; display: flex; gap: 1px; padding: 2px; background: var(--bax-surface-2); border-radius: var(--bax-radius-sm); }
.scale-switch button { padding: .25em .75em; font-size: .92em; color: var(--bax-soft); border-color: transparent; background: none; }
.scale-switch button:hover { background: var(--bax-row-hover); }
.scale-switch [aria-pressed=true] { background: var(--bax-selected-bg); color: var(--bax-accent-text); border-color: var(--bax-border); font-weight: 620; }
.groups button { border: 0; border-bottom: 2px solid transparent; border-radius: 0; background: transparent; padding: .57em .95em; color: var(--bax-soft); }
.groups button:hover { color: var(--bax-fg); background: var(--bax-row-hover); }
.groups [aria-pressed=true] { font-weight: 600; border-color: var(--bax-accent); color: var(--bax-accent-text); }
.columns, .data-row {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 5em 11em 22% 9em 1em;
  align-items: center;
  gap: .7em;
  width: 100%;
  padding: calc(7px * var(--bax-density)) .5em;
  text-align: right;
}
.columns { color: var(--bax-muted); }
.columns span { font-size: .88em; }
.columns :first-child, .name { text-align: left; }
.data-row { background: transparent; border: 0; border-top: 1px solid var(--bax-divider); border-radius: 0; }
.data-row:hover, .data-row:focus-visible { background: var(--bax-row-hover); border-color: var(--bax-divider); }
.name { font-weight: 600; }
.record .hint { display: block; }
.record.large { font-size: .9em; }
.rate { display: grid; align-items: center; grid-template-columns: minmax(0, 1fr) 3.5em; }
.track { background: var(--bax-border); height: .36em; margin-right: .65em; }
.track span { display: block; height: 100%; background: color-mix(in srgb, var(--bax-data) 72%, transparent); }
.percent { grid-column: 2; }
svg { fill: none; stroke: var(--bax-muted); stroke-width: 1.5; }
p { margin: .5em 0 0; }
@container career (max-width: 52em) {
  .groups button { padding-inline: .58em; }
  .columns, .data-row { grid-template-columns: minmax(0, 1fr) 4em 8em 5em 7em 1em; gap: .45em; }
  .track { display: none; }
  .rate { display: block; }
}
@container career (max-width: 36em) {
  .columns, .data-row { grid-template-columns: minmax(0, 1fr) 7em 4.5em 6em 1em; gap: .25em .5em; }
  .columns :first-child { display: none; }
  .name { grid-column: 1 / 5; }
  .record.large { text-wrap: balance; }
  .data-row svg { grid-area: 1 / 5 / 3; }
  .count, .columns :nth-child(2) { text-align: left; }
}
</style>
