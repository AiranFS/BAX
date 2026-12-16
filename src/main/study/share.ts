import { tr } from "../../i18n/vue";
import { publicMap } from "./export";
import type { StudyRow } from "../../shared/bindings/StudyRow";
import type { CareerSummary } from "../../shared/bindings/CareerSummary";
import { mmss, teamNames } from "../../shared/format";
import { careerValueRatio, eloSeries, performanceStats, valueRatio } from "../career/performance";
import { careerFilter, careerStats } from "../career/model";
import { dayBoundary, localDay } from "./filters";
import { metricLabel, ratingLabel, studyLabels, winRateLabel } from "./labels";

export { drawCard } from "./poster";

type Metric = { label: string; value: string; samples?: number };
export type ShareCard = {
  match: boolean; winRate: number | null; scope: string; record: string; ratio: string;
  before: number | null; after: number | null; delta: number | null; trend: number[];
  heading: string; period: string; title: string; summary: string;
  result: string; detail: string; metrics: Metric[]; footer: string;
};

export function canShareReport(row: StudyRow | null) {
  return row?.report.state === "ready" && row.selfId != null && !!row.selfTeam && row.selfTeam !== "spectators";
}

export function shareFilter(accountId: number, start: string, end: string) {
  const filter = careerFilter(accountId, 0);
  if (!start && !end) return filter;
  const from = dayBoundary(start), to = dayBoundary(end, true);
  return from != null && to != null && from < to ? { ...filter, from, to } : null;
}

function integer(n: number | null) {
  return n == null ? null : Math.round(n) || 0;
}

function columns() {
  return [tr("摧毁"), tr("摧毁分"), tr("损失分"), tr("损失"), tr("占点"), tr("补给队友") + " (kg)"];
}

// 绘图只消费以下白名单字段。自定义场景标题可能包含玩家姓名。
export function reportCard(r: StudyRow | null): ShareCard | null {
  if (!r || !canShareReport(r)) return null;
  const p = r.performance;
  const values = [p?.kills, p?.destructionScore, p?.lossScore, p?.losses, p?.objectives, p?.suppliedAllies];
  const title = publicMap(r.map) ?? tr("地图未知");
  return {
    match: true, winRate: null, scope: title + "  /  " + (r.durationMs == null ? "–" : mmss(r.durationMs)),
    record: tr(studyLabels.mode[r.mode]), ratio: ratingLabel(p && valueRatio(p)),
    before: integer(r.ratingBefore), after: integer(r.ratingAfter), delta: integer(r.ratingDelta), trend: [],
    heading: tr("单场战报"), period: r.at == null ? tr("时间未知") : localDay(r.at),
    title,
    summary: [tr(studyLabels.mode[r.mode]), r.selfTeam && teamNames[r.selfTeam],
      tr("时长") + " " + (r.durationMs == null ? "–" : mmss(r.durationMs))].join("    /    "),
    result: tr(studyLabels.outcome[r.outcome]),
    detail: tr("ELO 变化") + "   " + ratingLabel(integer(r.ratingDelta), true),
    metrics: columns().map((label, i) => ({ label, value: ratingLabel(values[i]) })),
    footer: tr("本人表现") + "    ·    " + (r.hasLocalLog ? tr("本机日志") : tr("仅远端战报")),
  };
}

export function careerCard(s: CareerSummary): ShareCard | null {
  const { filter, totals: t, performance: p } = s;
  if (!t.total || filter.accountId == null) return null;
  const { decided } = careerStats(t);
  const winRate = winRateLabel(t.winRate, true);
  const avg = performanceStats(s);
  const values = [avg.kills, avg.destructionScore, avg.lossScore, avg.losses, avg.objectives, avg.suppliedAllies];
  const n = t.performanceSamples;
  const counts = [n, p.destructionScoreSamples, p.lossScoreSamples, n, n, n];
  const period = filter.from != null && filter.to != null
    ? localDay(filter.from) + "  –  " + localDay(filter.to - 1) : tr("全部时间");
  const trend = eloSeries(s.ratings).map(point => point.value);
  // 归档可能有断档。图上标的是首尾快照差，战绩页的净 ELO 仍按已记录的逐局增减汇总。
  const before = integer(trend[0] ?? null), after = integer(trend.at(-1) ?? null);
  const delta = trend.length > 1 && before != null && after != null ? after - before : null;
  const record = tr("{0} 胜 {1} 负 {2} 平", t.wins, t.losses, t.draws);
  return {
    match: false, winRate: t.winRate, scope: period + "  /  " + tr("{0} 场", t.total), record,
    ratio: ratingLabel(careerValueRatio(p)),
    before, after, delta, trend,
    heading: tr("排位战绩"), period,
    title: tr("{0} 场", t.total),
    summary: record + "    /    " + tr("取消 {0} · 未判定 {1}", t.cancelled, t.unknown),
    result: winRate, detail: tr("胜率") + "    /    " + tr("已判胜负 {0}", decided),
    metrics: columns().map((label, i) => ({
      label, value: metricLabel(values[i], i === 4 || i === 0 || i === 3 ? 1 : 0), samples: counts[i],
    })),
    footer: tr("ELO 变化") + "   " + ratingLabel(delta, true) + "    ·    " + tr("仅远端战报 {0}", t.remoteOnly),
  };
}
