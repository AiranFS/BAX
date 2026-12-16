<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { tr } from "../../i18n/vue";
import type { StrengthRating } from "../../shared/bindings/StrengthRating";
import type { CareerSummary } from "../../shared/bindings/CareerSummary";
import type { StudyRow } from "../../shared/bindings/StudyRow";
import { commands, useSnapshot } from "../../shared/engine";
import { includesStrength, ratingMode } from "../../shared/player-display";
import { usePlayerValues } from "../../shared/usePlayerValues";
import { ratio } from "../../shared/format";
import { metricLabel, eloLabel, studyLabels, winRateLabel } from "../study/labels";
import { careerValueRatio, performanceStats, peerPercent } from "./performance";
import PerformanceRadar from "./PerformanceRadar.vue";

const props = defineProps<{
  strength?: StrengthRating | null;
  playerId?: number | null;
  elo?: number | null;
  before?: number | null;
  delta?: number | null;
  analysis: CareerSummary;
  career: CareerSummary;
  recent?: StudyRow[];
}>();
const snapshot = useSnapshot();
const compare = ref(true);
const requested = ref(false);
const automatic = computed(() => includesStrength(ratingMode(snapshot.value, "profile")));
watch([() => props.playerId, automatic], () => { requested.value = false; });
const manual = usePlayerValues(() => requested.value && !automatic.value && props.playerId != null ? [props.playerId] : [], commands.strengthRatings);
const strength = computed(() => props.strength ?? (props.playerId != null ? manual.value[props.playerId] : null));
const hint = computed(() => {
  const s = strength.value;
  if (!s) return "";
  return [tr("实力评级 {0} · {1} 分（40 及格，50 为活跃玩家中位）", s.grade, s.score.toFixed(1)),
    s.matches < 20 && tr("不到 20 场比赛，等级仅供参考")].filter(Boolean).join("\n");
});
const streak = computed(() => {
  if (!props.career.totals.dated) return "–";
  const n = props.career.streaks.current;
  return n > 0 ? tr("{0} 连胜", n) : n < 0 ? tr("{0} 连败", -n) : tr("已中断");
});
const form = computed(() => (props.recent ?? []).filter(r => r.at != null).slice(0, 10).reverse());
const winRate = computed(() => winRateLabel(props.career.totals.winRate ?? null, true));
const history = computed(() => props.analysis !== props.career);
const radar = computed(() => props.analysis.radar);
const metrics = computed(() => {
  const s = performanceStats(props.analysis);
  const item = (key: keyof CareerSummary["percentiles"], label: string, value: string) => {
    const rank = props.analysis.percentiles[key];
    const percent = peerPercent(rank);
    return { key, label, value, note: percent ? tr("超过 {0} 的玩家", percent) : tr("样本不足"),
      detail: rank.players ? tr("同场玩家中超过 {0} / {1} 人。", rank.beaten, rank.players) : tr("暂无可比较的样本") };
  };
  return [
    item("destructionScore", tr("摧毁分"), metricLabel(s.destructionScore)),
    item("lossScore", tr("损失分"), metricLabel(s.lossScore)),
    item("spawnedScore", tr("出兵分"), metricLabel(s.spawnedScore)),
    item("valueRatio", tr("价值比"), ratio(careerValueRatio(props.analysis.performance))),
    item("kills", tr("摧毁"), metricLabel(s.kills, 1)),
    item("losses", tr("损失"), metricLabel(s.losses, 1)),
    item("objectives", tr("占点"), metricLabel(s.objectives, 1)),
    item("suppliedAllies", tr("补给队友") + " (kg)", metricLabel(s.suppliedAllies)),
  ];
});
</script>

