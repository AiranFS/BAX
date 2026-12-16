import { tr } from "../../i18n/vue";
import type { MatchReportView } from "../../shared/bindings/MatchReportView";
import type { PlayerReport } from "../../shared/bindings/PlayerReport";
import { preferenceAxes } from "../../shared/player-analysis";
import type { PerformanceStats, RadarValues } from "../career/performance";

// 与 playerAverages 保持相同轴序和样本阈值；单场可查看自定义比赛，缺失值保留为空。
export function matchRadar(p: PlayerReport, seconds: number | null): RadarValues {
  const values = preferenceAxes.map(axis => p.composition.find(c => c.class === axis.key)?.value ?? 0);
  const total = values.reduce((sum, value) => sum + value, 0);
  const per45 = (score: number | null) =>
    p.sorties && seconds != null && seconds >= 900 && score != null && score >= 0 ? score * 2700 / seconds : null;
  const efficiency = p.sorties && seconds != null && seconds > 0 && p.spawnedScore != null && p.spawnedScore >= 0
    ? p.spawnedScore * 60 / seconds : null;
  return {
    combat: [per45(p.destructionScore), p.sorties ? p.objectives : null, per45(p.lossesScore), efficiency],
    preferences: values.map(value => total > 0 ? value * 100 / total : null),
  };
}

export function matchPerformance(p: PlayerReport, view: MatchReportView) {
  const stats: PerformanceStats = {
    destructionScore: p.destructionScore, lossScore: p.lossesScore, spawnedScore: p.spawnedScore,
    kills: p.destruction, losses: p.losses, objectives: p.objectives, suppliedAllies: p.supplyByAllies,
  };
  const winner = view.analysis?.winner;
  const tone: "neutral" | "win" | "loss" = view.isDraw || (winner !== "alpha" && winner !== "bravo") ? "neutral"
    : winner === p.team ? "win" : "loss";
  const result = view.isDraw ? tr("平局") : tone === "win" ? tr("胜利") : tone === "loss" ? tr("失败") : tr("未判定");
  const before = view.mode === "ranked" ? p.oldRating : null;
  const elo = view.mode === "ranked" ? p.newRating : null;
  const delta = before != null && elo != null ? Math.round(elo - before) : null;
  return { stats, tone, result, before, elo, delta, radar: matchRadar(p, view.analysis?.durationSecs ?? null) };
}
