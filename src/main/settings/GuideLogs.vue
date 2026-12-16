<script setup lang="ts">
import { ref } from "vue";
import { logImportText } from "../../i18n/feedback";
import { tr } from "../../i18n/vue";
import { commands, errorText } from "../../shared/engine";
import type { ImportSummary } from "../../shared/bindings/ImportSummary";
import LogDirectory from "../LogDirectory.vue";

const busy = ref(false);
const failure = ref("");
const summary = ref<ImportSummary>();
async function importLogs() {
  if (busy.value) return;
  busy.value = true;
  failure.value = "";
  summary.value = undefined;
  try {
    const files = await commands.pickLogFiles(true);
    if (files.length) summary.value = await commands.importHistory(files);
  } catch (error) {
    failure.value = errorText(error);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <LogDirectory settings />
  <div class="row import">
    <button :disabled="busy" :title="tr('选择一份或多份历史日志导入比赛记录')" @click="importLogs">
      {{ busy ? tr("正在导入…") : tr("导入日志文件…") }}
    </button>
    <span v-if="failure" role="alert" class="error">{{ failure }}</span>
    <span v-if="summary" role="status" :class="summary.failed ? 'error' : 'ok'">{{ logImportText(summary) }}</span>
  </div>
</template>

<style scoped>
.import { margin-top: 10px; overflow-wrap: anywhere; }
</style>
