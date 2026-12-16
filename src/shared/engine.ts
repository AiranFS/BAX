import { nativeText, type HotkeyError } from "../i18n/feedback";
import { getLocale } from "../i18n";
// 与 Rust 一侧通信。业务状态只在 Rust 里维护，这里只订阅快照、转发命令（ADR-0004）。

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { shallowRef, type ShallowRef } from "vue";
import { snapshotFeed } from "./efficiency";
import type { ReplayLabelColors } from "../replay/theme";

import type { ApiRequestCounts } from "./bindings/ApiRequestCounts";
import type { CareerSummary } from "./bindings/CareerSummary";
import type { MatchJournal } from "./bindings/MatchJournal";
import type { StudyFilter } from "./bindings/StudyFilter";
import type { StudyPage } from "./bindings/StudyPage";
import type { StudyRow } from "./bindings/StudyRow";
import type { HistoryRow } from "./bindings/HistoryRow";
import type { ImportSummary } from "./bindings/ImportSummary";
import type { MatchReportView } from "./bindings/MatchReportView";
import type { MatchDestructions } from "./bindings/MatchDestructions";
import type { MatchReplay } from "./bindings/MatchReplay";
import type { ReplaySceneFile } from "./bindings/ReplaySceneFile";
import type { PlayerDetail } from "./bindings/PlayerDetail";
import type { PlayerHit } from "./bindings/PlayerHit";
import type { PlayerSearchResponse } from "./bindings/PlayerSearchResponse";
import type { PlayerSearchHit } from "./bindings/PlayerSearchHit";
import type { ReminderRule } from "./bindings/ReminderRule";
import type { JsonValue } from "./bindings/serde_json/JsonValue";
import type { Snapshot } from "./bindings/Snapshot";
import type { StrengthRating } from "./bindings/StrengthRating";

export interface AxisDistribution { values: number[]; matches: number; playerGames: number }
export type RadarDistributions = Partial<Record<string, AxisDistribution>>;

const SNAPSHOT_EVENT = "bax://snapshot";
const APP_STATUS_EVENT = "bax://app";

export interface HudCover {
  active: boolean;
  width: number;
  height: number;
}

export type SpecialNotice =
  | { id: string; kind: "release"; title: string; text: string }
  | { id: string; kind: "bans"; players: [number, string][]; checkedAt: number };

export type BanReminder = { id: number; name: string; checkedAt: number | null };
export type DataAction = "open" | "export" | "import" | "relocate";

/** 外壳自己的状态：悬浮窗与快捷键。对应 src-tauri/src/app.rs 的 AppStatus。 */
export interface AppStatus {
  notice: SpecialNotice | null;
  banMonitorEnabled: boolean;
  banMonitorAll: boolean;
  update: {
    currentVersion: string; canInstall: boolean; automatic: boolean; build: string;
    state: string; version: string | null; notes: string | null;
    downloaded: number; total: number | null; message: string;
  };
  overlayVisible: boolean;
  overlayLocked: boolean;
  windowCaptureAvailable: boolean;
  /** 注册失败的快捷键及原因 */
  hotkeyErrors: HotkeyError[];
  dataDir: string;
  /** 诊断日志目录；不写诊断日志时为空 */
  diagDir: string;
  /** 诊断档位被什么锁定（环境变量或启动参数）；没有锁定时为 null */
  diagLockedBy: string | null;
  /** 诊断日志写不了时的原因 */
  diagError: string | null;
}

const { snapshot, accept: acceptSnapshot } = snapshotFeed;
const appStatus = shallowRef<AppStatus | null>(null);
export const archivedReplay = shallowRef<{ matchId: number } | null>(null);
const replayFileDownloads = new Map<number, Promise<void>>();
let subscribed: Promise<void> | null = null;

function replayArchived<T extends ReplaySceneFile | null>(replay: T): T {
  if (replay) archivedReplay.value = { matchId: replay.match };
  return replay;
}

function downloadReplayFile(id: number): Promise<void> {
  const pending = replayFileDownloads.get(id);
  if (pending) return pending;
  const download = invoke<void>("download_replay_file", { id })
    .then(() => { archivedReplay.value = { matchId: id }; })
    .finally(() => { replayFileDownloads.delete(id); });
  replayFileDownloads.set(id, download);
  return download;
}

function subscribe(): Promise<void> {
  subscribed ??= (async () => {
    await listen<Snapshot>(SNAPSHOT_EVENT, (event) => acceptSnapshot(event.payload));
    await listen<AppStatus>(APP_STATUS_EVENT, (event) => {
      appStatus.value = event.payload;
    });
    const [first, status] = await Promise.all([
      invoke<Snapshot>("get_snapshot"),
      invoke<AppStatus>("get_app_status"),
    ]);
    acceptSnapshot(first);
    appStatus.value ??= status;
  })();
  return subscribed;
}

/** 引擎的最新快照。窗口里所有组件共用同一份订阅。 */
export function useSnapshot(): ShallowRef<Snapshot | null> {
  void subscribe();
  return snapshot;
}

