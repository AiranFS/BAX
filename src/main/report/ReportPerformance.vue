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
}>();

const sides = computed(() => {
  const { analysis, player, performance } = props;
  if (player && performance) {
    return [{
      label: player.name ?? "ID " + player.id, color: props.teamColor(player.team),
      radar: performance.radar,
    }];
  }
  return props.teams.filter(team => analysis.teams.some(t => t.team === team)).map(team => ({
    label: props.teamLabel(team), color: props.teamColor(team),
    radar: teamRadar(analysis.players.filter(p => p.team === team), analysis.durationSecs),
  }));
});
const playerScore = computed(() => {
  const { elo, delta } = props.performance ?? {};
  if (elo == null) return "";
  const change = delta == null ? "" : " (" + (delta > 0 ? "+" : delta === 0 ? "±" : "") + delta + ")";
  return "ELO " + rating(elo) + change;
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
    <div v-if="player && performance" class="summary">
      <div class="side-heading" :style="{ '--side': sides[0].color }">
        <b>{{ sides[0].label }}</b>
        <span class="hint">{{ performance.result }}</span>
        <strong>{{ playerScore }}</strong>
      </div>
      <dl>
        <div><dt>{{ tr("摧毁分") }}</dt><dd>{{ count(player.destructionScore) }}</dd></div>
        <div><dt>{{ tr("损失分") }}</dt><dd>{{ count(player.lossesScore) }}</dd></div>
        <div><dt>{{ tr("价值比") }}</dt><dd>{{ ratio(player.destructionScore != null && player.lossesScore ? player.destructionScore / player.lossesScore : null) }}</dd></div>
        <div><dt>{{ tr("出兵分") }}</dt><dd>{{ count(player.spawnedScore) }}</dd></div>
        <div><dt>{{ tr("击毁 / 损失") }}</dt><dd>{{ count(player.destruction) }} / {{ count(player.losses) }}</dd></div>
        <div><dt>{{ tr("占点") }}</dt><dd>{{ count(performance.stats.objectives) }}</dd></div>
        <div><dt>{{ tr("补给队友") }}</dt><dd>{{ count(player.supplyByAllies) }} kg</dd></div>
      </dl>
    </div>
  </div>
</template>

<style scoped>
.radars { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 17em), 1fr)); gap: 1.2em; margin-top: .7em; }
.summary { margin-top: .6em; border-top: 1px solid var(--bax-border); padding-top: .5em; }
.side-heading, .legend, .legend span { display: flex; flex-wrap: wrap; align-items: center; gap: .45em; overflow-wrap: anywhere; }
.side-heading { border-inline-start: 3px solid var(--side); padding-inline: .55em; }
strong { margin-inline-start: auto; color: var(--bax-value); }
dl { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 6em), 1fr)); margin: .5em 0 0; gap: .45em; overflow-wrap: anywhere; }
dt { font-size: .86em; color: var(--bax-soft); }
dd { margin: 0; font-weight: 650; }
.legend { border-top: 1px solid var(--bax-border); padding-top: .7em; margin-top: .3em; gap: .4em 1.2em; font-size: .9em; }
.legend .hint { margin-inline-start: auto; }
i { width: 1.6em; border-top: 3px solid; }
.reference { border-top: 2px dashed var(--bax-soft); }
</style>
