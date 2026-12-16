import { tr } from "../../i18n/vue";
import { publicMap } from "./export";
import type { StudyRow } from "../../shared/bindings/StudyRow";
import type { CareerSummary } from "../../shared/bindings/CareerSummary";
import { mmss, teamNames } from "../../shared/format";
import { eloSeries, performanceStats, valueRatio } from "../career/performance";
import { careerStats } from "../career/model";
import { unavailable } from "./compare";
import { localDay } from "./filters";
import { metricLabel, ratingLabel, studyLabels, winRateLabel } from "./labels";

export { drawCard } from "./poster";

type Metric = { label: string; value: string; samples?: number };
export type ShareCard = {
  match: boolean; scope: string; record: string; ratio: string;
  before: number | null; after: number | null; delta: number | null; trend: number[];
  heading: string; period: string; title: string; summary: string;
  result: string; detail: string; metrics: Metric[]; footer: string;
};

function columns() {
  return [tr("摧毁"), tr("摧毁分"), tr("损失分"), tr("损失"), tr("占点"), tr("补给队友") + " (kg)"];
}

// 绘图只消费以下白名单字段。自定义场景标题可能包含玩家姓名。
export function reportCard(r: StudyRow | null): ShareCard | null {
  if (!r || unavailable(r)) return null;
  const p = r.performance;
  const values = [p?.kills, p?.destructionScore, p?.lossScore, p?.losses, p?.objectives, p?.suppliedAllies];
  const title = publicMap(r.map) ?? tr("地图未知");
  return {
    match: true, scope: title + "  /  " + (r.durationMs == null ? "–" : mmss(r.durationMs)),
    record: tr(studyLabels.mode[r.mode]), ratio: ratingLabel(p && valueRatio(p)),
    before: r.ratingBefore, after: r.ratingAfter, delta: r.ratingDelta, trend: [],
    heading: tr("单场战报"), period: r.at == null ? tr("时间未知") : localDay(r.at),
    title,
    summary: [tr(studyLabels.mode[r.mode]), r.selfTeam && teamNames[r.selfTeam],
      tr("时长") + " " + (r.durationMs == null ? "–" : mmss(r.durationMs))].join("    /    "),
    result: tr(studyLabels.outcome[r.outcome]),
    detail: tr("ELO 变化") + "   " + ratingLabel(r.ratingDelta, true),
    metrics: columns().map((label, i) => ({ label, value: ratingLabel(values[i]) })),
    footer: tr("本人表现") + "    ·    " + (r.hasLocalLog ? tr("本机日志") : tr("仅远端战报")),
  };
}

export function careerCard(s: CareerSummary): ShareCard | null {
  const { filter, totals: t, performance: p } = s;
  if (!t.total || filter.accountId == null) return null;
  const { decided, change } = careerStats(t);
  const winRate = winRateLabel(t.winRate, true);
  const avg = performanceStats(s);
  const values = [avg.kills, avg.destructionScore, avg.lossScore, avg.losses, avg.objectives, avg.suppliedAllies];
  const n = t.performanceSamples;
  const counts = [n, p.destructionScoreSamples, p.lossScoreSamples, n, n, n];
  const period = filter.from != null && filter.to != null
    ? localDay(filter.from) + "  –  " + localDay(filter.to - 1) : tr("全部时间");
  const trend = eloSeries(s.ratings).map(point => point.value);
  const record = tr("{0} 胜 {1} 负 {2} 平", t.wins, t.losses, t.draws);
  return {
    match: false, scope: period + "  /  " + tr("{0} 场", t.total), record,
    ratio: ratingLabel(valueRatio(avg)),
    before: null, after: s.ratings.at(-1)?.after ?? null, delta: t.ratingDelta, trend,
    heading: tr("排位战绩"), period,
    title: tr("{0} 场", t.total),
    summary: record + "    /    " + tr("取消 {0} · 未判定 {1}", t.cancelled, t.unknown),
    result: winRate, detail: tr("胜率") + "    /    " + tr("已判胜负 {0}", decided),
    metrics: columns().map((label, i) => ({
      label, value: metricLabel(values[i], i === 4 || i === 0 || i === 3 ? 1 : 0), samples: counts[i],
    })),
    footer: tr("净 ELO") + "   " + change + "   (" + t.rated + "/" + t.total + ")    ·    " + tr("仅远端战报 {0}", t.remoteOnly),
  };
}
