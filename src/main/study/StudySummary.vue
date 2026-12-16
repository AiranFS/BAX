<script setup lang="ts">
import { tr } from "../../i18n/vue";
import type { StudyTotals } from "../../shared/bindings/StudyTotals";
import { percent } from "../../shared/format";
import { ratingLabel } from "./labels";

defineProps<{ totals: StudyTotals }>();
</script>

<template>
  <details class="totals hint num">
    <summary :title="tr('查看全部筛选结果的统计')">
      <strong>{{ tr("{0} 场", totals.total) }}</strong>
      <span>{{ tr("{0} 胜 {1} 负 {2} 平", totals.wins, totals.losses, totals.draws) }}</span>
      <span>{{ tr("胜率") }} {{ percent(totals.winRate) }}</span>
    </summary>
    <div class="breakdown">
      <span>{{ tr("已判胜负") }} {{ totals.wins + totals.losses }}</span>
      <span>{{ tr("取消") }} {{ totals.cancelled }}</span>
      <span>{{ tr("胜负未判定") }} {{ totals.unknown }}</span>
      <span>{{ tr("有战报") }} {{ totals.ready }}</span>
      <span>{{ tr("本机日志") }} {{ totals.total - totals.remoteOnly }}</span>
      <span>{{ tr("仅远端战报") }} {{ totals.remoteOnly }}</span>
      <span>{{ tr("时间未知") }} {{ totals.total - totals.dated }}</span>
      <span>{{ tr("已记录组队") }} {{ totals.knownQueue }}</span>
      <span>{{ tr("ELO 变化") }} {{ ratingLabel(totals.ratingDelta, true) }} ({{ totals.rated }})</span>
      <span>{{ tr("ELO 峰值") }} {{ ratingLabel(totals.peakRating) }}</span>
      <span>{{ tr("有表现数据") }} {{ totals.performanceSamples }}</span>
      <span>{{ tr("已识别专精") }} {{ totals.identifiedSpecs }}</span>
      <span>{{ tr("已识别阵营") }} {{ totals.identifiedFaction }}</span>
      <span>{{ tr("已知版本") }} {{ totals.knownVersion }}</span>
    </div>
    <p>{{ tr("统计全部筛选结果。胜率仅计已判胜负的场次，ELO 括号内为有效场次。") }}</p>
  </details>
</template>

<style scoped>
.totals { flex: 1; min-width: 0; }
summary { cursor: pointer; line-height: 1.7; }
summary:hover, strong { color: var(--bax-fg); }
summary span { margin-inline-start: .65em; white-space: nowrap; }
.breakdown { overflow-wrap: anywhere; display: grid; grid-template-columns: repeat(auto-fit, minmax(8em, 1fr)); gap: .25em; margin-top: .5em; }
p { margin: .5em 0 0; }
</style>
