import { tr } from "../../i18n/vue";
import type { MatchReportView } from "../../shared/bindings/MatchReportView";
import type { PlayerReport } from "../../shared/bindings/PlayerReport";
import { combatAxes, preferenceAxes } from "../../shared/player-analysis";
import type { PerformanceStats, RadarValues } from "../career/performance";

// 与归档索引一致：有出兵记录的玩家未占点时，战报可省略 ObjectivesCaptured。
// 没有任何出兵数据时保留未知，避免把空记录算进队伍均值。
export function captureCount(p: PlayerReport) {
  return p.objectives ?? (p.sorties > 0 || p.spawnedScore != null ? 0 : null);
}

// 单场使用官方汇总；即使缺少逐次出兵记录，仍可按实际时长折算。
export function matchRadar(p: PlayerReport, seconds: number | null): RadarValues {
  const values = preferenceAxes.map(axis => p.composition.find(c => c.class === axis.key)?.value ?? 0);
  const total = values.reduce((sum, value) => sum + value, 0);
  const per45 = (score: number | null) =>
    seconds != null && seconds > 0 && score != null && score >= 0 ? score * 2700 / seconds : null;
  const efficiency = seconds != null && seconds > 0 && p.spawnedScore != null && p.spawnedScore >= 0
    ? p.spawnedScore * 60 / seconds : null;
  return {
    combat: [per45(p.destructionScore), captureCount(p), per45(p.lossesScore), efficiency],
    preferences: values.map(value => total > 0 ? value * 100 / total : null),
  };
}

// 基准按玩家定义；每轴按实际有数据的玩家计算均值。
export function teamRadar(players: PlayerReport[], seconds: number | null): RadarValues {
  const samples = players.map(player => matchRadar(player, seconds));
  const mean = (key: keyof RadarValues, index: number) => {
    const values = samples.map(sample => sample[key][index]).filter(n => n != null);
    return values.length ? values.reduce((sum, n) => sum + n, 0) / values.length : null;
  };
  return {
    combat: combatAxes.map((_, i) => mean("combat", i)),
    preferences: preferenceAxes.map((_, i) => mean("preferences", i)),
  };
}

export function matchPerformance(p: PlayerReport, view: MatchReportView) {
  const stats: PerformanceStats = {
    destructionScore: p.destructionScore, lossScore: p.lossesScore, spawnedScore: p.spawnedScore,
    kills: p.destruction, losses: p.losses, objectives: captureCount(p), suppliedAllies: p.supplyByAllies,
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