<template>
  <div class="performance-overview num">
    <div class="hero">
      <div class="grade" :title="hint">
        <strong v-if="strength">{{ strength.grade.replace("-", "−") }}</strong>
        <div>
          <span>{{ tr("当前评级") }}</span>
          <b v-if="strength">{{ tr("{0} 分", strength.score.toFixed(1)) }}</b>
          <button v-else-if="!automatic && playerId != null && !requested" type="button" @click="requested = true">{{ tr("查看评级") }}</button>
          <small v-else>{{ tr("暂无评级") }}</small>
        </div>
      </div>
      <div class="kpi">
        <span>{{ tr("当前 ELO") }}</span>
        <strong>{{ eloLabel(elo) }}
          <em v-if="delta != null" :class="{ win: delta > 0, loss: delta < 0 }" :title="tr('净 ELO')">{{ delta === 0 ? "±0" : eloLabel(delta, true) }}</em>
        </strong>
        <small>{{ tr("期初") }} {{ eloLabel(before) }}</small>
      </div>
      <div class="kpi">
        <span>{{ tr("排位胜率") }}</span>
        <strong>{{ winRate }}</strong>
        <small>{{ tr("{0} 胜 {1} 负 {2} 平", career.totals.wins, career.totals.losses, career.totals.draws) }}</small>
      </div>
      <div class="kpi">
        <span>{{ form.length ? tr("最近 {0} 场", form.length) : tr("当前连胜 / 连败") }}</span>
        <strong class="verdict">{{ streak }}</strong>
        <small class="form">
          <i v-for="r in form" :key="r.matchId" :class="r.outcome" role="img"
            :title="tr(studyLabels.outcome[r.outcome])" :aria-label="tr(studyLabels.outcome[r.outcome])" />
        </small>
      </div>
    </div>
    <div class="legend">
      <span><i />{{ history ? tr("回看场均") : tr("区间场均") }}</span>
      <span v-if="history" class="current"><i />{{ tr("当前区间") }}</span>
      <button v-else type="button" :aria-pressed="compare" @click="compare = !compare"><i />{{ tr("参考基准") }}</button>
      <slot name="rewind" />
      <div class="scope"><slot name="scope" /></div>
    </div>
    <slot name="method" />
    <div class="graphs">
      <PerformanceRadar :samples="radar" :values="radar.combat" :compare="!history && compare"
        :reference-label="tr('参考基准')" :history="history" :comparison="history ? career.radar.combat : undefined" />
      <PerformanceRadar preference :samples="radar" :values="radar.preferences" :compare="!history && compare"
        :reference-label="tr('参考基准')" :history="history" :comparison="history ? career.radar.preferences : undefined" />
      <section class="metrics">
        <h3>{{ tr("场均数据") }}</h3>
        <dl>
          <div v-for="m in metrics" :key="m.key" :title="m.detail">
            <dt>{{ m.label }}</dt>
            <dd>{{ m.value }}<small>{{ m.note }}</small></dd>
          </div>
        </dl>
      </section>
    </div>
  </div>
</template>