/** 外壳的最新状态。 */
export function useAppStatus(): ShallowRef<AppStatus | null> {
  void subscribe();
  return appStatus;
}

export interface SourceCheck {
  name: string;
  available: boolean;
  message: string;
  latencyMs: number;
  checkedAt: number;
  retryAfterSecs: number | null;
}

export const commands = {
  banHistory: () => invoke<BanReminder[]>("ban_history"),
  dataTransfer: (action: DataAction) => invoke<string | null>("data_transfer", { action, english: getLocale() === "en" }),
  setBanMonitor: (enabled: boolean, allBans: boolean) => invoke<void>("set_ban_monitor", { enabled, allBans }),
  openNoticeLink: (url: string) => invoke<void>("open_notice_link", { url }),
  noticePresented: (id: string) => invoke<void>("notice_presented", { id }),
  getGameAutostart: () => invoke<boolean>("get_game_autostart"),
  setGameAutostart: (enabled: boolean) => invoke<void>("set_game_autostart", { enabled }),
  checkDataSources: () => invoke<SourceCheck[]>("check_data_sources"),
  apiRequestCounts: () => invoke<ApiRequestCounts>("api_request_counts"),
  setAutomaticUpdates: (enabled: boolean) => invoke<void>("set_automatic_updates", { enabled }),
  checkUpdate: () => invoke<void>("check_update"),
  installUpdate: () => invoke<void>("install_update"),
  openReleases: () => invoke<void>("open_releases"),
  refreshPlayers: () => invoke<void>("refresh_players"),
  pickLogDir: () => invoke<string | null>("pick_log_dir", { english: getLocale() === "en" }),
  pickLogFiles: (multiple: boolean) => invoke<string[]>("pick_log_files", { multiple, english: getLocale() === "en" }),
  setLogFile: (file: string) => invoke<void>("set_log_file", { file }),
  setLogDir: (dir: string | null) => invoke<void>("set_log_dir", { dir }),
  setReminders: (rules: ReminderRule[]) => invoke<void>("set_reminders", { rules }),
  reserveReminderId: () => invoke<number>("reserve_reminder_id"),
  /** 此刻处于正式开局后多少毫秒，准备阶段里为负数。 */
  calibrate: (elapsedMs: number) => invoke<void>("calibrate", { elapsedMs }),
  setUiSetting: (key: string, value: JsonValue) => invoke<void>("set_ui_setting", { key, value }),
  setOverlayLocked: (locked: boolean) => invoke<void>("set_overlay_locked", { locked }),
  getOverlayViewport: () => invoke<import("./overlay-layout").GameViewport | null>("get_overlay_viewport"),
  resetOverlayDocks: () => invoke<void>("reset_overlay_docks"),
  getOverlayCover: () => invoke<HudCover>("get_overlay_cover"),
  /** 锁按钮的位置，物理像素，相对窗口左上角；锁定后鼠标在这里时仍可点击。 */
  setOverlayHotspot: (
    hotspot: { x: number; y: number; width: number; height: number } | null,
    /** 锁定后同样要能点的其它区域（空军计时） */
    extra: { x: number; y: number; width: number; height: number }[] = [],
  ) => invoke<void>("set_overlay_hotspot", { hotspot, extra }),
  setOverlayVisible: (visible: boolean) => invoke<void>("set_overlay_visible", { visible }),
  /** 按内容调整悬浮窗大小，逻辑像素。开启吸附边缘时外壳保持贴着的边。 */
  fitOverlay: (width: number, height: number, tooltipTop: number | null, dock: import("./overlay-layout").DockPlacement | null = null, tooltipBottom = 0) =>
    invoke<void>("fit_overlay", { width, height, tooltipTop, dock, tooltipBottom }),
  openMainWindow: () => invoke<void>("open_main_window"),
  openBatracePlayer: (id: number) => invoke<void>("open_batrace_player", { id }),
  openBatraceBans: () => invoke<void>("open_batrace_bans"),
  openDiagDir: () => invoke<void>("open_diag_dir"),
  /** 导出诊断包，返回文件路径。 */
  exportDiag: () => invoke<string>("export_diag"),
  /** 前端错误交给 Rust 写进诊断日志（ADR-0007）。 */
  reportUiError: (kind: string, message: string, stack: string | null) =>
    invoke<void>("report_ui_error", { kind, message, stack }),
  /** 长期库里没有这名玩家时为 null。 */
  radarDistributions: () => invoke<RadarDistributions>("radar_distributions"),
  playerFights: (id: number) => invoke<import("./bindings/PlayerFightArchive").PlayerFightArchive>("player_fights", { id }),
  playerOverview: (id: number) => invoke<import("./bindings/PlayerOverview").PlayerOverview>("player_overview", { id }),
  matchTeamOverview: (id: number, choices: import("./bindings/TeamFactionChoices").TeamFactionChoices, history = false) =>
    invoke<import("./bindings/TeamOverview").TeamOverview[]>("match_team_overview", { id, choices, history }),
  maggotScores: (ids: number[]) => invoke<Partial<Record<number, number>>>("maggot_scores", { ids }),
  strengthRatings: (ids: number[]) => invoke<Partial<Record<number, StrengthRating>>>("strength_ratings", { ids }),
  /** 取这名玩家的比赛摘要并重算评级；之后 strengthRatings 的结果也包含这些摘要。 */
  lookupStrength: (id: number) => invoke<StrengthRating | null>("lookup_strength", { id }),
  unitPreferences: (ids: number[]) => invoke<Partial<Record<number, import("./bindings/UnitPreference").UnitPreference>>>("unit_preferences", { ids }),
  syncPlayerFights: (id: number, limit: number) => invoke<import("./bindings/FightSyncSummary").FightSyncSummary>("sync_player_fights", { id, limit }),
  stopPlayerFights: (id: number) => invoke<void>("stop_player_fights", { id }),
  playerDetail: (id: number) => invoke<PlayerDetail | null>("player_detail", { id }),
  /** 默认本机优先，然后按同场次数排序；筛选在分页前执行。 */
  searchPlayers: (query: string, limit = 50, sort = "recent", filter = "all", offset = 0) => invoke<PlayerHit[]>("search_players", { query, limit, sort, filter, offset }),
  searchBatracePlayers: (query: string) => invoke<PlayerSearchResponse>("search_batrace_players", { query }),
  cachedBadgeProfiles: (ids: number[]) => invoke<Record<number, import("./bindings/BadgeProfile").BadgeProfile>>("cached_badge_profiles", { ids }),
  saveBatracePlayer: (hit: PlayerSearchHit) => invoke<void>("save_batrace_player", { hit }),
  rosterTeammates: (owner: number, changes: Record<number, boolean>) => invoke<number[]>("roster_teammates", { owner, changes }),
  /** 内容为空时删除备注。 */
  setPlayerFavorite: (id: number, favorite: boolean) => invoke<void>("set_player_favorite", { id, favorite }),
  setNote: (id: number, body: string) => invoke<void>("set_note", { id, body }),
  refreshPlayer: (id: number) => invoke<void>("refresh_player", { id }),
  /** 比赛记录，新的在前，带战报状态。 */
  studyPage: (filter: Partial<StudyFilter> = {}, limit = 100, offset = 0) =>
    invoke<StudyPage>("study_page", { filter, limit, offset }),
  studyExport: (filter: Partial<StudyFilter> = {}) => invoke<StudyRow[]>("study_export", { filter }),
  careerSummary: (filter: Partial<StudyFilter> = {}) => invoke<CareerSummary>("career_summary", { filter }),
  matchJournal: (id: number) => invoke<MatchJournal>("match_journal", { id }),
  saveMatchJournal: (id: number, journal: MatchJournal) => invoke<MatchJournal>("save_match_journal", { id, journal }),
  matchHistory: (limit = 100, offset = 0, query = "", player: number | null = null) => invoke<HistoryRow[]>("match_history", { limit, offset, query, player }),
  /** 一场比赛的战后分析；还没有战报时为 null。 */
  matchReport: (id: number) => invoke<MatchReportView | null>("match_report", { id }),
  lookupMatchReport: (id: number) => invoke<void>("lookup_match_report", { id }),
  matchDestructions: (id: number) => invoke<MatchDestructions | null>("match_destructions", { id }),
  matchReplay: (id: number) => invoke<MatchReplay | null>("match_replay", { id }),
  replayLabelColors: () => invoke<ReplayLabelColors | null>("replay_label_colors"),
  hasMatchReplay: (id: number) => invoke<boolean>("has_match_replay", { id }),
  /** 本场回放整理成的场景，供回放查看器播放；本机没有回放时为 null。 */
  async replayScene(id: number) {
    // 从正在下载的战报直接进入回放页时，等同一份文件归档后再读。
    await replayFileDownloads.get(id);
    return invoke<ReplaySceneFile | null>("replay_scene", { id });
  },
  importReplay: () => invoke<ReplaySceneFile | null>("import_replay", { english: getLocale() === "en" }).then(replayArchived),
  downloadReplay: (id: number) => invoke<ReplaySceneFile>("download_replay", { id }).then(replayArchived),
  downloadReplayFile,
  locateMatchFile: (id: number) => invoke<{ kind: "gameLog" | "report"; path: string }>("locate_match_file", { id }),
  revealFileLocation: (path: string) => invoke<void>("reveal_file_location", { path }),
  openMatchReportFile: (id: number) => invoke<string>("open_match_report_file", { id }),
  /** 立即去取战报，取不到时按时间表继续等。 */
  dataHealth: () => invoke<import("./bindings/DataHealth").DataHealth>("data_health"),
  retryMissingReports: () => invoke<number>("retry_missing_reports"),
  fetchReport: (id: number) => invoke<void>("fetch_report", { id }),
  /** 省略文件时导入当前目录里的全部游戏日志。 */
  importHistory: (files?: string[]) => invoke<ImportSummary>("import_history", { files }),
};

/** 把命令的失败原因转成一句话。 */
export function errorText(error: unknown): string {
  return nativeText(error instanceof Error ? error.message : String(error));
}
