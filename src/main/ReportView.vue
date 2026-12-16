<script setup lang="ts">
import { nativeText } from "../i18n/feedback";
import { locale, tr } from "../i18n/vue";
import { unitName } from "./unit-labels";
// 一场比赛的战后分析。数据在 Rust 里统计好（bax-core::report），这里只负责画。
import type { EChartsCoreOption } from "echarts/core";
import { computed, ref, useId, watch } from "vue";

import type { StudyRow } from "../shared/bindings/StudyRow";
import type { MatchReportView } from "../shared/bindings/MatchReportView";
import PerformanceOverview from "./career/PerformanceOverview.vue";
import type { RadarValues } from "./career/performance";
import { careerFilter } from "./career/model";
import { matchPerformance, matchRadar } from "./report/performance";
import MatchTeamOverview from "./MatchTeamOverview.vue";
import PlayerClassBars, { type ClassBarRow } from "./PlayerClassBars.vue";
import type { PlayerReport } from "../shared/bindings/PlayerReport";
import type { Team } from "../shared/bindings/Team";
import { archivedReplay, commands, errorText, useSnapshot } from "../shared/engine";
import { colors, axisCommon, tooltipCommon, escapeChartText, useReportPalette } from "./report-chart";
import { reportChanged } from "../shared/report-refresh";
import { reportPalette } from "../shared/report-player-colors";
import {
  count,
  mapLabel,
  mmss,
  rating,
  ratio,
  teamNames,
  unitClassNames,
} from "../shared/format";
import EChart from "./EChart.vue";
import HistoryLogToolbar from "./HistoryLogToolbar.vue";
import MatchTag from "../shared/MatchTag.vue";
import SupplyAnalysis from "./SupplyAnalysis.vue";
import SortieExplorer from "./SortieExplorer.vue";
import { openPlayer, openReplay, reportReturn } from "./navigation";
import { curveSecond, leadIn, teamCurve, validTime } from "./review";
import ReviewTime from "./ReviewTime.vue";
import ReviewIntervals from "./ReviewIntervals.vue";
import ReplayNotes from "./ReplayNotes.vue";
import PlayerRatingBadge from "../shared/PlayerRatingBadge.vue";
import { usePlayerRatings } from "../shared/usePlayerRatings";
import UnitPreferenceBadge from "../shared/UnitPreferenceBadge.vue";
import { usePlayerValues } from "../shared/usePlayerValues";
import { shown } from "../shared/player-display";
import { matchModeNames } from "../shared/match-presentation";
import ReplayUnitList from "./ReplayUnitList.vue";
import { replayPlayerName, useMatchReplay } from "./useMatchReplay";

const report = ref<HTMLElement>();
const explorer = ref<InstanceType<typeof SortieExplorer>>();
const notes = ref<InstanceType<typeof ReplayNotes>>();
const restored = reportReturn?.value;
let pendingReturn = restored;
const showProfiles = ref(restored?.profiles ?? false);
const reviewWindow = ref<[number, number] | null>(restored?.reviewWindow ?? null);
const extraDetails = ref(new Set(restored?.details));
const props = defineProps<{ id: number; perspectiveId?: number; previewMap?: string | null; row?: StudyRow | null }>();
const emit = defineEmits<{ requested: [] }>();

const snapshot = useSnapshot();
const view = ref<MatchReportView | null>(null);
const preferences = usePlayerValues(() => shown(snapshot.value, "history", "unitPreference")
  ? view.value?.analysis?.players.map(p => p.id) ?? [] : [], commands.unitPreferences);
const playerRatings = usePlayerRatings("history", () => view.value?.analysis?.players.map(p => p.id) ?? []);
const loading = ref(false);
const failure = ref<string | null>(null);
const expanded = ref<number | null>(restored?.expanded ?? null);
const requesting = ref(false);
const selectedRange = ref<[number, number] | null>(null);

const isCancelled = () => props.row?.report.state === "cancelled";
const { replay, available: replayAvailable, destructions, listLoading, listError, loadDestructions, busy: replayBusy, error: replayError, reveal: revealReplay, download: downloadReplay, byPlayer: replayPlayers, targets } =
  useMatchReplay(() => isCancelled() ? null : props.id);
const replayPrefix = useId();
const replayExpanded = ref(new Set<number>(restored?.players));
watch([() => props.id, isCancelled], () => {
  replayExpanded.value.clear();
}, { flush: "sync" });
function toggleReplayPlayer(id: number) {
  if (!destructions.value) return;
  if (replayExpanded.value.has(id)) replayExpanded.value.delete(id);
  else replayExpanded.value.add(id);
}

let loadRevision = 0, requestRevision = 0;
async function load(refreshDestructions = true) {
  const revision = ++loadRevision;
  if (isCancelled()) { view.value = null; failure.value = null; loading.value = false; return; }
  const id = props.id;
  if (refreshDestructions) void loadDestructions();
  loading.value = true;
  failure.value = null;
  try {
    const result = await commands.matchReport(id);
    if (revision === loadRevision && props.id === id && !isCancelled()) view.value = result;
  } catch (error) {
    if (revision === loadRevision) failure.value = errorText(error);
  } finally {
    if (revision === loadRevision) loading.value = false;
  }
}

