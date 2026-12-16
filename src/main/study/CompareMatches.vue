<script setup lang="ts">
import { computed, nextTick, ref } from "vue";
import { tr } from "../../i18n/vue";
import { commands } from "../../shared/engine";
import { mapLabel, mmss, teamNames } from "../../shared/format";
import type { StrengthRating } from "../../shared/bindings/StrengthRating";
import type { RadarValues } from "../career/performance";
import type { StudyRow } from "../../shared/bindings/StudyRow";
import { historyComparison as pin } from "../navigation";
import { unavailable, useComparison } from "./compare";
import { localTime } from "./export";
import { ratingLabel, specLabel, studyLabels } from "./labels";
import StudyExport from "./StudyExport.vue";

const props = defineProps<{ row: StudyRow | null; disabled: boolean; strength?: StrengthRating | null; radar?: RadarValues }>();
const reason = computed(() => unavailable(props.row));
const { pair, message, retry, reload } = useComparison(() => pin.value, () => props.disabled ? null : props.row, commands);

const startButton = ref<HTMLButtonElement>();
const clearButton = ref<HTMLButtonElement>();
async function compare() {
  const row = props.row;
  if (pin.value) pin.value = null;
  else if (row?.selfId != null && !props.disabled && !reason.value) {
    pin.value = { matchId: row.matchId, accountId: row.selfId };
  }
  await nextTick();
  (pin.value ? clearButton : startButton).value?.focus({ preventScroll: true });
}

const fields = computed(() => {
  const rows = pair.value;
  if (!rows) return [];
  const field = (label: string, read: (r: StudyRow) => string) => ({ label, values: rows.map(read) });
  return [
    field(tr("本地时间"), r => r.at == null ? "–" : localTime(r.at)),
    field(tr("对局结果"), r => tr(studyLabels.outcome[r.outcome])),
    field(tr("模式"), r => tr(studyLabels.mode[r.mode]) + " · " + (r.selfTeam && teamNames[r.selfTeam])),
    field(tr("时长"), r => r.durationMs == null ? "–" : mmss(r.durationMs)),
    field(tr("专精组合"), r => specLabel(r.specs) || "–"),
    field(tr("ELO 变化"), r => ratingLabel(r.ratingDelta, true)),
    field(tr("摧毁分"), r => ratingLabel(r.performance?.destructionScore)),
    field(tr("损失分"), r => ratingLabel(r.performance?.lossScore)),
    field(tr("出兵分"), r => ratingLabel(r.performance?.spawnedScore)),
    field(tr("击毁 / 损失"), r => ratingLabel(r.performance?.kills) + " / " + ratingLabel(r.performance?.losses)),
    field(tr("占点"), r => ratingLabel(r.performance?.objectives)),
    field(tr("补给队友") + " (kg)", r => ratingLabel(r.performance?.suppliedAllies)),
  ];
});
</script>

<template>
  <button v-if="!pin" ref="startButton" type="button" class="compare" :disabled="disabled || !!reason"
    :title="reason || tr('固定这场比赛，与另一场对比')" @click="compare">{{ tr("对比") }}</button>
  <StudyExport v-if="row && !reason" :row="row" :strength="strength" :radar="radar" :disabled="disabled" />
  <span v-else-if="!pin && !disabled" class="why hint">{{ tr("对比与分享") }} · {{ reason }}</span>
  <section v-if="pin" class="comparison">
    <div class="row">
      <strong>{{ tr("战报对比") }}</strong>
      <span class="hint">{{ tr("固定 #{0}", pin.matchId) }}</span>
      <span class="hint" role="status">{{ disabled ? tr("正在查询…") : message || tr("本人视角 · 短横表示缺少数据") }}</span>
      <button ref="clearButton" type="button" class="compare clear" @click="compare">{{ tr("清空对比") }}</button>
      <button v-if="retry" type="button" @click="reload">{{ tr("重试") }}</button>
    </div>
    <table v-if="pair" class="num" :aria-label="tr('战报对比')">
      <thead>
        <tr>
          <th scope="col">{{ tr("地图") }}</th>
          <th v-for="r in pair" :key="r.matchId" scope="col">
            {{ r.map ? mapLabel(r.map) : tr("地图未知") }}
            <span class="hint">#{{ r.matchId }}</span>
          </th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="field in fields" :key="field.label">
          <th scope="row">{{ field.label }}</th>
          <td v-for="(value, index) in field.values" :key="index">{{ value }}</td>
        </tr>
      </tbody>
    </table>
  </section>
</template>

<style scoped>
.compare { padding-inline: .55em; }
.compare:focus-visible { outline: 2px solid var(--bax-accent-text); outline-offset: 1px; }
.clear { margin-inline-start: auto; padding-block: .2em; color: var(--bax-accent-text); font-size: .9em; }
.comparison, .why { flex-basis: 100%; min-width: 0; order: 2; }
.comparison { padding-block: .65em; margin-block: .4em; border-block: 1px solid var(--bax-border); }
table { width: 100%; margin-top: .6em; table-layout: fixed; border-collapse: collapse; font-size: calc(13px * var(--bax-font-scale)); }
th, td { text-align: right; padding: .24em .45em; overflow-wrap: anywhere; }
thead th { background: var(--bax-surface-2); text-transform: none; letter-spacing: normal; font-family: inherit; }
thead th span { display: block; font-weight: 400; }
th:first-child { width: 29%; text-align: left; color: var(--bax-muted); font-weight: 500; }
tbody tr + tr > * { border-top: 1px solid var(--bax-divider); }
</style>
