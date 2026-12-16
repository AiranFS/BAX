<script setup lang="ts">
import { computed, onActivated, onMounted, ref, shallowRef } from "vue";
import { locale, tr } from "../../i18n/vue";
import type { DataHealth } from "../../shared/bindings/DataHealth";
import { commands } from "../../shared/engine";

const health = shallowRef<DataHealth | null>(null);
const archive = computed(() => health.value?.archive);
const full = computed(() => !!archive.value && archive.value.pending >= archive.value.retryLimit);
const busy = ref<"read" | "retry" | null>(null);
const error = ref<"read" | "retry" | null>(null);
const queued = ref<number | null>(null);

async function refresh(retry = false) {
  if (busy.value || (retry && (full.value || !archive.value?.retryable))) return;
  queued.value = null;
  error.value = null;
  busy.value = retry ? "retry" : "read";
  try {
    if (retry) queued.value = await commands.retryMissingReports();
    busy.value = "read";
    health.value = await commands.dataHealth();
  } catch {
    error.value = busy.value;
    health.value = null;
  } finally {
    busy.value = null;
  }
}

onMounted(() => refresh());
onActivated(() => refresh());

function size(bytes: number | null) {
  if (bytes == null) return tr("未知");
  const unit = bytes >= 1048576 ? 2 : bytes >= 1024 ? 1 : 0;
  return (bytes / 1024 ** unit).toLocaleString(locale.value, { maximumFractionDigits: 1 })
    + " " + ["B", "KiB", "MiB"][unit];
}
const rows = computed(() => {
  if (!health.value) return [];
  const { archive: a, cacheBytes, replayBytes } = health.value;
  return [
    [tr("日志对局"), a.logMatches], [tr("玩家档案"), a.players], [tr("已归档战报"), a.reports],
    [tr("缺失战报"), a.missing], [tr("战报队列"), a.pending], [tr("取消对局"), a.cancelled],
    [tr("缓存库文件"), size(cacheBytes)], [tr("回放缓存"), size(replayBytes)], [tr("可补取"), a.retryable],
  ] as const;
});
</script>

<template>
  <section id="data-health" class="card" aria-labelledby="health-heading" :aria-busy="!!busy">
    <div class="row">
      <h2 id="health-heading">{{ tr("数据健康") }}</h2>
      <button type="button" :disabled="!!busy" @click="refresh()">{{ busy === "read" ? tr("正在刷新…") : tr("刷新统计") }}</button>
    </div>
    <template v-if="archive">
      <dl>
        <div v-for="[label, value] in rows" :key="label">
          <dt>{{ label }}</dt><dd class="num">{{ value.toLocaleString(locale) }}</dd>
        </div>
      </dl>
      <p class="hint">{{ tr("缺报只统计本机日志中已结束且未取消的对局，含排队中的战报。") }}</p>
      <div class="row">
        <button type="button" :disabled="!!busy || full || !archive.retryable" @click="refresh(true)">
          {{ busy === "retry" ? tr("正在排队…") : tr("补取缺失战报") }}
        </button>
        <span class="hint">{{ full ? tr("队列已满，稍后刷新统计。") : !archive.retryable ? tr("暂无可补取的战报。")
          : tr("按原有间隔联网补取，队列最多补至 {0} 场。", archive.retryLimit) }}</span>
      </div>
    </template>
    <p v-if="queued != null" role="status">{{ tr("已加入补取队列：{0}", queued) }}</p>
    <p v-if="error" class="error" role="alert">{{ error === "retry" ? tr("补取失败，请刷新统计后重试。") : tr("读取数据健康失败，请刷新统计。") }}</p>
  </section>
</template>

<style scoped>
h2 { margin: 0 auto 0 0; }
.row { flex-wrap: wrap; }
dl {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 15em), 1fr));
  gap: 0 calc(28px * var(--bax-density));
}
dl div {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: .6em;
  padding-block: calc(7px * var(--bax-density));
  border-bottom: 1px solid var(--bax-border);
}
dt { color: var(--bax-muted); overflow-wrap: anywhere; }
dd { margin: 0; font-weight: 600; white-space: nowrap; }
</style>