<style scoped>
.performance-overview {
  container: performance / inline-size;
  color: var(--bax-fg);
  border-bottom: 1px solid var(--bax-border);
  margin-bottom: 1em;
}
.hero { display: grid; grid-template-columns: 1.1fr 1fr 1fr .95fr; padding-block: 1.25em; border-bottom: 1px solid var(--bax-border); }
.kpi, .grade { min-width: 0; }
.kpi { display: grid; align-content: center; gap: .3em; border-left: 1px solid var(--bax-border); padding-inline: clamp(.8em, 2.6cqi, 2.7em) .3em; }
.hero span, .hero small, .legend { font-size: .93em; color: var(--bax-soft); }
.hero small { min-height: 1.3em; line-height: 1.3; }
.grade { display: flex; align-items: center; gap: clamp(.5em, 1.5cqi, 1.6em); }
.grade > div { display: grid; gap: .35em; }
.grade strong { font-size: clamp(3.2em, 7.25cqi, 5.7em); color: var(--bax-accent-text); line-height: 1; letter-spacing: -.04em; font-weight: 770; }
.grade b { font-size: clamp(1.2em, 2.1cqi, 1.7em); }
.grade button { padding: .18em .5em; }
.kpi strong { font-size: clamp(1.45em, 3.1cqi, 2.3em); line-height: 1.15; letter-spacing: -.02em; font-weight: 680; }
.kpi em { font-style: normal; font-size: max(.54em, .9rem); font-weight: 630; white-space: nowrap; }
.kpi .verdict { font-size: clamp(1.35em, 2.65cqi, 2.05em); line-height: 1.32; }
.win { color: var(--bax-good); }
.loss { color: var(--bax-bad); }
.form { display: flex; gap: clamp(2px, .32cqi, 5px); align-items: center; }
.form i { width: min(8%, 1em); height: .62em; color: var(--bax-muted); background: currentColor; border-radius: 1px; }
.form .win { color: var(--bax-good); }
.form .loss { color: var(--bax-bad); }
.form .draw { color: var(--bax-soft); }
.form :is(.cancelled, .unknown) { background: transparent; outline: 1px solid currentColor; outline-offset: -1px; }
.legend, .legend span, .legend button, .scope { display: flex; align-items: center; gap: .6em; }
.legend { gap: .4em 1em; flex-wrap: wrap; padding: .7em 0 .85em; }
.legend button { background: none; padding: 0; color: inherit; border: none; font: inherit; }
.legend button:hover { color: var(--bax-fg); }
.legend button[aria-pressed=false] { text-decoration: line-through; }
.legend i { width: 1.55em; border-top: 2px solid var(--bax-accent-text); }
.legend button i, .legend .current i { border-top: 2px dashed currentColor; }
.scope { margin-left: auto; flex-wrap: wrap; }
.graphs { display: grid; grid-template-columns: 1fr 1fr .74fr; padding-bottom: .8em; }
.graphs > :first-child { padding-right: 1.25em; }
.graphs > :nth-child(2) { padding-inline: 1.25em; }
.graphs > :not(:first-child) { border-left: 1px solid var(--bax-border); }
.metrics { display: flex; flex-direction: column; padding-left: 1.3em; min-width: 0; }
.metrics h3 { color: var(--bax-fg); margin: 0; font-size: 1.1em; font-weight: 670; }
.metrics dl { margin: .38em 0 0; display: grid; flex: 1; grid-auto-rows: 1fr; }
.metrics dl div { display: flex; align-items: center; justify-content: space-between; gap: .4em; min-height: 2.2em; }
.metrics dl div + div { border-top: 1px solid var(--bax-divider); }
.metrics dt { font-size: .94em; color: var(--bax-soft); }
.metrics dd { font-size: 1.04em; font-weight: 650; text-align: right; margin: 0; line-height: 1.24; padding: .22em 0; }
.metrics small { display: block; font-size: .78em; font-weight: 460; color: var(--bax-soft); }
@container performance (min-width: 75em) {
  .metrics dd { display: flex; align-items: baseline; gap: .65em; }
  .metrics small { min-width: 8.6em; }
}
@container performance (max-width: 56em) {
  .graphs { grid-template-columns: 1fr 1fr; }
  .graphs > :nth-child(2) { padding-right: 0; }
  .graphs .metrics { border-left: none; border-top: 1px solid var(--bax-border); grid-column: 1 / -1; margin-top: .85em; padding: .8em 0 0; }
  .metrics dl { grid-template-columns: 1fr 1fr; column-gap: 2em; margin-top: .3em; }
  .metrics dl div:nth-child(2) { border: none; }
  .grade strong { font-size: 7.2cqi; }
  .grade b { font-size: 1.1em; }
  .kpi { padding-left: 1.6cqi; }
}
@container performance (min-width: 34em) and (max-width: 56em) {
  .metrics dl { grid-template-columns: repeat(4, minmax(0, 1fr)); column-gap: .8em; }
  .metrics dl div { display: grid; align-content: end; gap: .1em; padding: .35em 0; }
  .metrics dl div:nth-child(-n+4) { border: 0; }
  .metrics dd { text-align: left; font-size: 1.09em; }
  .metrics small { margin-top: .15em; }
}
@container performance (max-width: 39em) {
  .hero { grid-template-columns: 1fr 1fr; row-gap: 1em; }
  .kpi:nth-child(3) { border-left: none; padding-left: 0; }
  .kpi { padding-left: 3.8cqi; }
  .grade strong { font-size: 3.9em; }
  .graphs > :first-child { padding-right: .65em; }
  .graphs > :nth-child(2) { padding-left: .65em; }
}
@container performance (max-width: 34em) {
  .graphs, .metrics dl { grid-template-columns: 1fr; }
  .graphs > :first-child { padding-right: 0; }
  .graphs > :nth-child(2) { border: none; padding: 1em 0 0; }
  .metrics dl div:nth-child(2) { border-top: 1px solid var(--bax-divider); }
}
</style>