watch(
  [
    () => props.id,
    () => props.row?.report.state,
    () => snapshot.value?.archive.reportSeq ?? 0,
    () => snapshot.value?.archive.contextSeq ?? 0,
  ],
  ([id, state, , context], [oldId, oldState, oldSeq, oldContext]) => {
    // 重返比赛记录时，左侧列表晚于选中 ID 到达；补齐列表元数据无需重新解码回放。
    if (oldId !== id || (state === "cancelled") !== (oldState === "cancelled")) {
      ++requestRevision;
      requesting.value = false;
      view.value = null;
      if (oldId != null) {
        pendingReturn = null;
        expanded.value = null;
        showProfiles.value = false;
        reviewWindow.value = null;
        extraDetails.value.clear();
      }
      selectedRange.value = null;
      void load();
    } else if (reportChanged(snapshot.value?.archive, oldSeq ?? 0, id)
        || (state === "ready" && oldState !== state && !view.value && !loading.value)) {
      void load();
    } else if (context !== oldContext) {
      void load(false);
    }
  },
  { immediate: true },
);
watch(destructions, list => {
  if (list && "updatedUnitValues" in list && list.updatedUnitValues && list.matchId === props.id) void load(false);
});
// 刚导入或下载的本场录像会改变存续时间和摧毁明细。
watch(archivedReplay, (file) => {
  if (file?.matchId === props.id) void load();
});

async function requestNow() {
  if (isCancelled() || requesting.value) return;
  const request = ++requestRevision;
  requesting.value = true;
  failure.value = null;
  try {
    await commands.fetchReport(props.id);
    if (request === requestRevision) emit("requested");
  } catch (error) {
    if (request === requestRevision) failure.value = errorText(error);
  } finally {
    if (request === requestRevision) requesting.value = false;
  }
}

// ------------------------------------------------------------ 队伍与颜色

// 历史行已按所选账号还原归档视角；玩家档案预览则以指定观察者为准。
const reportMap = computed(() => props.previewMap ?? props.row?.map ?? view.value?.map ?? null);
const localId = computed(() => props.row ? props.row.selfId : view.value?.selfId ?? snapshot.value?.selfId ?? null);
function teamOf(id: number | null) {
  return view.value?.analysis?.players.find(p => p.id === id)?.team ?? null;
}
const selfTeam = computed(() => props.perspectiveId != null
  ? teamOf(props.perspectiveId)
  : props.row?.selfTeam ?? teamOf(localId.value) ?? view.value?.selfTeam ?? null);

/** 本方在前。 */
const teamOrder = computed<Team[]>(() => (selfTeam.value === "bravo" ? ["bravo", "alpha"] : ["alpha", "bravo"]));

function teamLabel(team: Team): string {
  const mine = selfTeam.value;
  if (props.perspectiveId != null && (mine === "alpha" || mine === "bravo")) return team === mine ? tr("玩家所在队（{0}）", teamNames[team]) : tr("对手（{0}）", teamNames[team]);
  if (mine === "alpha" || mine === "bravo") return team === mine ? tr("本方（{0}）", teamNames[team]) : tr("对方（{0}）", teamNames[team]);
  return teamNames[team];
}

const { palette, customEnabled } = useReportPalette();
function teamColor(team: Team | null): string {
  if (team !== "alpha" && team !== "bravo") return colors.value.muted;
  const mine = selfTeam.value;
  if (customEnabled.value && (mine === "alpha" || mine === "bravo")) return team === mine ? colors.value.friend : colors.value.foe;
  return colors.value[team];
}

const players = computed<PlayerReport[]>(() => {
  const v = view.value;
  if (!v?.analysis) return [];
  const order = teamOrder.value;
  return v.analysis.players.map(p => ({ ...p, units: p.units.map(u => ({ ...u, unitName: unitName(u.unitName) })) })).sort(
    (a, b) => order.indexOf(a.team ?? "spectators") - order.indexOf(b.team ?? "spectators"),
  );
});

// 仅切换个人表现；归档账号、团队配色和回放观察者保持原视角。
const focusId = ref<number | null>(null);
const participants = computed(() => view.value?.analysis?.players.filter(p => p.team === "alpha" || p.team === "bravo") ?? []);
const personalId = computed(() => props.row?.matchId === props.id ? props.row.selfId : null);
const personalPlayer = computed(() => participants.value.find(p => p.id === personalId.value));
const personalRadar = computed(() => personalPlayer.value
  ? matchRadar(personalPlayer.value, view.value?.analysis?.durationSecs ?? null) : null);
watch([() => props.id, personalId, () => props.perspectiveId], () => { focusId.value = null; });
const focusPlayer = computed(() => participants.value.find(p => p.id === focusId.value)
  ?? participants.value.find(p => p.id === (props.perspectiveId ?? localId.value)));
const performance = computed(() => focusPlayer.value && view.value ? matchPerformance(focusPlayer.value, view.value) : null);

const historyRadar = ref<RadarValues | null>(null);
const baseline = computed(() => focusPlayer.value?.id === personalId.value ? historyRadar.value : null);
watch([personalId, () => snapshot.value?.archive.reportSeq, isCancelled], async ([accountId], _, onCleanup) => {
  historyRadar.value = null;
  if (accountId == null || isCancelled()) return;
  let current = true;
  onCleanup(() => { current = false; });
  try {
    const summary = await commands.careerSummary(careerFilter(accountId, 30));
    if (current && summary.filter.accountId === accountId && (summary.radar.games || summary.radar.preferenceGames)) {
      historyRadar.value = summary.radar;
    }
  } catch {
    // 本场表现独立于可选的历史对照。
  }
}, { immediate: true });

const scoreboard = computed(() => players.value
  .map(p => ({ ...p, delta: eloDelta(p) }))
  .sort((a, b) => (b.destructionScore ?? -1) - (a.destructionScore ?? -1)));

const replayPalette = computed(() => reportPalette(players.value, localId.value,
  props.row?.selfTeam ?? teamOf(localId.value) ?? selfTeam.value, customEnabled.value ? palette.value : null, { alpha: teamColor("alpha"), bravo: teamColor("bravo") }));
