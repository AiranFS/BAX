import type { CareerPercentile } from "../../shared/bindings/CareerPercentile";
import type { CareerSummary } from "../../shared/bindings/CareerSummary";
import type { FightPerformance } from "../../shared/bindings/FightPerformance";
import type { MatchRating } from "../../shared/bindings/MatchRating";
import { axisRatio, type RadarAxis } from "../../shared/player-analysis";

export type PerformanceStats = { [K in keyof FightPerformance]: number | null };
export type RadarValues = { combat: (number | null)[]; preferences: (number | null)[] };

export function peerPercent({ beaten, players }: CareerPercentile) {
  if (!players) return null;
  const pct = Math.round(beaten * 100 / players);
  if (pct === 0 && beaten > 0) return "<1%";
  if (pct === 100 && beaten < players) return ">99%";
  return pct + "%";
}

export function performanceStats({ performance: p, totals }: CareerSummary): PerformanceStats {
  const mean = (sum: number, count = totals.performanceSamples) => count ? sum / count : null;
  return {
    kills: mean(p.kills), losses: mean(p.losses), objectives: mean(p.objectives), suppliedAllies: mean(p.suppliedAllies),
    destructionScore: mean(p.destructionScore, p.destructionScoreSamples),
    lossScore: mean(p.lossScore, p.lossScoreSamples),
    spawnedScore: mean(p.spawnedScore, p.spawnedScoreSamples),
  };
}

export function valueRatio({ destructionScore, lossScore }: Pick<PerformanceStats, "destructionScore" | "lossScore">) {
  return destructionScore != null && lossScore != null && lossScore > 0 ? destructionScore / lossScore : null;
}

export function careerValueRatio(p: CareerSummary["performance"]) {
  return valueRatio({ destructionScore: p.pairedDestructionScore, lossScore: p.pairedLossScore });
}

// 快照仅按实际读数绘制。第一场另保留起点，后续优先赛后，缺失时标明赛前。
export function eloSeries(ratings: MatchRating[]) {
  const points: { matchId: number; at: number; phase: "before" | "after"; value: number }[] = [];
  for (const { matchId, at, before, after } of ratings) {
    if (at == null) continue;
    if (before != null && (!points.length || after == null)) points.push({ matchId, at, phase: "before", value: before });
    if (after != null) points.push({ matchId, at, phase: "after", value: after });
  }
  return points;
}

// 两队等比例缩放，虚线始终连接同半径的参考点，绝不借另一条数据线作基准。
export function radarSeries(axes: RadarAxis[], values: (number | null)[], other?: (number | null)[]) {
  const ratios = (data: (number | null)[]) => axes.map((axis, i) =>
    data[i] == null || !Number.isFinite(data[i]) ? null : axisRatio(axis, data[i]));
  const current = ratios(values), comparison = other ? ratios(other) : [];
  const scale = Math.max(1, ...current.concat(comparison).map(n => n ?? 0));
  const fit = (v: number | null) => v == null ? null : v / scale;
  return { current: current.map(fit), comparison: comparison.map(fit), reference: axes.map(() => .5 / scale) };
}
