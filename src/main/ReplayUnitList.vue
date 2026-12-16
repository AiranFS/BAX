<script setup lang="ts">
import { tr } from "../i18n/vue";
import { unitName } from "./unit-labels";
import { computed } from "vue";
import ReviewTime from "./ReviewTime.vue";
import type { ReplayUnit } from "../shared/bindings/ReplayUnit";

defineEmits<{ review: [seconds: number] }>();
const props = defineProps<{
  available: boolean;
  units: ReplayUnit[];
  targets: Map<number, { name: string; owner: string }>;
}>();
const active = computed(() => props.units.filter(u => u.kills.length));
const idle = computed(() => props.units.filter(u => !u.kills.length));
function target(netId: number | null) {
  return netId == null ? undefined : props.targets.get(netId);
}
</script>

<template>
  <div class="replay-units">
    <p v-if="!units.length" class="hint">{{ tr("回放未记录该玩家的单位。") }}</p>
    <section v-for="unit in active" :key="unit.netId ?? 'unknown'" class="instance">
      <header>
        <strong>{{ unitName(unit.name) }}</strong>
        <small v-if="unit.netId != null" class="num">#{{ unit.netId }}</small>
        <span class="total">{{ tr("摧毁 {0}", unit.kills.length) }}</span>
      </header>
      <ul>
        <li v-for="(kill, i) in unit.kills" :key="i">
          <span class="num time"><ReviewTime :seconds="kill.seconds" :available="available" :missing="tr('时间未知')" @review="$emit('review', $event)" /></span>
          <span>{{ unitName(target(kill.victimNetId)?.name ?? tr("未知目标")) }}
            <small v-if="kill.victimNetId != null" class="num">#{{ kill.victimNetId }}</small>
          </span>
          <small>{{ target(kill.victimNetId)?.owner ?? tr("归属未知") }}</small>
        </li>
      </ul>
    </section>
    <details v-if="idle.length" class="idle">
      <summary>{{ tr("无摧毁记录的单位（{0}）", idle.length) }}</summary>
      <ul><li v-for="unit in idle" :key="unit.netId ?? 'unknown'">{{ unitName(unit.name) }} <small class="num">#{{ unit.netId }}</small></li></ul>
    </details>
  </div>
</template>

<style scoped>
.replay-units { max-height: min(24rem, 55vh); overflow: auto; padding: 0 8px; text-align: start; white-space: normal; overflow-wrap: anywhere; }
.instance { padding: 8px 0; border-bottom: 1px solid var(--bax-divider); }
header, li { display: flex; flex-wrap: wrap; align-items: baseline; gap: 2px 6px; }
header strong { color: var(--bax-fg); }
.total { margin-inline-start: auto; }
small, .time, summary { color: var(--bax-muted); }
ul { list-style: none; margin: 4px 0; padding: 0; }
li { padding: 2px 0; }
.time { min-width: 4ch; }
.idle { margin: 8px 0; }
summary { cursor: pointer; }
</style>
