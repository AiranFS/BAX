<script setup lang="ts">
import { computed } from "vue";
import { tr } from "../i18n/vue";
import AnimatedNumber from "../shared/AnimatedNumber.vue";
import { comparison } from "../shared/overlay-layout";
import type { MatchMode } from "../shared/bindings/MatchMode";
import type { RosterGroup } from "../shared/roster";

const props = defineProps<{
  groups: RosterGroup[];
  mode: MatchMode;
  first: "alpha" | "bravo";
  locked: boolean;
  context: string;
  animations: boolean;
  footer: boolean;
}>();
const sides = computed(() => props.groups.filter(g => g.key === "alpha" || g.key === "bravo"));
const matchup = computed(() => comparison(props.mode, sides.value, props.first));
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
  <div class="comparison" :class="{ footer, partial: chance == null }"
    :data-tauri-drag-region="locked ? undefined : ''" :title="[context, title].filter(Boolean).join(' · ')">
    <template v-if="matchup">
      <template v-if="!footer">
        <div v-for="side in [matchup.left, matchup.right]" :key="side.key" class="team" :class="side.tone">
          <strong>{{ side.title }}</strong>
          <AnimatedNumber :value="side.averageValue" :enabled="animations" />
          <small v-if="side.rated < side.count">{{ side.rated }}/{{ side.count }}</small>
        </div>
        <span class="average">{{ tr("平均 ELO") }}</span>
      </template>
      <template v-if="chance != null">
        <div class="balance" aria-hidden="true">
          <i :class="matchup.left.tone" :style="{ flex: chance }"></i>
          <i :class="matchup.right.tone" :style="{ flex: 100 - chance }"></i>
        </div>
        <b class="left" :class="matchup.left.tone">{{ chance }}%</b>
        <span class="estimate">{{ tr("赛前预估") }}</span>
        <b class="right" :class="matchup.right.tone">{{ 100 - chance }}%</b>
      </template>
      <span v-else class="context">{{ context }}</span>
    </template>
    <div v-else-if="sides.length" class="solo">
      <strong>{{ context }}</strong><span>{{ sides[0].title }} · {{ tr("均分") }}</span>
      <AnimatedNumber :value="sides[0].averageValue" :enabled="animations" />
    </div>
  </div>
</template>

<style scoped>
.comparison { display:grid; flex:1; min-width:0; grid-template-columns:1fr auto 1fr; align-items:center; gap:2px 5px; font-size:11px; color:var(--bax-soft); }
.comparison > * { pointer-events:none; }
.team,.solo { display:flex; align-items:baseline; gap:5px; font-size:16px; font-weight:750; color:var(--bax-overlay-value); }
.team:nth-child(2) { grid-area:1/3; flex-direction:row-reverse; }
.team strong,.solo strong { font-size:12px; color:var(--team); }
.team small,.solo span:first-of-type { font-size:10px; color:var(--bax-soft); font-weight:500; }
.solo { grid-column:1/-1; }
.solo strong { margin-right:auto; }
.mine { --team:#81d2ff; }
.enemy { --team:#ff8977; }
.alpha { --team:var(--bax-alpha); }
.bravo { --team:var(--bax-bravo); }
.average { grid-area:1/2; }
.balance { display:flex; gap:2px; height:3px; grid-column:1/-1; }
.balance i { background:var(--team); }
.left,.right { color:var(--team); font-size:12px; }
.right { text-align:right; }
.context { grid-column:1/-1; text-align:center; }
.footer { display:flex; gap:9px; }
.footer .estimate { order:-1; }
.footer .balance { order:1; flex:1; height:4px; }
.footer .right { order:2; }
@container overlay-panel (max-width: 310px) {
  .team { font-size:14px; gap:3px; }
  .team strong { font-size:11px; }
  .partial .average { display:none; }
  .partial { grid-template-columns:1fr 0 1fr; }
}
</style>
