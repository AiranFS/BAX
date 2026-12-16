import type { MatchAnalysis } from "../shared/bindings/MatchAnalysis";
import type { MatchJournal } from "../shared/bindings/MatchJournal";
import type { Team } from "../shared/bindings/Team";
import { mmss } from "../shared/format";
import type { ReplayTarget } from "./navigation";

export function validTime(time: number | null | undefined): time is number {
  return time != null && Number.isFinite(time) && time >= 0;
}
export function leadIn(time: number | null | undefined) {
  return validTime(time) ? Math.max(0, time - 10) : undefined;
}

type Transport = Pick<import("../replay/viewer").ReplayViewer, "time" | "seek" | "setPlaying">;
export function positionReplay(viewer: Transport, match: number, target: ReplayTarget) {
  if (target.id !== match) return;
  if (!validTime(target.atSeconds)) return viewer.setPlaying(true);
  viewer.setPlaying(false);
  viewer.seek(target.atSeconds);
}

export function captureTime(viewer: Transport) {
  viewer.setPlaying(false);
  return Math.floor(viewer.time);
}

export function notesText(title: string, journal: MatchJournal) {
  const bookmarks = [...journal.bookmarks].sort((a, b) => a.atSeconds - b.atSeconds);
  return [title, journal.note, journal.tags.join(", "), "",
    ...bookmarks.map(b => mmss(b.atSeconds * 1000) + "  " + b.note)].join("\r\n");
}

// 直接复用战报的逐分钟净值（含回收），阵亡按与曲线相同的原出兵队归属。
export function teamCurve(analysis: MatchAnalysis, team: Team) {
  const { minutes, teams, players, sorties } = analysis;
  const owner = new Map(players.map(p => [p.id, p.team]));
  const deployed = teams.find(t => t.team === team)?.valueByMinute ?? [];
  const lost = Array<number>(minutes).fill(0);
  for (const s of sorties) {
    if (s.refunded || !validTime(s.deathSecs) || owner.get(s.player) !== team) continue;
    lost[Math.min(Math.floor(s.deathSecs / 60), minutes - 1)] += s.cost;
  }
  return { team, deployed, lost };
}

export type TeamCurve = ReturnType<typeof teamCurve>;
export function intervalTotal(curve: TeamCurve, start: number, end: number) {
  const sum = (values: number[]) => values.length < end ? null : values.slice(start, end).reduce((a, b) => a + b, 0);
  return { deployed: sum(curve.deployed), lost: sum(curve.lost) };
}

/** 每分钟仅列变化幅度最大的一条曲线，保留实际正负号。 */
export function changeIndex(curves: TeamCurve[]) {
  type Change = { minute: number; team: Team; metric: "deployed" | "lost"; value: number };
  const largest = new Map<number, Change>();
  for (const { team, deployed, lost } of curves) {
    for (const metric of ["deployed", "lost"] as const) {
      (metric === "deployed" ? deployed : lost).forEach((value, minute) => {
        if (Math.abs(value) > Math.abs(largest.get(minute)?.value ?? 0)) largest.set(minute, { minute, team, metric, value });
      });
    }
  }
  return [...largest.values()].sort((a, b) => Math.abs(b.value) - Math.abs(a.value) || a.minute - b.minute);
}

export function curveSecond(minute: number, analysis: MatchAnalysis) {
  if (!validTime(minute)) return;
  const end = analysis.durationSecs ?? (analysis.sorties.length ? analysis.minutes * 60 : 0);
  if (end > 0) return Math.min(end, Math.round(minute * 60));
}
