import type { MatchReportView } from "./bindings/MatchReportView";
import type { MatchMode } from "./bindings/MatchMode";
import type { MatchView } from "./bindings/MatchView";
import type { OverlayItem, RosterGroup } from "./roster";
import type { OverlayAppearance } from "./settings";

export type DockStage = "menu" | "briefing" | "battle" | "result";
/** Physical screen pixels, including negative monitor origins. */
export interface GameViewport { x: number; y: number; width: number; height: number }
export interface OverlayDock { stage: DockStage; viewport: GameViewport }

// Layout and scale are per phase; the shell remembers drag offsets per anchor.
export type DockAnchor = DockStage | "briefingRight" | "menuBelow" | "menuLeft";
export interface DockPlacement { stage: DockAnchor; viewport: GameViewport }

export function dockPlacement(dock: OverlayDock | null, prefs: OverlayAppearance): DockPlacement | null {
  if (!dock) return null;
  if (dock.stage === "menu") {
    const anchor = prefs.menuAnchor;
    return anchor === "menuLeft" || anchor === "menuBelow" ? { ...dock, stage: anchor } : dock;
  }
  // Match mode can resolve after the waiting room is visible. Keep the same drag anchor.
  if (dock.stage === "briefing" && prefs.briefingSide === "right") {
    return { ...dock, stage: "briefingRight" };
  }
  return dock;
}

// A missing sample during Alt+Tab must not send a free-sidebar resize or discard drag offsets.
export function nextViewport(previous: GameViewport | null, sample: GameViewport | null) {
  if (!sample || (previous && sample.x === previous.x && sample.y === previous.y &&
    sample.width === previous.width && sample.height === previous.height)) return previous;
  return sample;
}

export function dockStage(match: MatchView | null, prefs: OverlayAppearance, offline = false, cover = false): DockStage | null {
  if (!prefs.adaptiveLayout || offline || cover) return null;
  if (!match || match.connection === "disconnected") return "menu";
  switch (match.phase) {
    case "waitingRoom":
    case "loading": return "briefing";
    case "deployment":
    case "inBattle": return "battle";
    case "ended": return prefs.showPostMatch ? "result" : "menu";
    default: return null;
  }
}

/** The game sizes HUD elements by client height. CSS pixels already include monitor DPI. */
export function dockSize({ stage, viewport }: OverlayDock, paired: boolean, dpr: number, prefs: OverlayAppearance) {
  const width = stage === "menu" ? 320 : stage === "briefing" ? (paired ? 456 : 340) : stage === "battle" ? 296 : 360;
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
export function boardCells(items: OverlayItem[]): string[] | null {
  const heads = items.filter(i => i.kind === "head");
  const alpha = heads.find(i => i.group.key === "alpha")?.count;
  const bravo = heads.find(i => i.group.key === "bravo")?.count;
  if (!alpha || !bravo) return null;
  let column = 0;
  const rows = [0, 0, 0];
  const extraStart = Math.max(alpha, bravo) + 1;
  return items.map(item => {
    if (item.kind === "head") column = item.group.key === "alpha" ? 1 : item.group.key === "bravo" ? 2 : 0;
    const row = ++rows[column];
    return column ? `${row} / ${column}` : `${row + extraStart} / 1 / auto / -1`;
  });
}

/** The dock follows game order; the sidebar keeps the friendly team first. */
export function comparison(mode: MatchMode, groups: RosterGroup[], order: "game" | "roster" = "game") {
  const alpha = groups.find(g => g.key === "alpha");
  const bravo = groups.find(g => g.key === "bravo");
  if (!alpha || !bravo) return null;
  const reversed = order === "roster" && groups.indexOf(bravo) < groups.indexOf(alpha);
  const left = reversed ? bravo : alpha;
  const right = reversed ? alpha : bravo;
  const a = left.averageValue, b = right.averageValue;
  const complete = left.count === right.count && left.rated === left.count && right.rated === right.count;
  const share = mode !== "pve" && complete && a != null && b != null ? 1 / (1 + 10 ** ((b - a) / 400)) : null;
  return { left, right, share };
}