const playerColors = computed(() => replayPalette.value.stylesFor(players.value));
const replayObserver = computed(() => props.perspectiveId ?? localId.value);
// 档案预览的滚动容器是弹窗内容；比赛记录则随主窗口滚动。
const scroller = () => props.perspectiveId == null ? report.value?.closest("main") : report.value?.parentElement;
const unitLists = () => [...(report.value?.querySelectorAll<HTMLElement>(".replay-units") ?? [])];
const table = () => report.value?.querySelector<HTMLElement>(".table-scroll");
watch([loading, listLoading, replayBusy], () => {
  if (!pendingReturn || loading.value || listLoading.value || replayBusy.value) return;
  const container = scroller(), state = pendingReturn;
  if (container) container.scrollTop = state.scroll;
  unitLists().forEach((list, i) => { list.scrollTop = state.unitScroll[i] ?? 0; });
  const playersTable = table();
  if (playersTable) playersTable.scrollLeft = state.tableLeft;
  pendingReturn = null;
}, { flush: "post" });
function playReplay(atSeconds?: number) {
  openReplay({ id: props.id, atSeconds, map: reportMap.value, observer: replayObserver.value, selfId: localId.value, team: selfTeam.value,
    roster: players.value.map(({ id, team }) => ({ id, team })) }, {
    scroll: scroller()?.scrollTop ?? 0, profiles: showProfiles.value, expanded: expanded.value, players: [...replayExpanded.value],
    hiddenCurves: [...hiddenCurves.value], reviewWindow: reviewWindow.value, notesOpen: notes.value?.expanded ?? false,
    details: [...extraDetails.value], explorer: explorer.value?.snapshot(),
    unitScroll: unitLists().map(list => list.scrollTop), tableLeft: table()?.scrollLeft ?? 0,
    journalOpen: !!report.value?.querySelector(".journal-actions .notes[aria-expanded=true]"),
  });
}
function reviewEvent(seconds?: number) {
  if (replayAvailable.value && validTime(seconds)) playReplay(leadIn(seconds));
}
function reviewCurve(minute: number) {
  if (view.value?.analysis) reviewEvent(curveSecond(minute, view.value.analysis));
}
function toggleExtra(id: number | null, event: Event) {
  if ((event.target as HTMLDetailsElement).open) extraDetails.value.add(id);
  else extraDetails.value.delete(id);
}
function playerColor(id: number): string {
  return playerColors.value.get(id)?.color ?? colors.value.muted;
}

const extraReplayPlayers = computed(() => {
  const displayed = new Set(players.value.filter(p => p.team === "alpha" || p.team === "bravo").map(p => p.id));
  return destructions.value?.players.filter(p => p.id == null || !displayed.has(p.id)) ?? [];
});

function name(p: Pick<PlayerReport, "name" | "id">): string {
  return p.name ?? `ID ${p.id}`;
}



const result = computed(() => {
  const v = view.value;
  const mine = selfTeam.value;
  if (!v?.analysis?.winner || (mine !== "alpha" && mine !== "bravo")) return null;
  return v.analysis.winner === mine ? tr("胜") : tr("负");
});

