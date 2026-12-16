<script setup lang="ts">
import { onBeforeUnmount, ref, useId } from "vue";
import { tr } from "../../i18n/vue";
import { nativeText } from "../../i18n/feedback";
import { commands } from "../../shared/engine";
import type { StudyRow } from "../../shared/bindings/StudyRow";
import { studyLabels } from "./labels";
import { useJournal } from "./journal";
import { reportReturn } from "../navigation";

const props = defineProps<{ id: number; row: StudyRow | null }>();
const editor = useJournal(() => props.id, commands);
const expanded = ref(editor.value.dirty || !!reportReturn.value?.journalOpen);
const panelId = useId();
const copied = ref<boolean | null>(null);
const saved = ref(false);
let timer: number | undefined;
onBeforeUnmount(() => window.clearTimeout(timer));
async function copy() {
  window.clearTimeout(timer);
  try {
    await navigator.clipboard.writeText(String(props.id));
    copied.value = true;
    timer = window.setTimeout(() => { copied.value = null; }, 2000);
  } catch {
    copied.value = false;
  }
}
async function save() {
  saved.value = await editor.value.save();
}
</script>

<template>
  <button type="button" class="copy hint num" :title="tr('复制对局 ID')" :aria-label="tr('复制对局 ID {0}', id)" @click="copy">
    ID {{ id }}
    <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" aria-hidden="true">
      <rect x="5" y="5" width="9" height="9" rx="1"/><path d="M3 11H2V2h9v1"/>
    </svg>
  </button>
  <span v-if="copied !== null" role="status" :class="copied ? 'ok' : 'error'">{{ copied ? tr("已复制") : tr("复制失败，请手动选择 ID") }}</span>
  <span v-if="row" class="hint" :title="row.hasLocalLog ? tr('本机日志') : tr('仅远端战报')">
    <span class="full">{{ row.hasLocalLog ? tr("本机日志") : tr("仅远端战报") }}</span>
    <span class="compact">{{ row.hasLocalLog ? tr("本地") : tr("远端") }}</span>
  </span>
  <span class="action-break" aria-hidden="true"></span>
  <span class="journal-actions">
    <button class="star" type="button" :aria-pressed="editor.current?.favorite ?? false" :aria-label="tr('收藏比赛')"
      :title="editor.current?.favorite ? tr('取消收藏') : tr('收藏比赛')" :disabled="editor.busy || !editor.current || editor.conflict"
      @click="editor.toggleFavorite()">
      <svg viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.75" aria-hidden="true">
        <path d="m12 3 2.8 5.7 6.3.9-4.5 4.4 1.1 6.2-5.7-3-5.7 3 1.1-6.2-4.5-4.4 6.3-.9Z"/>
      </svg>
    </button>
    <button class="notes" type="button" :title="tr('备注与标签')" :aria-label="tr('备注与标签')" :aria-expanded="expanded" :aria-controls="panelId" @click="expanded = !expanded">
      <span class="full">{{ tr("备注与标签") }}</span><span class="compact">{{ tr("备注") }}</span><span v-if="editor.dirty" :title="tr('草稿未保存')"> *</span>
      <span v-else-if="editor.current?.note || editor.current?.tags.length || (editor.current && editor.current.queue !== 'unknown')" class="marked" :title="tr('已有记录')"></span>
    </button>
  </span>
  <div v-if="editor.error" class="feedback row" role="alert">
    <span class="error">{{ nativeText(editor.error) }}</span>
    <button v-if="editor.conflict || !editor.current" type="button" :disabled="editor.busy" @click="expanded = true; editor.refresh()">{{ tr("重新读取") }}</button>
  </div>
  <form v-show="expanded" :id="panelId" class="journal" @submit.prevent="save">
    <template v-if="editor.current">
      <div v-if="editor.review" class="review hint" role="status">
        <strong>{{ tr("已保留草稿，请核对最新记录后保存。") }}</strong>
        <p>{{ editor.current.note || tr("无备注") }}</p>
        {{ editor.current.tags.join(", ") || tr("无标签") }} · {{ tr(studyLabels.queue[editor.current.queue]) }}
      </div>
      <label>{{ tr("比赛备注") }}
        <textarea v-model="editor.draft.note" rows="3" :disabled="editor.busy" />
      </label>
      <div class="fields">
        <label>{{ tr("标签") }}
          <input v-model="editor.draft.tags" type="text" :placeholder="tr('用逗号分隔标签')" :disabled="editor.busy" />
        </label>
        <label>{{ tr("组队方式") }}
          <select v-model="editor.draft.queue" :disabled="editor.busy" :title="tr('手动标记优先于自动识别。')">
            <option value="unknown">{{ tr("自动识别：{0}", tr(studyLabels.queue[row?.detectedQueue ?? "unknown"])) }}</option>
            <option value="solo">{{ tr("单排") }}</option>
            <option value="party">{{ tr("组排") }}</option>
          </select>
        </label>
      </div>
      <div class="row">
        <button class="primary" :disabled="!editor.dirty || editor.busy || editor.conflict">{{ editor.busy ? tr("正在保存…") : tr("保存备注") }}</button>
        <button v-if="editor.dirty" type="button" :disabled="editor.busy" @click="editor.discard(); saved = false">{{ tr("放弃草稿") }}</button>
        <span v-if="editor.dirty" class="hint" role="status">{{ tr("草稿未保存") }}</span>
        <span v-else-if="saved" class="ok" role="status">{{ tr("已保存") }}</span>
      </div>
    </template>
    <span v-else-if="editor.busy" role="status" class="hint">{{ tr("正在读取备注…") }}</span>
  </form>
