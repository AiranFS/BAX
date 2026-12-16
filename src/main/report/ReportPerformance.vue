<script setup lang="ts">
import { computed } from "vue";
import { tr } from "../../i18n/vue";
import type { MatchAnalysis } from "../../shared/bindings/MatchAnalysis";
import type { PlayerReport } from "../../shared/bindings/PlayerReport";
import type { Team } from "../../shared/bindings/Team";
import { count, rating, ratio } from "../../shared/format";
import PerformanceRadar from "../career/PerformanceRadar.vue";
import { teamRadar, type matchPerformance } from "./performance";

const props = defineProps<{
  analysis: MatchAnalysis;
  teams: Team[];
  teamColor: (team: Team | null) => string;
  teamLabel: (team: Team) => string;
  player?: PlayerReport;
  performance: ReturnType<typeof matchPerformance> | null;
  draw: boolean;
}>();

const sides = computed(() => {
  const { analysis, player, performance } = props;
  if (player && performance) {
    return [{
      label: player.name ?? "ID " + player.id, color: props.teamColor(player.team),
      outcome: performance.result, radar: performance.radar, data: player,
      score: performance.elo == null ? "" : "ELO " + rating(performance.elo) +
        (performance.delta == null ? "" : " (" + (performance.delta > 0 ? "+" : performance.delta === 0 ? "±" : "") + performance.delta + ")"),
    }];
  }
  return props.teams.flatMap(team => {
    const data = analysis.teams.find(t => t.team === team);
    if (!data) return [];
    return [{
      label: props.teamLabel(team), color: props.teamColor(team), data,
      outcome: props.draw || data.won == null ? "" : data.won ? tr("获胜") : tr("失败"),
      radar: teamRadar(analysis.players.filter(p => p.team === team), analysis.durationSecs),
      score: data.points == null ? "–" : tr("{0} 分", count(data.points)),
    }];
  });
});
const metrics = computed(() => {
  const { player } = props;
  const rows = sides.value.map(side => side.data);
  return [
    { label: tr("摧毁分"), values: rows.map(p => count(p.destructionScore)) },
    { label: tr("损失分"), values: rows.map(p => count(p.lossesScore)) },
    ...(player ? [{ label: tr("价值比"), values: [ratio(player.destructionScore != null && player.lossesScore ? player.destructionScore / player.lossesScore : null)] }] : []),
    { label: player ? tr("出兵分") : tr("出兵价值"), values: rows.map(p => count(player ? player.spawnedScore : p.deployedValue)) },
    { label: tr("击毁 / 损失"), values: rows.map(p => count(p.destruction) + " / " + count(p.losses)) },
    { label: tr("占点"), values: rows.map(p => count(p.objectives)) },
    { label: player ? tr("补给队友") : tr("补给消耗"), values: rows.map(p => count(player ? player.supplyByAllies : p.supplyConsumed) + " kg") },
  ];
});
const charts = ["combat", "preferences"] as const;
</script>

<template>
  <div v-if="sides.length" class="report-performance num">
    <div class="legend">
      <span v-for="side in sides" :key="side.label"><i :style="{ borderColor: side.color }" />{{ side.label }}</span>
      <span><i class="reference" />{{ tr("参考基准") }}</span>
      <span v-if="!player" class="hint">{{ tr("雷达图按队内玩家平均值展示") }}</span>
    </div>
    <div class="radars">
      <PerformanceRadar v-for="key in charts" :key="key" :preference="key === 'preferences'"
        :values="sides[0].radar[key]" :primary-color="sides[0].color" :primary-label="sides[0].label"
        :comparison="sides[1]?.radar[key]" :secondary-color="sides[1]?.color" :comparison-label="sides[1]?.label"
        :compare="true" :reference-label="tr('参考基准')" />
    </div>
    <div class="summary" :class="{ paired: sides.length === 2 }">
      <div class="headings">
        <div v-for="side in sides" :key="side.label" class="side-heading" :style="{ '--side': side.color }">
          <b>{{ side.label }}</b>
          <span class="hint">{{ side.outcome }}</span>
          <strong>{{ side.score }}</strong>
        </div>
      </div>
      <dl>
        <div v-for="metric in metrics" :key="metric.label">
          <dt>{{ metric.label }}</dt>
          <dd v-for="(value, i) in metric.values" :key="sides[i].label">{{ value }}</dd>
        </div>
      </dl>
    </div>
  </div>
</template>

<style scoped>
.report-performance { container-type: inline-size; }
.radars { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 17em), 1fr)); gap: 1.2em; margin-top: .7em; }
.summary { margin-top: .6em; border-top: 1px solid var(--bax-border); padding-top: .5em; }
.side-heading, .legend, .legend span { display: flex; flex-wrap: wrap; align-items: center; gap: .45em; overflow-wrap: anywhere; }
.side-heading { border-inline-start: 3px solid var(--side); padding-inline: .55em; }
strong { margin-inline-start: auto; color: var(--bax-value); }
dl { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 6em), 1fr)); margin: .5em 0 0; gap: .45em; overflow-wrap: anywhere; }
dt { font-size: .86em; color: var(--bax-soft); }
dd { margin: 0; font-weight: 650; }
@container (width < 49em) {
  .paired .headings, .paired dl > div { display: grid; grid-template-columns: 1fr 1.2fr 1fr; align-items: center; }
  .paired .side-heading { flex-direction: column; gap: .1em; text-align: center; }
  .paired .side-heading:last-child { grid-column: 3; border-inline-start: 0; border-inline-end: 3px solid var(--side); }
  .paired strong { margin: 0; }
  .paired dl { display: block; text-align: center; }
  .paired dl > div { padding-block: .2em; }
  .paired dl > div:nth-child(odd) { background: var(--bax-surface-2); }
  .paired dd:first-of-type { grid-area: 1 / 1; }
}
@container (min-width: 49em) {
  .paired { display: grid; grid-template-columns: max-content 1fr; grid-template-rows: auto repeat(2, minmax(2.1em, auto)); }
  .paired .headings { display: grid; grid-row: 2 / 4; grid-template-rows: subgrid; }
  .paired .side-heading { flex-wrap: nowrap; gap: .65em; }
  .paired dl { grid-row: 1 / 4; grid-template-rows: subgrid; grid-template-columns: 1fr 1fr 1.25fr 1.3fr 1fr 1.25fr; margin: 0; gap: 0 .35em; text-align: right; }
  .paired dl > div { display: grid; grid-row: 1 / 4; grid-template-rows: subgrid; align-items: center; }
  .paired dt { align-self: end; }
}
.legend { border-top: 1px solid var(--bax-border); padding-top: .7em; margin-top: .3em; gap: .4em 1.2em; font-size: .9em; }
.legend .hint { margin-inline-start: auto; }
i { width: 1.6em; border-top: 3px solid; }
.reference { border-top: 2px dashed var(--bax-soft); }
</style>