function date(at: number | null | undefined): string {
  if (at == null) return "–";
  return new Date(at).toLocaleString(locale.value, { hour12: false, month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit" });
}

function eloDelta(p: PlayerReport): string {
  if (view.value?.mode !== "ranked" || p.oldRating == null || p.newRating == null) return "";
  const d = Math.round(p.newRating - p.oldRating);
  return d > 0 ? `+${d}` : String(d);
}

// ------------------------------------------------------------ 图表

function cumulativeValues(values: number[]): [number, number][] {
  const points: [number, number][] = [[0, 0]];
  let total = 0;
  values.forEach((value, index) => {
    total += value;
    points.push([index + 1, total]);
  });
  return points;
}

const curveKeys = computed(() => teamOrder.value.flatMap(team =>
  [{ name: tr("{0} 净出兵", teamNames[team]), team, loss: false },
    { name: tr("{0} 损失", teamNames[team]), team, loss: true }]));
const hiddenCurves = ref<string[]>(restored?.hiddenCurves ?? []);
const curves = computed(() => {
  const analysis = view.value?.analysis;
  return analysis ? teamOrder.value.map(team => teamCurve(analysis, team)) : [];
});
const canSeekCurve = computed(() => !!(replayAvailable.value && view.value?.analysis &&
  curveSecond(view.value.analysis.minutes, view.value.analysis) && curveKeys.value.some(key => !hiddenCurves.value.includes(key.name))));
function toggleCurve(key: string) {
  hiddenCurves.value = hiddenCurves.value.includes(key)
    ? hiddenCurves.value.filter(name => name !== key) : [...hiddenCurves.value, key];
}

const curveOption = computed<EChartsCoreOption | null>(() => {
  const v = view.value;
  if (!v?.analysis) return null;
  const series = curves.value.flatMap(({ team, deployed, lost }) => {
    const line = { type:"line", showSymbol:false, color:teamColor(team), emphasis:{focus:"series"} };
    return [
      { ...line, name:tr("{0} 净出兵", teamNames[team]), data:cumulativeValues(deployed), lineStyle:{width:2} },
      { ...line, name:tr("{0} 损失", teamNames[team]), data:cumulativeValues(lost), lineStyle:{width:2,type:"dashed"} },
    ];
  });
  return {
    animation:false,
    grid:{left:56,right:24,top:12,bottom:28},
    tooltip: {
      ...tooltipCommon.value,
      trigger: "axis",
      axisPointer: { type: "line", lineStyle: { color: colors.value.faint } },
      formatter: (items: { seriesName: string; value: [number, number]; color: string }[]) => {
        if (!items.length) return "";
        const head = tr("开局后第 {0} 分钟末", items[0].value[0]);
        const rows = items.map((i) => `<span style="color:${i.color}">■</span> ${escapeChartText(i.seriesName)}　${count(i.value[1])}`);
        return [head, ...rows].join("<br>");
      },
    },
    xAxis: { type: "value", min: 0, max: v.analysis.minutes, minInterval: 1, ...axisCommon.value, splitLine: { show: false }, axisLabel: { ...axisCommon.value.axisLabel, formatter: tr("{value} 分钟") } },
    yAxis: { type: "value", ...axisCommon.value },
    series: series.filter(line => !hiddenCurves.value.includes(line.name)).map((line, index) => {
      const range = reviewWindow.value?.map(minute => minute * 60) ?? selectedRange.value;
      if (index || !range) return line;
      if (range[0] === range[1]) return { ...line, markLine: { silent:true, symbol:"none", label:{show:false},
        lineStyle:{ color:colors.value.fg, width:1 }, data:[{xAxis:range[0] / 60}] } };
      return { ...line, markArea: { silent:true, itemStyle:{color:colors.value.fg, opacity:0.05},
        data:[[{xAxis:range[0] / 60}, {xAxis:range[1] / 60}]] } };
    }),
  };
});

/** 每人的兵种构成。 */
const compositionMetrics = {
  value: { get name() { return tr("出兵价值"); }, get hint() { return tr("累计每次出兵的单位价格，包含后来回收的单位。"); } },
  lossValue: { get name() { return tr("损失价值"); }, get hint() { return tr("累计已阵亡且未回收单位的价格，按原出兵玩家归属。"); } },
  destructionScore: { get name() { return tr("摧毁"); }, get hint() { return tr("按出兵者和兵种累计战报 meta 中击毁敌方单位的价值。"); } },
  count: { get name() { return tr("出兵次数"); }, get hint() { return tr("每次出兵分别计数，重复返场单独计次。"); } },
};
const compositionMetric = ref<keyof typeof compositionMetrics>("value");
const priceHint = computed(() => {
  const estimated = view.value?.analysis?.estimatedUnitCount ?? 0;
  return estimated ? tr("有 {0} 次出兵缺少实际价格，按目录基础价估算。", count(estimated)) : tr("使用回放或战报记录的逐次出兵价格。");
});
const compositionOptions = computed(() => Object.entries(compositionMetrics).map(([value, metric]) => ({ value, label: metric.name })));
const compositionRows = computed<ClassBarRow[]>(() => {
  const metric = compositionMetric.value === "value" ? "deployedScore" : compositionMetric.value;
  if (metric === "destructionScore") {
    return players.value.flatMap(p => {
      const known = p.units.reduce((n, u) => n + u.scoredDeployments.length, 0);
      if (!known) return [];
      return [{ id: p.id, name: name(p), team: p.team,
        note: known < p.sorties ? tr("已核对 {0} / {1} 次出兵。", known, p.sorties) : undefined,
        models: p.units.filter(u => u.scoredDeployments.length).map(u => ({
          id: u.unitId, name: u.unitName, kind: u.class,
          value: u.scoredDeployments.reduce((sum, s) => sum + s.destructionScore, 0),
        })) }];
    });
  }
  return players.value.map(p => ({
    id: p.id, name: name(p), team: p.team,
    models: p.units.map(u => ({ id:u.unitId, name:u.unitName, kind:u.class, value:u[metric] })),
  }));
});

function pendingText(row: StudyRow | null | undefined): string {
  const r = row?.report;
  if (!r) return tr("还没有这场比赛的战报。");
  switch (r.state) {
    case "cancelled":
      return tr("这场比赛在准备阶段取消，不获取战报。");
    case "pending":
      return tr("正在等数据源收录战报：已经试了 {0} 次，{1} 再试。", r.attempts, date(r.nextAt));
    case "gaveUp":
      return tr("试了 {0} 次都没有取到战报{1}，不再自动尝试。", r.attempts, r.lastError ? tr("（{0}）", nativeText(r.lastError)) : "");
    default:
      return tr("还没有这场比赛的战报。");
  }
}
</script>

<template>
  <section ref="report" class="card report">
    <div class="row head" :class="{ 'with-actions': $slots.actions }">
      <h2>{{ mapLabel(reportMap ?? "") || (view?.analysis?.mapId != null ? tr("地图 #{0}", view.analysis.mapId) : tr("战报")) }}</h2>
      <label v-if="participants.length" class="focus-picker">{{ tr("玩家") }}
        <select class="composition-metric" :value="focusPlayer?.id ?? ''" @change="focusId = Number(($event.target as HTMLSelectElement).value)">
          <option v-if="!focusPlayer" disabled value="">{{ tr("选择玩家") }}</option>
          <option v-for="p in participants" :key="p.id" :value="p.id">{{ name(p) }} · {{ teamNames[p.team!] }}</option>
        </select>
      </label>
      <slot name="actions" :radar="personalRadar" :strength="personalPlayer ? playerRatings[personalPlayer.id]?.strength : null"><span class="hint num">{{ tr("对局 ID {0}", id) }}</span></slot>
      <HistoryLogToolbar :match-id="id" :player-preview="perspectiveId != null" :cancelled="row?.report.state === 'cancelled'" />
    </div>
    <p v-if="failure" class="error">{{ failure }}</p>
    <template v-if="view && !view.analysis">
      <p class="hint">{{ tr("{0} · 已归档。专精识别和战报统计仅适用于多人对战。", view.mode === "unknown" ? tr("模式未确认") : matchModeNames[view.mode]) }}</p>
    </template>
    <template v-else-if="view?.analysis">
      <div class="row head">
        <span class="hint">{{ matchModeNames[view.mode] }} · {{ view.analysis.teams[0]?.players ?? 0 }} v {{ view.analysis.teams[1]?.players ?? 0 }}<template v-if="view.mode === 'custom'"> {{ tr("· 不计入玩家统计") }}</template></span>
        <MatchTag v-if="perspectiveId == null && row?.selfTeam === 'spectators'" kind="spectator" />
        <MatchTag v-else-if="view.isDraw" kind="draw" />
        <span v-else-if="result && !focusPlayer" class="result" :class="result === tr('胜') ? 'win' : 'loss'">{{ result }}</span>
        <span class="hint">
          {{ tr("{0} · 时长 {1}", date(view.analysis.startTime ?? row?.at), view.analysis.durationSecs != null ? mmss(view.analysis.durationSecs * 1000) : "–") }}
        </span>
      </div>
      <p v-if="view.spectators.length" class="hint">{{ tr("旁观者 {0} 人：", view.spectators.length) }}<template v-for="(p, i) in view.spectators" :key="p.id"><span v-if="i">{{ tr("、") }}</span><a class="name" href="#" @click.prevent="openPlayer(p.id)">{{ p.name ?? `ID ${p.id}` }}</a></template></p>
      <p v-if="view.aiPlayers.some(n => n > 0)" class="hint">{{ tr("AI：Alpha {0} · Bravo {1}；下方统计为真人玩家。", view.aiPlayers[0], view.aiPlayers[1]) }}</p>

      <PerformanceOverview v-if="focusPlayer && performance" v-bind="performance" :player-id="focusPlayer.id"
        :name="name(focusPlayer)" :strength="playerRatings[focusPlayer.id]?.strength" :baseline="baseline" />
      <div v-if="participants.length" class="row performance-heading">
        <h3>{{ tr("双方表现") }}</h3><span class="hint">{{ tr("选择玩家，查看上方的个人分析") }}</span>
      </div>
      <div class="teams">
        <div v-for="team in teamOrder" :key="team" class="team" :style="{ borderTopColor: teamColor(team) }">
          <template v-for="t in view.analysis.teams.filter((x) => x.team === team)" :key="t.team">
            <div class="row">
              <strong>{{ teamLabel(team) }}</strong>
              <span v-if="t.won != null" :class="t.won ? 'ok' : 'hint'">{{ t.won ? tr("获胜") : tr("失败") }}</span>
              <span class="hint">{{ tr("{0} 人 · 均分 {1}", t.players, rating(t.avgRating)) }}</span>
              <span class="points num">{{ t.points == null ? "–" : count(t.points) + tr(" 分") }}</span>
            </div>
            <dl class="figures">
              <div><dt>{{ tr("出兵价值") }}</dt><dd class="num">{{ tr("{0} 分", count(t.deployedValue)) }}</dd></div>
              <div><dt>{{ tr("击毁价值") }}</dt><dd class="num">{{ tr("{0} 分", count(t.destructionScore)) }}</dd></div>
              <div><dt>{{ tr("损失价值") }}</dt><dd class="num">{{ tr("{0} 分", count(t.lossesScore)) }}</dd></div>
              <div><dt>{{ tr("击毁 / 损失") }}</dt><dd class="num">{{ count(t.destruction) }} / {{ count(t.losses) }}</dd></div>
              <div><dt>{{ tr("占点") }}</dt><dd class="num">{{ count(t.objectives) }}</dd></div>
              <div><dt>{{ tr("补给消耗") }}</dt><dd class="num">{{ count(t.supplyConsumed) }} kg</dd></div>
            </dl>
            <table v-if="t.players" class="team-stats" :aria-label="tr('{0}玩家战绩', teamLabel(team))">
              <thead>
                <tr>
                  <th scope="col" class="left">{{ view.mode === 'ranked' ? tr("玩家 / ELO") : tr("玩家") }}</th>
                  <th scope="col">{{ tr("摧毁分") }}</th>
                  <th scope="col">{{ tr("损失分") }}</th>
                  <th scope="col" :title="tr('摧毁分 ÷ 损失分')">K/D</th>
                  <th scope="col">{{ tr("占点") }}</th>
                </tr>
              </thead>
              <tbody>
                <template v-for="p in scoreboard.filter(p => p.team === team)" :key="p.id">
                  <tr class="score-row" :class="{ self: p.id === focusPlayer?.id }" @click="focusId = p.id">
                    <th scope="row" class="left">
                      <div class="score-player">
                        <button v-if="destructions" type="button" class="disclose" :aria-label="tr('{0}的单位摧毁明细', name(p))"
                          :aria-expanded="replayExpanded.has(p.id)" :aria-controls="`${replayPrefix}-${p.id}`" @click.stop="toggleReplayPlayer(p.id)">
                          <span aria-hidden="true">{{ replayExpanded.has(p.id) ? '▾' : '▸' }}</span>
                        </button>
                        <button type="button" class="choose-player" :aria-pressed="p.id === focusPlayer?.id"
                          :title="tr('查看{0}的本场表现', name(p))" :aria-label="tr('查看{0}的本场表现', name(p))"
                          @click.stop="focusId = p.id">
                          <span class="swatch" :style="{background:playerColor(p.id)}" aria-hidden="true" />
                          {{ playerRatings[p.id]?.strength?.grade }}
                        </button>
                        <a class="name" href="#" :title="name(p)" @click.prevent.stop="openPlayer(p.id)">{{ name(p) }}</a>
                        <span v-if="p.delta" class="num delta" :class="{ up: Number(p.delta) > 0, down: Number(p.delta) < 0 }"
                          :title="`ELO ${rating(p.oldRating)} → ${rating(p.newRating)}`" :aria-label="tr('ELO 变化 {0}', p.delta)">{{ p.delta }}</span>
                      </div>
                    </th>
                    <td class="num">{{ count(p.destructionScore) }}</td>
                    <td class="num">{{ count(p.lossesScore) }}</td>
                    <td class="num">{{ ratio(p.destructionScore != null && p.lossesScore != null && p.lossesScore > 0 ? p.destructionScore / p.lossesScore : null) }}</td>
                    <td class="num">{{ count(p.objectives) }}</td>
                  </tr>
                  <tr v-if="replayExpanded.has(p.id)" :id="`${replayPrefix}-${p.id}`">
                    <td colspan="5"><ReplayUnitList :units="replayPlayers.get(p.id)?.units ?? []" :targets="targets" :available="!!replayAvailable" @review="reviewEvent" /></td>
                  </tr>
                </template>
              </tbody>
            </table>
          </template>
        </div>
      </div>
      <div v-if="perspectiveId == null && view.analysis.matchId === id && players.length" class="history-profiles">
        <button id="history-team-toggle" type="button" :aria-expanded="showProfiles" @click="showProfiles = !showProfiles">
          <span aria-hidden="true">{{ showProfiles ? "▾" : "▸" }}</span> {{ tr("队伍画像") }}
        </button>
        <MatchTeamOverview v-if="showProfiles" :key="id" :history="view.analysis" :self-team="selfTeam" />
      </div>
    </template>
    <section v-if="!isCancelled()" class="replay-panel" :aria-label="tr('对局回放')">
      <div class="row">
        <h3>{{ tr("对局回放") }}</h3>
        <span v-if="destructions" class="hint">{{ tr("{0} 条摧毁记录", destructions.deathCount) }}</span>
        <span v-else-if="listLoading" class="hint" role="status">{{ tr("正在读取摧毁列表…") }}</span>
        <span v-else-if="listError" class="hint" :title="listError">{{ tr("摧毁列表读取失败") }} <button @click="loadDestructions">{{ tr("重试") }}</button></span>
        <span v-else class="hint">{{ tr("暂无摧毁列表") }}</span>
        <div class="replay-actions">
          <template v-if="replayAvailable">
            <a class="button-link" :href="`?tab=replay&replay=${id}${replayObserver == null ? '' : '&observer=' + replayObserver}`"
              @click.prevent="playReplay()">{{ tr("播放回放") }}</a>
            <button type="button" :title="replay?.path" :disabled="!!replayBusy" @click="revealReplay">{{ tr("打开文件位置") }}</button>
          </template>
          <button v-else-if="replayAvailable === false" type="button" :disabled="!!replayBusy" @click="downloadReplay">{{ tr("下载回放") }}</button>
          <span v-else class="hint" role="status">{{ tr("正在查找本机回放…") }}</span>
        </div>
      </div>
      <p v-if="replayBusy" class="hint" role="status">{{ replayBusy }}</p>
      <p v-else-if="replayError" class="error" role="alert">{{ replayError }}</p>
      <ReplayNotes ref="notes" :key="id" :id="id" :initial-open="reportReturn?.notesOpen" :available="!!replayAvailable" @jump="playReplay" />
      <details v-for="p in extraReplayPlayers" :key="p.id ?? 'unknown'" class="replay-extra"
        :open="extraDetails.has(p.id)" @toggle="toggleExtra(p.id, $event)">
        <summary>{{ tr("{0} · 单位摧毁明细", replayPlayerName(p)) }}</summary>
        <ReplayUnitList :units="p.units" :targets="targets" :available="!!replayAvailable" @review="reviewEvent" />
      </details>
    </section>

    <template v-if="view?.analysis">
      <h3>{{ tr("累计净出兵与损失价值") }}</h3>
      <p class="hint">{{ tr("实线为净出兵价值，虚线为阵亡单位的累计价值，均按原出兵者归队。") }}</p>
      <div class="curve-switches" role="group" :aria-label="tr('价值曲线')">
        <button v-for="key in curveKeys" :key="key.name" type="button" :aria-pressed="!hiddenCurves.includes(key.name)" @click="toggleCurve(key.name)">
          <i aria-hidden="true" :class="{ dashed:key.loss }" :style="{borderColor:teamColor(key.team)}" />{{ key.name }}
        </button>
      </div>
      <EChart v-if="curveOption" :option="curveOption" :height="220" :label="tr('双方累计净出兵价值（实线）与损失价值（虚线）')"
        :time-axis="canSeekCurve" @at="reviewCurve" />
      <ReviewIntervals :key="id" v-model="reviewWindow" :curves="curves" :analysis="view.analysis" :available="!!replayAvailable" @review="reviewEvent" />

      <SortieExplorer ref="explorer" :initial="reportReturn?.explorer" :available="!!replayAvailable" @review="reviewEvent"
        :key="view.analysis.matchId" :analysis="view.analysis" :players="players" :teams="teamOrder" :player-color="playerColor" :custom-colors="customEnabled"
        :team-label="teamLabel" :team-color="teamColor" :loading-scores="listLoading" @range="(start, end) => selectedRange = [start, end]" />
      <PlayerClassBars :rows="compositionRows" :teams="teamOrder" :team-color="teamColor" :player-color="playerColor"
        :metric="compositionMetrics[compositionMetric].name" :label="tr('兵种构成')">
        <template #controls>
          <h3>{{ tr("兵种构成") }}</h3>
          <label>{{ tr("统计") }} <select v-model="compositionMetric" class="composition-metric">
            <option v-for="metric in compositionOptions" :key="metric.value" :value="metric.value">{{ metric.label }}</option>
          </select></label>
        </template>
        <template #hint>{{ tr("全场统计。{0}", compositionMetrics[compositionMetric].hint) }}<template v-if="compositionMetric === 'destructionScore'">{{ tr("已核对 {0} / {1} 名玩家的单位明细。", compositionRows.length, players.length) }}</template><template v-else-if="compositionMetric === 'value' || compositionMetric === 'lossValue'">{{ priceHint }}</template></template>
      </PlayerClassBars>
      <SupplyAnalysis :key="'supply-'+view.analysis.matchId" :players="view.supply" :teams="teamOrder" :team-label="teamLabel" :team-color="teamColor" :player-color="playerColor" />

      <h3>{{ tr("玩家") }}</h3>
      <div class="table-scroll"><table>
        <thead>
          <tr>
            <th class="left">{{ tr("玩家") }}</th>
            <th>ELO</th>
            <th>{{ tr("出兵价值") }}</th>
            <th>{{ tr("击毁价值") }}</th>
            <th>{{ tr("损失价值") }}</th>
            <th>{{ tr("击毁 / 损失") }}</th>
            <th>{{ tr("占点") }}</th>
            <th>{{ tr("补给消耗") }}</th>
            <th>{{ tr("出兵次数") }}</th>
            <th>{{ tr("阵亡") }}</th>
            <th>{{ tr("最后出兵") }}</th>
          </tr>
        </thead>
        <tbody>
          <template v-for="p in players" :key="p.id">
            <tr class="player" tabindex="0" :aria-expanded="expanded === p.id" :aria-controls="`player-units-${p.id}`" :class="{ self: p.id === replayObserver, open: expanded === p.id }" @click="expanded = expanded === p.id ? null : p.id" @keydown.enter.self="expanded = expanded === p.id ? null : p.id" @keydown.space.self.prevent="expanded = expanded === p.id ? null : p.id">
              <td class="left">
                <div class="player-labels">
                  <span class="swatch" :style="{ background: playerColor(p.id) }" />
                  <a href="#" class="name" :title="tr('打开玩家档案')" @click.prevent.stop="openPlayer(p.id)">{{ name(p) }}</a>
                  <UnitPreferenceBadge :preference="preferences[p.id]" />
                  <PlayerRatingBadge :rating="playerRatings[p.id]" />
                  <span v-if="p.deserter" class="flag" :title="tr('游戏记录的离场')">{{ tr("提前离场") }}</span>
                </div>
              </td>
              <td class="num">
                {{ rating(p.oldRating) }}<span v-if="eloDelta(p)" class="delta" :class="{ up:Number(eloDelta(p)) > 0, down:Number(eloDelta(p)) < 0 }"> {{ eloDelta(p) }}</span>
              </td>
              <td class="num strong">{{ count(p.deployedValue) }}</td>
              <td class="num">{{ count(p.destructionScore) }}</td>
              <td class="num">{{ count(p.lossesScore) }}</td>
              <td class="num">{{ count(p.destruction) }} / {{ count(p.losses) }}</td>
              <td class="num">{{ count(p.objectives) }}</td>
              <td class="num">{{ count(p.supplyConsumed) }}<template v-if="p.supplyConsumed != null"> kg</template></td>
              <td class="num">{{ p.sorties }}<span v-if="p.refunded" class="hint">{{ tr("（回收 {0}）", p.refunded) }}</span></td>
              <td class="num">{{ p.dead }}</td>
              <td class="num"><ReviewTime :seconds="p.lastSpawnSecs" :available="!!replayAvailable" @review="reviewEvent" /></td>
            </tr>
            <tr v-if="expanded === p.id" :id="`player-units-${p.id}`" class="units-row">
              <td colspan="11">
                <table class="units">
                  <thead>
                    <tr>
                      <th class="left">{{ tr("单位") }}</th>
                      <th class="left">{{ tr("兵种") }}</th>
                      <th>{{ tr("次数") }}</th>
                      <th>{{ tr("回收") }}</th>
                      <th>{{ tr("阵亡") }}</th>
                      <th>{{ tr("击毁") }}</th>
                      <th>{{ tr("伤害") }}</th>
                      <th>{{ tr("净投入价值") }}</th>
                      <th>{{ tr("首次出兵") }}</th>
                    </tr>
                  </thead>
                  <tbody>
                    <tr v-for="u in p.units" :key="u.variantKey">
                      <td class="left">{{ u.unitName }}</td>
                      <td class="left hint">{{ unitClassNames[u.class] }}</td>
                      <td class="num">{{ u.count }}</td>
                      <td class="num">{{ u.refunded || "" }}</td>
                      <td class="num">{{ u.dead }}</td>
                      <td class="num">{{ u.kills }}</td>
                      <td class="num">{{ count(u.damage) }}</td>
                      <td class="num">{{ count(u.value) }}</td>
                      <td class="num"><ReviewTime :seconds="u.firstSpawnSecs" :available="!!replayAvailable" @review="reviewEvent" /></td>
                    </tr>
                  </tbody>
                </table>
                <p v-if="p.transferredOut" class="hint">{{ tr("其中 {0} 个单位曾由队友接管。", p.transferredOut) }}</p>
              </td>
            </tr>
          </template>
        </tbody>
      </table></div>

      <p class="hint foot">
        {{ tr("队伍与玩家的合计使用本场战报的原始统计。{0}点玩家一行展开他的单位明细。", priceHint) }}
      </p>
      <p v-if="!view.analysis.catalogComplete" class="error">
        {{ tr("部分单位的目录分类或价格缺失，出兵价值统计可能不完整。") }}
      </p>
    </template>
    <template v-else-if="!view && !loading">
      <p class="hint">{{ pendingText(row) }}</p>
      <button v-if="row?.report.state !== 'cancelled'" class="primary" :disabled="requesting" @click="requestNow">{{ requesting ? tr("正在请求…") : tr("立即获取战报") }}</button>
    </template>
    <p v-else-if="!view" class="hint">{{ tr("正在读取…") }}</p>
  </section>
</template>

<style scoped>
.replay-panel { margin-top: 16px; padding: 12px; border: 1px solid var(--bax-border); border-radius: var(--bax-radius-sm); }
.replay-panel h3, .replay-panel p { margin: 0; }
.replay-panel p, .replay-extra { margin-top: 6px; }
.replay-panel > .row { flex-wrap: wrap; }
.replay-actions { display: flex; align-items: center; flex-wrap: wrap; gap: 10px; margin-inline-start: auto; }
.focus-picker { display:flex; align-items:center; gap:6px; margin-inline-start:auto; min-width:0; }
.focus-picker select { max-width:min(18em, 45vw); min-width:0; }
.performance-heading { justify-content:space-between; margin-top:16px; }
.performance-heading h3 { margin:0; }
.team-stats .choose-player { display:flex; align-items:center; flex:none; padding:0 4px; min-width:18px; height:24px; border:0; background:transparent; }
.team-stats .choose-player[aria-pressed="true"] { box-shadow:inset 2px 0 var(--bax-accent-text); }
.team-stats .score-row.self { background:color-mix(in srgb,var(--bax-accent) 9%,transparent); }
.score-row, .replay-extra summary { cursor: pointer; }
.team-stats .disclose { flex: none; padding: 0; min-width: 24px; min-height: 24px; border: 0; background: transparent; color: var(--bax-accent-text); }
.score-row:hover { background: var(--bax-surface); }
.curve-switches {display:flex;flex-wrap:wrap;gap:4px 10px;}
.curve-switches button {display:inline-flex;align-items:center;gap:6px;background:transparent;color:var(--bax-fg);padding:4px;border:0;}
.curve-switches button[aria-pressed="false"] {color:var(--bax-muted);text-decoration:line-through;}
.curve-switches i {width:30px;border-top:2px solid;}
.curve-switches i.dashed {border-top-style:dashed;}
.curve-switches button[aria-pressed="false"] i {opacity:.4;}
.composition-metric { background:var(--bax-surface-2); color:var(--bax-fg); border:1px solid var(--bax-faint); border-radius:var(--bax-radius-xs); padding:4px; }
.report h3 { color: var(--bax-fg); font-size: calc(14px * var(--bax-font-scale)); }
.history-profiles { margin-block: 14px; }
.history-profiles > button { width: 100%; text-align: left; font-weight: 600; }
.report {
  min-width: 0;
}
.table-scroll { overflow-x: auto; scrollbar-color: var(--bax-faint) var(--bax-surface); }
@media (max-width: 650px) {
  .report { padding: 12px; }
  .teams { grid-template-columns: 1fr !important; }
}

.head.with-actions { container: report-actions / inline-size; gap: .3em .45em; }
.head.with-actions :deep(.trigger) { margin-inline-start: 0; }
.head h2 {
  overflow-wrap: anywhere;
  margin: 0;
}

.result {
  padding: 1px 10px;
  border-radius: var(--bax-radius-xs);
  font-weight: 600;
  font-size: calc(13px * var(--bax-font-scale));
}

.result.win {
  background: color-mix(in srgb, var(--bax-good) 15%, transparent);
  color: var(--bax-good);
}

.result.loss {
  background: color-mix(in srgb, var(--bax-bad) 15%, transparent);
  color: var(--bax-bad);
}

.teams {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, calc(320px * var(--bax-font-scale))), 1fr));
  gap: calc(12px * var(--bax-density));
  margin-top: calc(16px * var(--bax-density));
}

