<script setup lang="ts">
import { computed } from "vue";
import { tr } from "../i18n/vue";
import AnimatedNumber from "../shared/AnimatedNumber.vue";
import { comparison, type DockStage } from "../shared/overlay-layout";
import type { MatchMode } from "../shared/bindings/MatchMode";
import type { RosterGroup } from "../shared/roster";

const props = defineProps<{
  groups: RosterGroup[];
  mode: MatchMode;
  stage: DockStage;
  animations: boolean;
  expanded: boolean;
  country: (tone: RosterGroup["tone"]) => string;
}>();
const sides = computed(() => props.groups.filter(g => g.key === "alpha" || g.key === "bravo"));
const matchup = computed(() => comparison(props.mode, sides.value));
const chance = computed(() => {
  const share = matchup.value?.share;
  return share == null ? null : Math.round(share * 100);
});
const title = computed(() => {
  const m = matchup.value;
  return m && chance.value != null
    ? tr("{0}胜率 {1}，{2}胜率 {3}（按 ELO 均分差估算）", m.left.title, chance.value + "%", m.right.title, 100 - chance.value + "%")
    : tr("赛前均分");
});
</script>

<template>
  <div v-if="matchup" class="comparison" :title="title">
    <div v-for="side in [matchup.left, matchup.right]" :key="side.key" class="team" :class="side.tone">
      <strong>{{ side.title }}</strong>
      <small v-if="stage === 'briefing' && country(side.tone)">{{ country(side.tone) }}</small>
      <AnimatedNumber :value="side.averageValue" :enabled="animations" />
      <small v-if="side.rated < side.count" class="num">{{ side.rated }}/{{ side.count }}</small>
    </div>
    <div class="forecast num">
      <template v-if="chance != null">
        <b :class="matchup.left.tone">{{ chance }}%</b>
        <span>{{ tr("赛前预估") }}</span>
        <b :class="matchup.right.tone">{{ 100 - chance }}%</b>
      </template>
      <span v-else>{{ tr("赛前均分") }}</span>
    </div>
    <div class="balance" :class="{ unknown: chance == null }" aria-hidden="true">
      <i :class="matchup.left.tone" :style="{ flex: chance ?? 1 }"></i>
      <i :class="matchup.right.tone" :style="{ flex: chance == null ? 1 : 100 - chance }"></i>
    </div>
  </div>
  <div v-else-if="!expanded && sides.length === 1" class="solo" :class="sides[0].tone">
    <strong>{{ sides[0].title }}</strong>
    <span>{{ tr("{0} 人", sides[0].count) }}</span>
    <span>{{ tr("均分") }}</span>
    <AnimatedNumber :value="sides[0].averageValue" :enabled="animations" />
  </div>
</template>

<style scoped>
.mine { --team: var(--bax-friend); }
.enemy { --team: var(--bax-foe); }
.alpha { --team: var(--bax-alpha); }
.bravo { --team: var(--bax-bravo); }
.comparison {
  display: grid;
  grid-template-columns: 1fr auto 1fr;
  align-items: baseline;
  column-gap: 4px;
  row-gap: 4px;
  margin-top: 4px;
}
.team, .forecast, .solo { display: flex; align-items: baseline; gap: 5px; white-space: nowrap; }
.team, .solo { font-size: 14px; font-weight: 650; color: var(--bax-overlay-value); }
.team:nth-child(2) { grid-column: 3; flex-direction: row-reverse; }
.team strong, .solo strong, .forecast b { font-size: 12px; color: var(--team); }
.forecast { grid-area: 1 / 2; }
.forecast span, small, .solo span:not(.num) { color: var(--bax-soft); font-weight: 500; font-size: 11px; }
.balance { grid-column: 1 / -1; display: flex; gap: 3px; height: 3px; }
.balance i { background: var(--team); }
.balance.unknown { gap: 12px; height: 1px; opacity: .8; }
.solo { margin-top: 4px; }
.solo span:nth-child(3) { margin-left: auto; }
@container overlay-panel (max-width: 300px) {
  .team, .forecast { gap: 3px; }
  .team strong, .forecast b { font-size: 11px; }
  .team { font-size: 13px; }
  .forecast span, small { font-size: 10px; }
}
</style>