</template>

<style scoped>
.copy, .star, .journal-actions { display: inline-flex; align-items: center; gap: .3em; }
.copy { user-select: text; padding: 3px; border-color: transparent; background: transparent; }
.copy svg { width: 1.05em; height: 1.05em; }
.journal-actions { margin-inline-start: auto; }
.action-break { display: none; }
@container report-actions (max-width: 36em) {
  .action-break { display: block; flex-basis: 100%; }
  .journal-actions { margin-inline-start: 0; }
}
.star { padding-inline: .5em; }
.star svg { width: 1.4em; height: 1.5em; fill: none; }
.star[aria-pressed=true], .notes[aria-expanded=true] { color: var(--bax-accent-text); }
.star[aria-pressed=true] svg { fill: currentColor; }
.notes { padding-inline: .65em; }
.compact { display: none; }
@container workspace (max-width: 50em) {
  .compact { display: inline; }
  .full { display: none; }
  .journal-actions { font-size: .9em; }
  .notes { padding-inline: .45em; }
}
.marked { display: inline-block; margin-inline-start: .4em; width: .45em; height: .45em; border-radius: 50%; vertical-align: middle; background: var(--bax-accent); }
input::placeholder { color: var(--bax-muted); }
input:focus-visible, select:focus-visible, textarea:focus-visible { outline: 2px solid var(--bax-accent); outline-offset: 1px; }
.journal, .feedback { flex-basis: 100%; order: 1; min-width: 0; overflow-wrap: anywhere; }
.journal { display: grid; gap: .65em; border-block: 1px solid var(--bax-border); padding-block: .75em; margin-block: .3em; }
.fields { display: grid; grid-template-columns: 1fr auto; gap: .8em; }
label { display: grid; gap: .25em; min-width: 0; }
input, textarea, select { width: 100%; min-width: 0; padding: 5px 8px; border: 1px solid var(--bax-border); border-radius: var(--bax-radius-sm); background: var(--bax-surface-2); color: var(--bax-fg); }
textarea { font: inherit; resize: vertical; }
.review p { margin-block: .4em; white-space: pre-wrap; }
</style>