.team {
  padding: calc(10px * var(--bax-density)) calc(12px * var(--bax-density));
  border: 1px solid var(--bax-border);
  border-top: 2px solid;
  border-radius: var(--bax-radius-sm);
  background: var(--bax-surface-2);
}

.points {
  margin-left: auto;
  font-size: calc(18px * var(--bax-font-scale));
  font-weight: 600;
  color: var(--bax-value);
}

.figures {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 6px 12px;
  margin: 8px 0 0;
}

.figures dt {
  font-size: calc(12px * var(--bax-font-scale));
  color: var(--bax-muted);
}

.figures dd {
  margin: 0;
  font-weight: 600;
}

.team-stats {
  margin-top: calc(12px * var(--bax-density));
  border-top: 1px solid var(--bax-border);
  table-layout: fixed;
}

.team-stats:lang(en) thead th { white-space: normal; line-height: 1.25; vertical-align: bottom; }
.team-stats:lang(en) thead th:last-child { width: 5.6em; }

.team-stats thead th:first-child {
  width: 42%;
}

.team-stats :is(th, td) {
  padding-inline: 0 0.6em;
}

.team-stats :is(th, td):last-child {
  padding-right: 0;
}

.team-stats tbody th {
  color: var(--bax-fg);
  font: inherit;
}

