<script setup lang="ts">
import { computed, nextTick, ref } from "vue";
import { tr } from "../i18n/vue";
import { nativeText } from "../i18n/feedback";
import { commands } from "../shared/engine";
import { mmss } from "../shared/format";
import { useJournal } from "./study/journal";
import { saveLocal } from "./study/save";
import { notesText, validTime } from "./review";

// 两个入口均以比赛号为组件 key；离开本场后在途操作只更新原比赛的会话。
const props = defineProps<{ id: number; available: boolean; capture?: () => number | undefined; initialOpen?: boolean }>();
const emit = defineEmits<{ jump: [seconds: number] }>();
const editor = useJournal(() => props.id, commands);
const expanded = ref(!!props.initialOpen);
defineExpose({ expanded });
const marks = computed(() => [...(editor.value.current?.bookmarks ?? [])].sort((a, b) => a.atSeconds - b.atSeconds));
const locked = computed(() => editor.value.busy || !editor.value.current || editor.value.conflict);
const field = ref<HTMLInputElement>();
const draft = ref<{ atSeconds: number; note: string } | null>(null);
const savingFile = ref(false);
const result = ref("");

function mark() {
  const atSeconds = props.capture?.();
  if (!validTime(atSeconds)) return;
  result.value = "";
  draft.value = { atSeconds, note: "" };
  expanded.value = true;
  void nextTick(() => field.value?.focus());
}
async function save(remove?: number) {
  const next = marks.value.slice();
  if (remove != null) next.splice(remove, 1);
  else if (draft.value) next.push({ ...draft.value });
  else return;
  result.value = "";
  if (await editor.value.saveBookmarks(next)) {
    if (remove == null) draft.value = null;
    result.value = tr("已保存");
  }
}
async function download() {
  const journal = editor.value.current;
  if (!journal || savingFile.value) return;
  savingFile.value = true;
  result.value = "";
  try {
    const status = await saveLocal("notes", notesText(tr("对局 ID {0}", props.id), journal));
    result.value = status === "saved" ? tr("已保存") : status === "cancelled" ? tr("未选择保存位置") : tr("已交给浏览器下载。");
  } catch {
    result.value = tr("导出失败，请重试或更换保存位置。");
  } finally { savingFile.value = false; }
}
</script>

<template>
  <div class="replay-notes">
    <div class="actions">
      <button v-if="capture" type="button" :disabled="locked || !!draft" @click="mark">{{ tr("暂停并添加书签") }}</button>
      <button type="button" :aria-expanded="expanded" @click="expanded = !expanded">
        {{ tr("复盘笔记") }}<span v-if="marks.length" class="num"> · {{ marks.length }}</span><span v-if="draft"> *</span>
      </button>
      <span v-if="editor.busy" class="hint" role="status">{{ editor.current ? tr("正在保存…") : tr("正在读取备注…") }}</span>
    </div>
    <template v-if="expanded">
      <div v-if="editor.error" class="actions" role="alert">
        <span class="error">{{ nativeText(editor.error) }}</span>
        <button type="button" :disabled="editor.busy" @click="editor.refresh()">{{ tr("重新读取") }}</button>
      </div>
      <form v-if="draft" class="actions" @submit.prevent="save()">
        <b class="num">{{ mmss(draft.atSeconds * 1000) }}</b>
        <input ref="field" v-model="draft.note" :disabled="editor.busy" :aria-label="tr('书签备注')" :placeholder="tr('书签备注')" />
        <button class="primary" :disabled="locked">{{ tr("保存书签") }}</button>
        <button type="button" :disabled="editor.busy" @click="draft = null">{{ tr("放弃草稿") }}</button>
      </form>
      <template v-if="editor.current">
        <p v-if="editor.current.note" class="note">{{ editor.current.note }}</p>
        <p v-if="editor.current.tags.length" class="hint">{{ editor.current.tags.join(", ") }}</p>
        <ul v-if="marks.length">
          <li v-for="(m, index) in marks" :key="index" class="actions">
            <button v-if="available" type="button" class="num" @click="emit('jump', m.atSeconds)">{{ tr("跳至 {0}", mmss(m.atSeconds * 1000)) }}</button>
            <span v-else class="num">{{ mmss(m.atSeconds * 1000) }}</span>
            <span class="note">{{ m.note }}</span>
            <button type="button" :disabled="locked" :aria-label="tr('删除书签 {0}', mmss(m.atSeconds * 1000))" @click="save(index)">{{ tr("删除") }}</button>
          </li>
        </ul>
        <p v-else-if="!draft" class="hint">{{ tr("在回放中暂停并添加书签，可记下当前时刻。") }}</p>
        <div v-if="marks.length || editor.current.note || editor.current.tags.length" class="actions">
          <button type="button" :disabled="locked || savingFile" @click="download">{{ tr("导出笔记") }}</button>
          <span class="hint">{{ tr("仅导出本场已保存的备注、标签和书签。") }}</span>
        </div>
        <span v-if="result" role="status">{{ result }}</span>
      </template>
    </template>
  </div>
</template>

<style scoped>
.replay-notes { display: grid; gap: 8px; margin-block: 8px; overflow-wrap: anywhere; }
.actions { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
.actions button { padding: 4px 8px; }
ul, p { margin: 0; padding: 0; }
ul { max-height: 32vh; overflow: auto; }
li { border-top: 1px solid var(--bax-divider); padding-block: 4px; }
.note, input { flex: 1 1 9em; min-width: 0; white-space: pre-wrap; }
</style>
