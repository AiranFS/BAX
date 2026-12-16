import type { CareerSummary } from "../../shared/bindings/CareerSummary";
import type { FightPerformance } from "../../shared/bindings/FightPerformance";
import type { MatchRating } from "../../shared/bindings/MatchRating";
import { axisRatio, referenceValue, type RadarAxis } from "../../shared/player-analysis";

export type PerformanceStats = { [K in keyof FightPerformance]: number | null };
export type RadarValues = { combat: (number | null)[]; preferences: (number | null)[] };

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

// 共用一个比例尺；超出基准外圈时整体缩放，缺失轴留空。
export function radarSeries(axes: RadarAxis[], values: (number | null)[], baseline?: (number | null)[]) {
  const ratios = (data: (number | null)[]) => axes.map((axis, i) =>
    data[i] == null ? null : axisRatio(axis, data[i]));
  const current = ratios(values), reference = ratios(baseline ?? axes.map(referenceValue));
  const scale = Math.max(1, ...current.concat(reference).map(n => n ?? 0));
  const fit = (v: number | null) => v == null ? null : v / scale;
  return { current: current.map(fit), reference: reference.map(fit) };
}
