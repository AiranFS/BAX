<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import { MessageError } from "../../i18n";
import { locale, tr } from "../../i18n/vue";
import { useRadarBaselines } from "../../shared/settings";
import type { RadarValues } from "../career/performance";
import { commands, useSnapshot } from "../../shared/engine";
import type { StudyRow } from "../../shared/bindings/StudyRow";
import type { CareerSummary } from "../../shared/bindings/CareerSummary";
import { exportCsv, type ExportScope } from "./export";
import { localDay } from "./filters";
import { careerCard, drawCard, reportCard, shareFilter } from "./share";
import { saveLocal, type SaveResult } from "./save";

const props = defineProps<{
  scope?: ExportScope;
  career?: CareerSummary;
  row?: StudyRow;
  disabled?: boolean;
  radar?: RadarValues;
}>();
const baselines = useRadarBaselines(useSnapshot());
const from = ref("");
const to = ref("");
const rendering = ref(false);
const dialog = ref<HTMLDialogElement>();
const canvas = ref<HTMLCanvasElement>();
const title = computed(() => props.scope ? tr("导出 CSV") : props.career ? tr("分享战绩") : tr("分享战报"));
const working = ref(false);
const result = ref<SaveResult>();
const error = ref("");
const description = ref("");
const total = computed(() => props.scope?.total ?? props.career?.totals.total);
const previewTotal = ref<number>();
let revision = 0;

function close() {
  ++revision;
  rendering.value = false;
  dialog.value?.close();
  working.value = false;
  error.value = "";
  result.value = undefined;
  description.value = "";
}
// 归档刷新会替换行和汇总对象。相同视角保留画布和在途保存；更换比赛、账号或筛选才作废。
const context = computed(() => JSON.stringify(props.row
  ? [props.row.matchId, props.row.selfId, props.row.selfTeam]
  : props.scope?.filter ?? props.career?.filter));
watch([context, locale], close);
onBeforeUnmount(close);

async function preview() {
  previewTotal.value = total.value;
  error.value = "";
  result.value = undefined;
  description.value = "";
  if (props.scope) return;
  const current = ++revision;
  rendering.value = true;
  try {
    let summary: CareerSummary | undefined;
    if (props.career) {
      await nextTick();
      if (current !== revision) return;
      const { accountId } = props.career.filter;
      if (accountId == null) throw Error();
      const filter = shareFilter(accountId, from.value, to.value);
      if (!filter || dialog.value?.querySelector("input:invalid")) {
        error.value = tr("请填写完整日期，且结束日期不得早于开始日期。");
        return;
      }
      summary = await commands.careerSummary(filter);
      if (current !== revision) return;
      if (summary.filter.accountId !== accountId) throw Error();
      if (!summary.totals.total) {
        error.value = tr("没有找到符合条件的对局。");
        return;
      }
    }
    const card = summary ? careerCard(summary) : reportCard(props.row ?? null);
    if (!card || !canvas.value) throw Error();
    const radar = summary ? summary.radar : props.radar;
    await document.fonts.load('700 36px "Inter Variable"');
    if (current !== revision) return;
    drawCard(canvas.value, card, { radar, baselines: baselines.value });
    description.value = [card.heading, tr("作战效能"), tr("单位偏好"), tr("ELO 走势"), card.before, card.after, card.period, card.title, card.summary, card.result, card.detail,
      ...card.metrics.map(m => m.label + " " + m.value + (m.samples == null ? "" : " (" + m.samples + ")")),
      card.footer].join(" · ");
  } catch {
    if (current === revision) error.value = tr("图片生成失败，请重试。");
  } finally {
    if (current === revision) rendering.value = false;
  }
}

function show() {
  if (props.disabled || total.value === 0) return;
  const filter = props.career?.filter;
  from.value = filter?.from == null ? "" : localDay(filter.from);
  to.value = filter?.to == null ? "" : localDay(filter.to - 1);
  preview();
  dialog.value?.showModal();
}

async function save() {
  if (working.value || rendering.value || (!props.scope && !description.value) || !dialog.value?.open || props.scope?.total === 0) return;
  if (props.scope) previewTotal.value = props.scope.total;
  const current = ++revision;
  working.value = true;
  error.value = "";
  result.value = undefined;
  try {
    const content = props.scope ? await exportCsv(props.scope, commands) : canvas.value!.toDataURL("image/png");
    if (current !== revision || !dialog.value?.open) return;
    // CSV 等待 IPC 时最后一条记录可能刚移出筛选范围；图片始终保存已预览的画布。
    if (props.scope && props.scope.total !== previewTotal.value) return;
    const saved = await saveLocal(props.scope ? "csv" : props.career ? "career" : "match", content);
    if (current === revision) result.value = saved;
  } catch (e) {
    if (current === revision) {
      error.value = e instanceof MessageError ? e.message : tr("导出失败，请重试或更换保存位置。");
    }
  } finally {
    if (current === revision) working.value = false;
  }
}
</script>

