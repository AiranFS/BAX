import type { MatchView } from "./bindings/MatchView";
import type { DockStage } from "./overlay-layout";
import type { OverlayAppearance } from "./settings";

/** 只管理展开状态；手动操作保留到下一阶段，不改变比赛状态或用户偏好。 */
export class OverlayAutomation {
  private identity = "";
  private stage = "";
  readingRoster = false;
  private firstRosterAt: number | null = null;

  update(match: MatchView | null, settings: OverlayAppearance, now: number, dock: DockStage | null = null): boolean | null {
    this.readingRoster = false;
    if (!settings.autoExpand || !match) {
      this.identity = ""; this.stage = "";
      return null;
    }
    const identity = `${match.matchId}:${match.discoveredAt}`;
    const fresh = identity !== this.identity;
    if (fresh) {
      this.identity = identity; this.stage = ""; this.firstRosterAt = null;
    }
    const remaining = match.clock ? match.clock.startAt - now : null;
    const threshold = Math.max(0, Math.min(180, settings.collapseBeforeBattleSecs)) * 1000;
    if (match.rosterKnown && this.firstRosterAt == null) this.firstRosterAt = now;
    // 名单和部署时钟可能在同一份快照里。给名单十秒阅读时间，正式开战仍立即收起。
    const rosterRead = this.firstRosterAt != null && now - this.firstRosterAt >= 10_000;
    this.readingRoster = match.rosterKnown && !rosterRead && (remaining == null || remaining > 0);
    const hasPlayers = match.rosterKnown || match.players.length > 0 || match.connectingNames.length > 0;
    const keepForecast = settings.airPredictionEnabled && !(dock && (match.mode === "custom" || match.mode === "pve"));
    const foldDeployment = match.phase === "deployment" && (remaining == null
      ? dock === "battle" && rosterRead
      : remaining <= 0 || (remaining <= threshold && rosterRead));
    // Rust 的 RoomExited 已把连接改为 disconnected；退出优先于赛后展示。
    const stage = match.connection === "disconnected" ? "left"
      : match.phase === "ended" ? (settings.showPostMatch === false ? "noResult" : dock === "result" ? "summary" : "ended")
      : !keepForecast && (match.phase === "inBattle" || foldDeployment) ? "collapsed"
      : !hasPlayers || match.connection === "reconnecting" ? "waiting"
      : "pregame";
    if (stage === this.stage) return null;
    this.stage = stage;
    if (stage === "left" || stage === "collapsed" || stage === "waiting" || stage === "noResult" || stage === "summary") return false;
    if (stage === "ended") {
      // 重启应用时不重播旧比赛的结束提示。
      return !fresh || (match.endedAt != null && now - match.endedAt < 120_000);
    }
    return true;
  }
}