.score-player { display:flex; align-items:center; gap:4px; min-width:0; }
.player-labels { display:flex; align-items:center; flex-wrap:wrap; gap:3px 5px; }
.score-player .delta { flex:none; font-weight:600; }

.team-stats .name {
  min-width:0;
  overflow: hidden;
  text-overflow: ellipsis;
}

.team-stats tbody tr:last-child > * {
  border-bottom: 0;
}

table {
  width: 100%;
  border-collapse: collapse;
  font-size: calc(13px * var(--bax-font-scale));
}

th,
td {
  padding: calc(4px * var(--bax-density)) 8px;
  text-align: right;
  white-space: nowrap;
  border-bottom: 1px solid var(--bax-border);
}

th {
  font-weight: 500;
  font-size: calc(12px * var(--bax-font-scale));
  color: var(--bax-muted);
}

.left {
  text-align: left;
}

tr.player {
  cursor: pointer;
}

tr.player.open {
  background: var(--bax-surface-2);
}
tr.player:focus-visible { outline: 2px solid var(--bax-accent); outline-offset: -2px; }

tr.self .name {
  font-weight: 600;
}

.swatch {
  display: inline-block;
  width: 3px;
  height: 12px;
  margin-right: 6px;
  vertical-align: -1px;
  border-radius: 1px;
}

.name {
  color: inherit;
  text-decoration: none;
}

.name:hover {
  color: var(--bax-accent-text);
  text-decoration: underline;
}

.flag {
  margin-left: 6px;
  padding: 0 5px;
  border-radius: min(3px, var(--bax-radius-xs));
  font-size: calc(11px * var(--bax-font-scale));
  background: var(--bax-surface-2);
  color: var(--bax-muted);
  border: 1px solid var(--bax-border);
}

.strong {
  font-weight: 600;
}

.delta {
  font-size: calc(12px * var(--bax-font-scale));
}

.delta.up {
  color: var(--bax-good);
}

.delta.down {
  color: var(--bax-bad);
}

.units-row > td {
  padding: 6px 8px 12px 24px;
  background: var(--bax-surface-2);
}

.units th,
.units td {
  border-bottom-color: var(--bax-divider);
}

.foot {
  margin-top: calc(16px * var(--bax-density));
}
</style>
