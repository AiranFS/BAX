<script setup lang="ts">
import { locale, tr } from "../i18n/vue";
import { computed, defineAsyncComponent, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";

import type { StudyPage } from "../shared/bindings/StudyPage";
import type { StudyRow } from "../shared/bindings/StudyRow";
import { archivedReplay, commands, errorText, useSnapshot } from "../shared/engine";
import { mapLabel, mmss, phaseNames } from "../shared/format";
import MatchTag from "../shared/MatchTag.vue";
import HistoryLogToolbar from "./HistoryLogToolbar.vue";
import { useHistoryReplayStatus } from "./useHistoryReplayStatus";
import {
  clearHistoryPlayer, directMatch, historyComparison, historyFilter, historyLimit, historyPageSize as PAGE, historyPlayer,
  historyExpanded as expanded, historyQuery as query, historyScroll, openStudyHistory, selectMatch, selectedMatch,
} from "./navigation";
import { activeFilters, lookupId } from "./study/filters";
import { journalChanged } from "./study/journal";
import { describeFilters } from "./study/labels";
import JournalControls from "./study/JournalControls.vue";
import StudyFilters from "./study/StudyFilters.vue";
import StudyExport from "./study/StudyExport.vue";
import CompareMatches from "./study/CompareMatches.vue";
import StudySummary from "./study/StudySummary.vue";

// 战后分析带着图表库，打开这一页时才加载
const ReportView = defineAsyncComponent(() => import("./ReportView.vue"));

const snapshot = useSnapshot();
const { available: replayIds, directive: vReplayStatus } = useHistoryReplayStatus();
const filters = ref<InstanceType<typeof StudyFilters>>();
const results = ref<HTMLElement>();
const page = shallowRef<StudyPage | null>(null);
const rows = computed(() => page.value?.rows ?? []);
const exhausted = computed(() => rows.value.length >= (page.value?.total ?? 0));
const criteria = computed(() => describeFilters(historyFilter.value));
const filtered = computed(() => Object.keys(activeFilters(historyFilter.value)).length > 0);
const failure = ref<string | null>(null);
const loading = ref(false);
let timer: number | undefined;
let sequence = 0, requestedRows = PAGE;

const fetching = ref(false), lookupError = ref("");
let lookupSequence = 0;
const numericId = computed(() => lookupId(historyFilter.value));
const openedId = computed(() => directMatch.value && selectedMatch.value === numericId.value ? selectedMatch.value : null);
async function lookup() {
  const id = numericId.value;
  if (id == null || fetching.value) return;
  const ticket = ++lookupSequence;
  if (loading.value) await load();
  if (ticket !== lookupSequence || loading.value || failure.value || rows.value.length || openedId.value === id) return;
  fetching.value = true; lookupError.value = "";
  try {
    await commands.lookupMatchReport(id);
    if (ticket === lookupSequence) selectMatch(id, true);
  } catch (error) {
    if (ticket === lookupSequence) lookupError.value = errorText(error);
  } finally { if (ticket === lookupSequence) fetching.value = false; }
}

function restoreScroll() {
  if (results.value) results.value.scrollTop = historyScroll.value;
}
function rememberScroll() {
  if (results.value && !loading.value) historyScroll.value = results.value.scrollTop;
}
function choose(id: number) {
  rememberScroll();
  selectMatch(id);
  expanded.value = false;
  const main = results.value?.closest("main");
  if (main) main.scrollTop = 0;
}

async function load(more = false) {
  if (more && (loading.value || exhausted.value)) return;
  window.clearTimeout(timer);
  if (more) historyLimit.value = rows.value.length + PAGE;
  requestedRows = historyLimit.value;
  const request = ++sequence;
  loading.value = true;
  const filter = activeFilters(historyFilter.value);
  try {
    // 回退和归档刷新时重新读取整个已展开范围。分页上限与汇总均以后端为准。
    const next = more ? [...rows.value] : [];
    let result: StudyPage;
    do {
      const limit = Math.min(500, requestedRows - next.length);
      result = await commands.studyPage(filter, limit, next.length);
      if (request !== sequence) return;
      next.push(...result.rows);
      if (result.rows.length < limit || next.length >= result.total) break;
    } while (next.length < requestedRows);
    page.value = { ...result, rows: next };
    failure.value = null;
    if (selectedMatch.value == null) selectedMatch.value = firstMatch();
    void nextTick(restoreScroll);
  } catch (error) {
    if (request === sequence) failure.value = errorText(error);
  } finally {
    if (request === sequence) loading.value = false;
  }
}

onMounted(() => void load());
watch([historyFilter, historyLimit], ([filter, limit], [previous]) => {
  if (filter === previous && limit === requestedRows) return;
  ++lookupSequence; fetching.value = false; lookupError.value = "";
  ++sequence;
  if (filter !== previous) {
    page.value = null;
    confirmed.value = null;
  }
  failure.value = null;
  loading.value = true;
  window.clearTimeout(timer);
  if (filter.query !== previous.query) timer = window.setTimeout(() => void load(), 200);
  else void load();
});
watch(historyScroll, restoreScroll, { flush: "post" });
onBeforeUnmount(() => { ++lookupSequence; ++sequence; window.clearTimeout(timer); });
// 与用户主动筛选共用请求序号，防止旧页或旧汇总后来居上。
watch(
  [() => snapshot.value?.archive.seq, () => snapshot.value?.current?.matchId, () => snapshot.value?.current?.phase,
    () => snapshot.value?.selfId, () => journalChanged.value],
  ([, , , account], [, , , previous]) => {
    if (account !== previous && historyFilter.value.accountId == null) {
      page.value = null;
      confirmed.value = null;
      historyComparison.value = null;
      ++lookupSequence;
      fetching.value = false;
      lookupError.value = "";
    }
    void load();
  },
);
watch(archivedReplay, () => { if (historyFilter.value.hasReplay != null) void load(); });

const selectedRow = computed(() => rows.value.find(r => r.matchId === selectedMatch.value) ?? null);
// 较早的选中比赛可能尚未翻到。保留同一筛选内上次确认的视角，避免刷新时卸载战报。
const confirmed = shallowRef<StudyRow | null>(null);
const resolving = ref(false);
const reportRow = computed(() => selectedRow.value ?? (confirmed.value?.matchId === selectedMatch.value ? confirmed.value : null));
// 只有独立查号、当前比赛和外部深链允许直接打开未索引的比赛。
const reportId = computed(() => reportRow.value?.matchId ?? (directMatch.value ? selectedMatch.value : null));
function firstMatch() {
  return rows.value.find(row => row.report.state === "ready")?.matchId ?? rows.value[0]?.matchId ?? null;
}
watch([page, selectedMatch, directMatch], async ([loaded, id], _, cleanup) => {
  resolving.value = false;
  if (!loaded || id == null || selectedRow.value) {
    confirmed.value = selectedRow.value;
    return;
  }
  const { filter } = loaded;
  if (confirmed.value?.matchId !== id || (filter.accountId != null && confirmed.value.selfId !== filter.accountId)) {
    confirmed.value = null;
  }
  if (loaded.total > loaded.rows.length && (filter.matchId == null || filter.matchId === id)) {
    // 精确编号与原搜索词取交集。通用 query 还会匹配玩家、地图等，不能替代编号。
    let valid = true;
    cleanup(() => { valid = false; });
    resolving.value = true;
    try {
      const found = await commands.studyPage({ ...filter, matchId: id }, 1, 0);
      if (!valid) return;
      const exact = found.rows[0];
      if (exact?.matchId === id) {
        confirmed.value = exact;
        return;
      }
    } catch (error) {
      if (valid) failure.value = errorText(error);
      return;
    } finally {
      if (valid) resolving.value = false;
    }
  }
  confirmed.value = null;
  if (!directMatch.value) selectedMatch.value = firstMatch();
});

const dateFormat = computed(() => new Intl.DateTimeFormat(locale.value, {
  hour12: false, month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit",
}));
function date(at: number): string {
  return dateFormat.value.format(at);
}

// 列表中使用简短状态；完整说明放进 title。
function hasReplay(row: StudyRow): boolean {
  return row.report.state !== "cancelled" && (historyFilter.value.hasReplay ?? replayIds.value.has(row.matchId));
}

function reportText(row: StudyRow): string {
  if (hasReplay(row)) return tr("有回放");
  switch (row.report.state) {
    case "cancelled":
      return tr("取消");
    case "ready":
      return tr("有战报");
    case "pending":
      return tr("等战报");
    case "gaveUp":
      return tr("没有战报");
    case "none":
      return row.phase === "ended" ? "" : phaseNames[row.phase];
  }
}

function reportTitle(row: StudyRow): string | undefined {
  return row.report.state === "cancelled" ? tr("准备阶段取消，不获取战报") : undefined;
}
</script>

<template>
  <div class="layout">
    <section class="card list">
      <div class="search-tools">
        <div class="search-box">
          <input v-model="query" type="search" :aria-label="tr('查询对局')" :title="tr('地图、玩家名、玩家或对局 ID')" :placeholder="tr('地图、玩家或 ID')" @keydown.enter.prevent="!$event.isComposing && lookup()" />
          <button class="filter-button" type="button" :class="{ active: criteria.length }" @click="filters?.show()">
            <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" aria-hidden="true">
              <path d="M1 5h3m3 0h8M1 11h8m3 0h3"/><circle cx="5.5" cy="5" r="1.7"/><circle cx="10.5" cy="11" r="1.7"/>
            </svg>{{ tr("筛选") }}
          </button>
        </div>
        <div v-if="historyPlayer || criteria.length" class="applied">
          <button v-if="historyPlayer" type="button" class="scope" :title="tr('取消玩家筛选：{0}', historyPlayer.name)"
            :aria-label="tr('取消玩家筛选：{0}', historyPlayer.name)" @click="clearHistoryPlayer">{{ tr("同场 · {0}", historyPlayer.name) }} ×</button>
          <button v-if="criteria.length" type="button" class="criteria" :title="criteria.join(' · ')" @click="filters?.show()">{{ criteria.join(" · ") }}</button>
          <button v-if="criteria.length" type="button" class="clear" @click="openStudyHistory({})">{{ tr("清空") }}</button>
        </div>
      </div>
      <StudyFilters ref="filters" :filter="historyFilter" :facets="page?.facets" @apply="openStudyHistory" />
      <div v-if="page" class="summary">
        <StudySummary :totals="page.totals" />
        <StudyExport :scope="page" :disabled="loading || !!failure" />
        <button v-if="rows.length" class="toggle-list" type="button" :aria-expanded="expanded" aria-controls="history-rows"
          @click="expanded = !expanded">{{ expanded ? tr("收起比赛") : tr("选择比赛") }}</button>
      </div>
      <div v-if="failure" role="alert" class="row error">{{ failure }}<button type="button" @click="load()">{{ tr("重试") }}</button></div>
      <div v-if="rows.length" id="history-rows" ref="results" class="results" :class="{ expanded }" @scroll="rememberScroll">
        <ul :aria-label="tr('比赛记录')">
          <li v-for="row in rows" :key="row.matchId">
            <button type="button" class="match-entry" :aria-current="row.matchId === selectedMatch ? 'true' : undefined"
              @click="choose(row.matchId)">
              <span class="row-top">
                <MatchTag v-if="row.selfTeam === 'spectators'" kind="spectator" />
                <MatchTag v-else :kind="row.outcome" />
                <svg v-if="row.journal.favorite" class="favorite" viewBox="0 0 24 24" fill="currentColor" role="img" :aria-label="tr('已收藏')">
                  <path d="m12 3 2.8 5.7 6.3.9-4.5 4.4 1.1 6.2-5.7-3-5.7 3 1.1-6.2-4.5-4.4 6.3-.9Z"/>
                </svg>
                <span class="map" :title="row.map ? mapLabel(row.map) : undefined">{{ row.map ? mapLabel(row.map) : tr("地图未知") }}</span>
                <span v-if="!row.hasLocalLog" class="remote hint" :title="tr('仅远端战报')">{{ tr("远端") }}</span>
                <span class="when num">{{ row.at == null ? tr("时间未知") : date(row.at) }}</span>
              </span>
              <span class="row-sub hint">
                <span class="num">ID {{ row.matchId }}</span>
                <span v-if="row.durationMs != null" class="num">{{ mmss(row.durationMs) }}</span>
                <span class="players" :title="tr('{0} 人', row.players)">
                  <span class="players-full">{{ tr("{0} 人", row.players) }}</span>
                  <span class="players-compact" aria-hidden="true">
                    <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" aria-hidden="true">
                      <circle cx="8" cy="4.6" r="2.4" /><path d="M3 13.5v-1a5 5 0 0 1 10 0v1" />
                    </svg>{{ row.players }}
                  </span>
                </span>
                <span v-replay-status="row.report.state === 'cancelled' || historyFilter.hasReplay != null ? null : row.matchId"
                  class="state" :class="hasReplay(row) ? 'ready' : row.report.state"
                  :title="reportTitle(row) ?? reportText(row)">{{ reportText(row) }}</span>
              </span>
            </button>
          </li>
        </ul>
        <button v-if="rows.length && !exhausted" class="more" :disabled="loading" @click="load(true)">{{ tr("更多") }}</button>
      </div>
      <p v-if="loading" class="hint" role="status">{{ tr("正在查询…") }}</p>
      <div v-else-if="!rows.length && !failure && numericId">
        <p v-if="openedId" class="hint" role="status">{{ tr("已打开对局 #{0}", openedId) }}</p>
        <template v-else>
          <p class="hint" role="status">{{ fetching ? tr("正在读取战报…") : tr("本机未找到此对局。") }}</p>
          <button :disabled="fetching" @click="lookup">{{ tr("按 ID 读取战报 #{0}", numericId) }}</button>
          <p v-if="lookupError" class="error" role="alert">{{ lookupError }}</p>
        </template>
      </div>
      <div v-else-if="!rows.length && !failure && filtered">
        <p class="hint" role="status">{{ tr("没有找到符合条件的对局。") }}</p>
        <button type="button" @click="openStudyHistory({})">{{ tr("清除筛选") }}</button>
      </div>
      <p v-else-if="!rows.length && !failure" class="hint">{{ tr("还没有比赛记录。展开「日志」可导入历史比赛。") }}</p>
    </section>
    <ReportView v-if="reportId != null" :id="reportId" :row="reportRow" @requested="load()">
      <template #actions="{ radar, strength }">
        <JournalControls :key="reportId" :id="reportId" :row="reportRow" />
        <CompareMatches :row="reportRow" :radar="radar ?? undefined" :strength="strength" :disabled="loading || resolving || !!failure" />
      </template>
    </ReportView>
    <section v-else class="card empty">
      <div class="row"><h2>{{ tr("战报") }}</h2><HistoryLogToolbar :match-id="null" /></div>
      <p v-if="loading || resolving" class="hint" role="status">{{ tr("正在查询…") }}</p>
      <button v-if="historyComparison" type="button" @click="historyComparison = null">{{ tr("清空对比") }}</button>
      <p v-else-if="!loading && !resolving && !filtered" class="hint">{{ tr("请选择一场比赛。") }}</p>
    </section>
  </div>
</template>

<style scoped>
.layout {
  display: grid;
  grid-template-columns: calc(296px * var(--bax-font-scale)) minmax(0, 1fr);
  gap: calc(16px * var(--bax-density));
  align-items: start;
}

.list {
  container: history-list / inline-size;
  position: sticky;
  top: 0;
  display: flex;
  flex-direction: column;
  gap: calc(8px * var(--bax-density));
  max-height: calc(100vh - 40px * var(--bax-density));
  padding: calc(10px * var(--bax-density));
  overflow-y: auto;
  min-width: 0;
}
@container workspace style(--bax-masthead: grid) or style(--bax-masthead: flex) {
  .list { max-height: calc(100vh - var(--mast-height) - 34px * var(--bax-density)); }
}
.search-tools { display: grid; grid-template-columns: minmax(0, 1fr); gap: 6px; }
.search-box { display: flex; gap: 6px; }
.search-box input { flex: 1; width: 0; }
.search-box input::placeholder { color: var(--bax-muted); }
.search-box input:focus-visible { outline: 2px solid var(--bax-accent); outline-offset: 1px; }
.filter-button, .toggle-list { padding-inline: .48em; white-space: nowrap; }
.filter-button { display: inline-flex; align-items: center; gap: .28em; }
.filter-button svg, .favorite { width: 1em; height: 1em; flex-shrink: 0; }
.filter-button.active, .scope, .favorite { color: var(--bax-accent-text); }
.filter-button.active { border-color: var(--bax-accent); }
.applied, .summary { display: flex; align-items: center; gap: 4px; }
.applied { flex-wrap: wrap; font-size: calc(12px * var(--bax-font-scale)); }
.applied button { padding: 2px 5px; max-width: 100%; white-space: nowrap; text-overflow: ellipsis; overflow: hidden; }
.criteria { flex: 1 1 5em; min-width: 0; text-align: left; }
.scope { min-width: 0; }
.clear { color: var(--bax-muted); background: transparent; border-color: transparent; }
.summary { justify-content: space-between; gap: 8px; align-items: baseline; }
.toggle-list { display: none; }
.results { overflow-y: auto; overscroll-behavior: contain; min-height: 4em; border-top: 1px solid var(--bax-border); padding-top: 4px; }
.error { overflow-wrap: anywhere; }
.list p { margin: .3em 0; }
ul { list-style: none; margin: 0; padding: 0; }

.match-entry {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  row-gap: calc(2px * var(--bax-density));
  width: 100%;
  text-align: left;
  color: inherit;
  font: inherit;
  background: transparent;
  border: 0;
  padding: calc(5px * var(--bax-density)) .45em;
  border-radius: var(--bax-radius-sm);
  cursor: pointer;
}

.match-entry:hover {
  background: var(--bax-surface-2);
}

.match-entry[aria-current="true"] {
  background: var(--bax-selected-bg);
  box-shadow: inset 2px 0 0 var(--bax-selected-edge);
}

.match-entry:focus-visible {
  outline: 2px solid var(--bax-accent);
  outline-offset: -2px;
}

/* 每张卡片两行，字号和密度决定行高；回放状态异步更新也不挤出第三行。 */
.row-top {
  display: flex;
  align-items: center;
  gap: 6px;
}

.map {
  flex: 1 1 auto;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.remote { flex-shrink: 0; }
.when {
  flex-shrink: 0;
  margin-left: auto;
  font-size: calc(12px * var(--bax-font-scale));
  color: var(--bax-muted);
  white-space: nowrap;
}

.row-sub {
  display: flex;
  align-items: center;
  gap: .5em;
  white-space: nowrap;
}

.row-sub > :not(.state) {
  flex-shrink: 0;
}

.state {
  margin-inline-start: auto;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}

.players-compact { display: none; }
/* 窄栏把人数单位压成图标；辅助技术仍读出完整的本地化人数。 */
@container history-list (max-width: 19em) {
  .players { position: relative; }
  .players-full { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
  .players-compact { display: inline-flex; align-items: center; gap: .2em; vertical-align: top; }
  .players-compact svg { width: 1em; height: 1em; }
}

.match-entry, .criteria, .scope { overflow-wrap: anywhere; }
.state.ready {
  color: var(--bax-fg);
}

.state.pending {
  color: var(--bax-warn);
}

.more {
  width: 100%;
  margin-top: 8px;
}

.empty {
  min-height: 80px;
}

@media (max-width: 1180px) {
  .layout { grid-template-columns: calc(265px * var(--bax-font-scale)) minmax(0, 1fr); }
  .layout:where(:lang(en)) { grid-template-columns: calc(284px * var(--bax-font-scale)) minmax(0, 1fr); }
}

@container workspace (max-width: 50em) {
  .layout { grid-template-columns: minmax(0, 1fr); gap: 10px; }
  .list { position: static; max-height: none; }
  .results { max-height: min(46vh, 22em); }
  .results:not(.expanded) { display: none; }
  .toggle-list { display: block; padding-block: .2em; font-size: .9em; }
}
</style>
