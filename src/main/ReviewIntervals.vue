<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { tr } from "../i18n/vue";
import type { MatchAnalysis } from "../shared/bindings/MatchAnalysis";
import { count, mmss, teamNames } from "../shared/format";
import { changeIndex, curveSecond, intervalTotal, type TeamCurve } from "./review";
import ReviewTime from "./ReviewTime.vue";

const props = defineProps<{ curves: TeamCurve[]; analysis: MatchAnalysis; available: boolean }>();
const range = defineModel<[number, number] | null>({ required: true });
defineEmits<{ review: [seconds: number] }>();
const start = computed(() => range.value?.[0] ?? 0);
const end = computed(() => range.value?.[1] ?? props.analysis.minutes);
const at = ref(0);
const second = (minute: number) => curveSecond(minute, props.analysis) ?? 0;
const time = (minute: number) => mmss(second(minute) * 1000);
const changes = computed(() => changeIndex(props.curves).slice(0, 3));
const totals = computed(() => props.curves.map(curve => ({
  team: curve.team, ...intervalTotal(curve, start.value, end.value),
})));
function select(a: number, b: number) {
  range.value = [a, b];
}
watch([start, end], ([a]) => { at.value = second(a); }, { immediate: true });
watch(() => props.analysis.minutes, max => { if (end.value > max) range.value = null; });
</script>

<template>
  <section v-if="second(analysis.minutes)" class="intervals" :aria-label="tr('区间变化')">
    <div v-if="available" class="seek">
      <input v-model.number="at" type="range" min="0" :max="second(analysis.minutes)" :aria-label="tr('选择复盘时刻')"
        :aria-valuetext="mmss(at * 1000)" />
      <ReviewTime :seconds="at" available @review="$emit('review', $event)" />
    </div>
    <p v-if="available" class="hint">{{ tr("点击曲线或选择时刻，提前 10 秒定位并暂停。") }}</p>
    <div class="range">
      <strong>{{ tr("区间变化") }}</strong>
      <label>{{ tr("起点") }}
        <select :value="start" class="num" @change="select(Number(($event.target as HTMLSelectElement).value), end)">
          <option v-for="n in end" :key="n" :value="n - 1">{{ time(n - 1) }}</option>
        </select>
      </label>
      <label>{{ tr("终点") }}
        <select :value="end" class="num" @change="select(start, Number(($event.target as HTMLSelectElement).value))">
          <option v-for="n in analysis.minutes - start" :key="n" :value="n + start">{{ time(n + start) }}</option>
        </select>
      </label>
      <button v-if="range" type="button" @click="range = null">{{ tr("全局") }}</button>
    </div>
    <div class="totals">
      <div v-for="t in totals" :key="t.team">
        <b>{{ teamNames[t.team] }}</b>
        <span>{{ tr("净出兵") }} <b class="num">{{ count(t.deployed) }}</b></span>
        <span>{{ tr("损失") }} <b class="num">{{ count(t.lost) }}</b></span>
      </div>
    </div>
    <template v-if="changes.length">
      <p class="hint">{{ tr("每分钟变化最大的曲线，按变化幅度列出前三个区间。") }}</p>
      <div v-for="item in changes" :key="item.minute" class="change">
        <button type="button" class="num" :aria-pressed="start === item.minute && end === item.minute + 1"
          @click="select(item.minute, item.minute + 1)">{{ time(item.minute) }}–{{ time(item.minute + 1) }}</button>
        <span>{{ item.metric === 'lost' ? tr("{0} 损失", teamNames[item.team]) : tr("{0} 净出兵", teamNames[item.team]) }}</span>
        <b class="num">{{ item.value > 0 ? "+" : "" }}{{ count(item.value) }}</b>
        <ReviewTime v-if="available" :seconds="second(item.minute)" available @review="$emit('review', $event)" />
      </div>
    </template>
  </section>
</template>

<style scoped>
.intervals { margin-block: 4px 16px; padding-bottom: 12px; border-bottom: 1px solid var(--bax-divider); }
.seek, .range, .change, .totals > div { display: flex; align-items: center; flex-wrap: wrap; gap: 4px 10px; }
.seek input { flex: 1; min-width: 6em; margin: 0; accent-color: var(--bax-accent); }
.range { margin-block: 14px 8px; }
.totals { display: grid; gap: 6px; grid-template-columns: repeat(auto-fit, minmax(min(100%, 18em), 1fr)); }
.totals > div { background: var(--bax-surface-2); padding: 6px 8px; }
.totals span { color: var(--bax-muted); }
.totals b { color: var(--bax-fg); }
select, button { padding: 3px 6px; }
select { background: var(--bax-surface-2); color: var(--bax-fg); border: 1px solid var(--bax-faint); border-radius: var(--bax-radius-xs); }
button[aria-pressed="true"] { background: var(--bax-selected-bg); border-color: var(--bax-selected-edge); }
.change { padding-block: 3px; }
.change b { margin-inline-start: auto; }
p { margin: 6px 0; }
</style>
