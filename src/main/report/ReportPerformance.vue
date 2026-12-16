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
const charts = ["combat", "preferences"] as const;
</script>

<template>
  <div v-if="sides.length" class="report-performance num">
    <div class="summaries">
      <section v-for="side in sides" :key="side.label" :style="{ '--side': side.color }">
        <div class="side-heading">
          <b>{{ side.label }}</b>
          <span class="hint">{{ side.outcome }}</span>
          <strong>{{ side.score }}</strong>
        </div>
        <dl>
          <div><dt>{{ tr("摧毁分") }}</dt><dd>{{ count(side.data.destructionScore) }}</dd></div>
          <div><dt>{{ tr("损失分") }}</dt><dd>{{ count(side.data.lossesScore) }}</dd></div>
          <div v-if="player"><dt>{{ tr("价值比") }}</dt><dd>{{ ratio(player.destructionScore != null && player.lossesScore ? player.destructionScore / player.lossesScore : null) }}</dd></div>
          <div><dt>{{ player ? tr("出兵分") : tr("出兵价值") }}</dt><dd>{{ count(player ? player.spawnedScore : side.data.deployedValue) }}</dd></div>
          <div><dt>{{ tr("击毁 / 损失") }}</dt><dd>{{ count(side.data.destruction) }} / {{ count(side.data.losses) }}</dd></div>
          <div><dt>{{ tr("占点") }}</dt><dd>{{ count(side.data.objectives) }}</dd></div>
          <div><dt>{{ player ? tr("补给队友") : tr("补给消耗") }}</dt><dd>{{ count(player ? player.supplyByAllies : side.data.supplyConsumed) }} kg</dd></div>
        </dl>
      </section>
    </div>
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
  </div>
</template>

<style scoped>
.report-performance { container-type: inline-size; }
.summaries, .radars { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 17em), 1fr)); gap: 1.2em; margin-top: .7em; }
.summaries section { border-top: 2px solid var(--side); background: linear-gradient(color-mix(in srgb, var(--side) 8%, transparent), transparent); padding: .5em .55em; }
.side-heading, .legend, .legend span { display: flex; flex-wrap: wrap; align-items: center; gap: .45em; overflow-wrap: anywhere; }
strong { margin-inline-start: auto; font-size: 1.18em; color: var(--bax-value); }
dl { display: grid; grid-template-columns: repeat(3,minmax(0,1fr)); margin: .5em 0 0; gap: .45em; overflow-wrap: anywhere; }
section:only-child dl { grid-template-columns: repeat(4, minmax(0, 1fr)); }
@container (min-width: 43em) {
  section:only-child dl { grid-template-columns: repeat(7, minmax(0, 1fr)); }
}
@container (max-width: 25em) {
  section:only-child dl { grid-template-columns: repeat(2, minmax(0, 1fr)); }
}
dl > div { display: flex; flex-direction: column; justify-content: space-between; }
dt { font-size: .86em; color: var(--bax-soft); }
dd { margin: .1em 0 0; font-weight: 650; }
.legend { border-top: 1px solid var(--bax-border); padding-top: .7em; margin-top: .3em; gap: .4em 1.2em; font-size: .9em; }
.legend .hint { margin-inline-start: auto; }
i { width: 1.6em; border-top: 3px solid; }
.reference { border-top: 2px dashed var(--bax-soft); }
</style>
