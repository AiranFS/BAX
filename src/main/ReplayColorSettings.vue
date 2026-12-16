<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { tr } from "../i18n/vue";
import { parseReplayLabelCode } from "../replay/label-colors";
import { errorText, useSnapshot } from "../shared/engine";
import { saveSetting, useSetting } from "../shared/settings";

const snapshot = useSnapshot();
const settings = useSetting(snapshot, "ui.replayLabelColors");
type Source = typeof settings.value.source;
const editingImport = ref(false);
const source = computed(() => editingImport.value ? "import" : settings.value.source);
const code = ref("");
const saving = ref(false);
const failure = ref("");
watch(() => settings.value.code, value => { code.value = typeof value === "string" ? value : ""; }, { immediate: true });

async function selectSource(event: Event) {
  const select = event.target as HTMLSelectElement;
  const next = select.value as Source;
  failure.value = "";
  editingImport.value = next === "import";
  if (next === "import") return;
  if (!(await save(next))) select.value = source.value;
}

async function save(source: Source, importedCode = settings.value.code) {
  saving.value = true;
  try {
    await saveSetting(settings.value, "ui.replayLabelColors", { source, code: importedCode });
    editingImport.value = false;
    return true;
  } catch (error) {
    failure.value = errorText(error);
    return false;
  } finally {
    saving.value = false;
  }
}

function importColors() {
  failure.value = "";
  if (!parseReplayLabelCode(code.value)) {
    failure.value = tr("颜色代码无效。请粘贴包含 11 项颜色的游戏导出代码。");
    return;
  }
  void save("import", code.value.trim());
}
</script>

<template>
  <section aria-labelledby="replay-colors-heading">
    <h2 id="replay-colors-heading">{{ tr("回放与轨迹图配色") }}</h2>
    <label class="row">
      {{ tr("配色来源") }}
      <select :value="source" :disabled="saving || !snapshot" @change="selectSource">
        <option value="game">{{ tr("跟随游戏") }}</option>
        <option value="import">{{ tr("导入颜色代码") }}</option>
        <option value="bax">{{ tr("BAX 配色") }}</option>
      </select>
    </label>
    <p v-if="source === 'game'" class="hint">{{ tr("打开回放时读取游戏标签颜色，读取失败时使用 BAX 配色。") }}</p>
    <form v-if="source === 'import'" class="row code-entry" @submit.prevent="importColors">
      <input v-model="code" type="text" :aria-label="tr('游戏标签颜色代码')" :placeholder="tr('粘贴游戏标签颜色代码')" :disabled="saving || !snapshot" spellcheck="false" autocomplete="off" />
      <button type="submit" :disabled="saving || !snapshot">{{ tr("导入") }}</button>
    </form>
    <p v-if="failure" class="error" role="alert">{{ failure }}</p>
  </section>
</template>

<style scoped>
.row { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; }
.code-entry { margin-top: 8px; }
.code-entry input { flex: 0 1 28rem; min-width: 0; }
</style>
