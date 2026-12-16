import type { MatchReportView } from "./bindings/MatchReportView";
import type { MatchMode } from "./bindings/MatchMode";
import type { MatchView } from "./bindings/MatchView";
import type { OverlayItem, RosterGroup } from "./roster";
import type { OverlayAppearance } from "./settings";

export type DockStage = "menu" | "briefing" | "battle" | "result";
/** Physical screen pixels, including negative monitor origins. */
export interface GameViewport { x: number; y: number; width: number; height: number }
export interface OverlayDock { stage: DockStage; viewport: GameViewport }

export function dockStage(match: MatchView | null, prefs: OverlayAppearance, offline = false, cover = false, readingRoster = false): DockStage | null {
  if (!prefs.adaptiveLayout || offline || cover) return null;
  if (!match || match.connection === "disconnected") return "menu";
  if (match.connection !== "connected") return null;
  switch (match.phase) {
    case "loading": return "briefing";
    // In game 1.3 the roster and deployment events can be just 14 ms apart.
    case "deployment": return readingRoster && !match.rejoined ? "briefing" : "battle";
    case "inBattle": return "battle";
    case "ended": return prefs.showPostMatch ? "result" : null;
    default: return null;
  }
}

/** The game sizes HUD elements by client height. CSS pixels already include monitor DPI. */
export function dockSize({ stage, viewport }: OverlayDock, paired: boolean, dpr: number, prefs: OverlayAppearance) {
  const width = stage === "menu" ? 320 : paired ? 512 : stage === "briefing" ? 340 : stage === "battle" ? 296 : 360;
  const scale = prefs[`${stage}Scale`];
  const zoom = Math.min(viewport.width / width, viewport.height / 1080 * scale) / dpr;
  return { width, zoom, maxHeight: Math.floor(viewport.height / dpr / zoom) };
}

export function overlayMode(match: MatchView | null, report: MatchReportView | null): MatchMode {
  return report && report.matchId === match?.matchId && report.mode !== "unknown" ? report.mode : match?.mode ?? "unknown";
}

export function visibleRows(items: OverlayItem[], confirmedDock: boolean): OverlayItem[] {
  return confirmedDock ? items.filter(i => i.kind !== "head" || i.count > 0) : items;
}

/** Keep the keyed rows (and their open cards) intact. Only assign columns for confirmed sides. */
export function boardCells(items: OverlayItem[], first: "alpha" | "bravo" = "alpha"): string[] | null {
  const heads = items.filter(i => i.kind === "head");
  const alpha = heads.find(i => i.group.key === "alpha")?.count;
  const bravo = heads.find(i => i.group.key === "bravo")?.count;
  if (!alpha || !bravo) return null;
  let column = 0;
  const rows = [0, 0, 0];
  const extraStart = Math.max(alpha, bravo) + 1;
  return items.map(item => {
    if (item.kind === "head") column = item.group.key === first ? 1 : ["alpha", "bravo"].includes(item.group.key) ? 2 : 0;
    const row = ++rows[column];
    return column ? `${row} / ${column}` : `${row + extraStart} / 1 / auto / -1`;
  });
}

/** Board and strip share game order. A partial average is useful, a partial probability is misleading. */
export function comparison(mode: MatchMode, groups: RosterGroup[], first: "alpha" | "bravo" = "alpha") {
  const left = groups.find(g => g.key === first);
  const right = groups.find(g => g.key === (first === "alpha" ? "bravo" : "alpha"));
  if (!left || !right) return null;
  const a = left.averageValue, b = right.averageValue;
  const complete = left.count === right.count && left.rated === left.count && right.rated === right.count;
  const share = mode !== "pve" && complete && a != null && b != null ? 1 / (1 + 10 ** ((b - a) / 400)) : null;
  return { left, right, share };
}