<template>
  <button v-if="total !== 0" class="export-action" type="button" :class="{ csv: scope }" :title="title" :aria-label="title"
    :disabled="disabled" aria-haspopup="dialog" @click="show">
    <svg v-if="scope" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" aria-hidden="true">
      <path d="M8 1v9m-4-4 4 4 4-4M2 10v4h12v-4"/>
    </svg>
    {{ scope ? "CSV" : tr("分享") }}
  </button>
  <dialog ref="dialog" :aria-label="title" :class="{ image: !scope }" @cancel.prevent="close">
    <header class="row">
      <strong>{{ title }}</strong>
      <span v-if="!scope" class="hint">{{ tr("匿名预览 · 仅保存到本机") }}</span>
    </header>
    <template v-if="scope">
      <p role="status">{{ scope.total ? tr("导出全部筛选结果，共 {0} 场。", scope.total) : tr("没有找到符合条件的对局。") }}</p>
      <p class="hint">{{ tr("包含对局 ID 和比赛数据，已省略玩家身份、标签与手记。") }}</p>
    </template>
    <template v-else>
      <div v-if="career" class="dates">
        <label>{{ tr("开始日期") }} <input v-model="from" :disabled="working" type="date" @input="preview" /></label>
        <label>{{ tr("结束日期") }} <input v-model="to" :disabled="working" type="date" @input="preview" /></label>
        <button type="button" :disabled="working" @click="from = to = ''; preview()">{{ tr("全部时间") }}</button>
      </div>
      <div class="preview">
        <canvas ref="canvas" width="1200" height="720" role="img"
          :aria-busy="rendering" :aria-label="description" :class="{ rendering: !description }" />
        <span v-if="error && !description" class="hint" role="alert">{{ error }}</span>
      </div>
    </template>
    <div v-if="previewTotal !== total && !working" class="row hint" role="status">
      {{ scope ? tr("筛选结果已更新，请核对场次。") : tr("场次已变化，保存时仍以预览图为准。") }}
      <button v-if="!scope" type="button" @click="preview">{{ tr("更新预览") }}</button>
    </div>
    <footer class="row">
      <span v-if="error && (scope || description)" class="error" role="alert">{{ error }}</span>
      <span v-else role="status" :class="result && result !== 'cancelled' ? 'ok' : 'hint'">
        {{ working ? tr("正在保存…") : result === "saved" ? tr("已保存") : result === "download" ? tr("已交给浏览器下载。")
          : result === "cancelled" ? tr("未选择保存位置") : "" }}
      </span>
      <button type="button" @click="close">{{ tr("关闭") }}</button>
      <button v-if="!scope && !description && !rendering" type="button" @click="preview">{{ tr("重试") }}</button>
      <button v-else class="primary" type="button" :disabled="working || rendering || scope?.total === 0" @click="save">
        {{ scope ? tr("保存 CSV") : tr("保存 PNG") }}
      </button>
    </footer>
  </dialog>
</template>

<style scoped>
.export-action { display: inline-flex; align-items: center; gap: .25em; padding-inline: .55em; white-space: nowrap; }
.export-action svg { width: 1em; height: 1em; }
.csv { padding: .15em .35em; font-size: .9em; }
dialog {
  padding: 1em 1.2em; width: min(32em, 94vw); max-height: 94vh; white-space: normal;
  font-size: calc(14px * var(--bax-font-scale));
  border: 1px solid var(--bax-border); border-radius: var(--bax-radius);
  background: var(--bax-surface); color: var(--bax-fg);
}
dialog.image { width: min(94vw, 140vh, 840px); }
dialog::backdrop { background: #080c12bf; }
header { justify-content: space-between; margin-bottom: .8em; }
.dates { display: flex; flex-wrap: wrap; gap: .8em; margin-bottom: .7em; align-items: center; }
.dates label { display: flex; gap: .4em; align-items: center; }
.preview { display: grid; background: var(--bax-surface-2); }
.preview > * { grid-area: 1 / 1; min-width: 0; }
.preview .hint { place-self: center; padding: 1em; text-align: center; }
.rendering { visibility: hidden; }
canvas { display: block; width: 100%; max-height: calc(90vh - 12em); object-fit: contain; }
p { margin: .5em 0; }
footer { margin-top: 1em; justify-content: flex-end; }
footer span { flex: 1 1 8em; overflow-wrap: anywhere; }
dialog :focus-visible, .export-action:focus-visible { outline: 2px solid var(--bax-accent-text); outline-offset: 1px; }
</style>
