<script setup lang="ts">
import { compactLabel, tr } from "../i18n/vue";
import { overlayTooltipKey } from "../shared/overlay-tooltip";
import { boardCells, dockSize, dockStage, overlayMode, visibleRows } from "../shared/overlay-layout";
import { useOverlayDock } from "./useOverlayDock";
import DockComparison from "./DockComparison.vue";
import ReplayRoster from "./ReplayRoster.vue";
import PlayerNameHover from "./PlayerNameHover.vue";
import BattleStrip from "./BattleStrip.vue";
import { useBattle, type BattleStatus } from "../shared/battle";
import { alertText } from "../shared/battle-text";
import AirPanel from "./AirPanel.vue";
import { useAir } from "../shared/air";
import { justReady, shortPlane } from "../shared/air-timers";
import { overlayItems, rosterGroups, type RosterGroup, type RosterRow } from "../shared/roster";
import { countryField, movableRosterRow, projectRosterLineup, rosterLineupKey, sideOfTone, type RosterCountry, type RosterMoves } from "../shared/roster-lineup";
import { useRosterLineupAdapter } from "./roster-lineup-adapter";
import { useMemoryPicker } from "./useMemoryPicker";
import type { NameStatus } from "../shared/bindings/NameStatus";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { computed, nextTick, onMounted, onUnmounted, provide, ref, watch } from "vue";

import { commands, errorText, useAppStatus, useSnapshot, type HudCover } from "../shared/engine";
import { count, fetchText, mapLabel, mmss, overlayEncounters, percent, phaseNames, rating, ratio } from "../shared/format";
import { saveSetting, useSetting } from "../shared/settings";
import { useSkin } from "../shared/skin";
import { useNow } from "../shared/useNow";
import { useCurrentReport } from "../shared/useCurrentReport";
import { logStatus, matchModeNames, rosterSummary, waitingSummary } from "../shared/match-presentation";
import AnimatedNumber from "../shared/AnimatedNumber.vue";
import PlayerBadges from "../shared/PlayerBadges.vue";
import UnitPreferenceBadge from "../shared/UnitPreferenceBadge.vue";
import { usePlayerValues } from "../shared/usePlayerValues";
import PlayerRatingBadge from "../shared/PlayerRatingBadge.vue";
import { usePlayerRatings } from "../shared/usePlayerRatings";
import { displaySettings, placement, shown } from "../shared/player-display";
import { OverlayAutomation } from "../shared/overlay-automation";

const snapshot = useSnapshot();
const playerDisplay = computed(() => displaySettings(snapshot.value));
const preferencePlace = computed(() => placement(playerDisplay.value, "overlay", "unitPreference"));
const status = useAppStatus();
useSkin(snapshot);
const appearance = useSetting(snapshot, "ui.overlay");
const capture = useSetting(snapshot, "ui.battle");
// Capability comes from the native build, ahead of any persisted preferences.
const captureAvailable = computed(() => status.value?.windowCaptureAvailable === true);
const captureEnabled = computed(() => captureAvailable.value && capture.value.enabled);
const now = useNow(250);

const replay = computed(() => snapshot.value?.replay ?? null);
const current = computed(() => replay.value ? null : snapshot.value?.current ?? null);
const locked = computed(() => status.value?.overlayLocked ?? false);
const failure = ref<string | null>(null);
const expanded = ref(appearance.value.expanded);
const automaticMotion = ref(false);
function setExpanded(value: boolean, automatic = false) {
  if (expanded.value === value) return;
  automaticMotion.value = automatic;
  expanded.value = value;
}
const automation = new OverlayAutomation();
const { report: result, failure: reportFailure } = useCurrentReport(snapshot, () =>
  replay.value?.matchId ?? (appearance.value.showPostMatch && current.value?.phase === "ended" ? current.value.matchId : null));
const displayMap = computed(() => replay.value
  ? replay.value.map ?? (result.value?.matchId === replay.value.matchId ? result.value.map : null)
  : current.value?.map);
const mode = computed(() => overlayMode(current.value, result.value));
const ratingResults = computed(() => new Map(result.value?.analysis?.players.map(p => [p.id, p]) ?? []));
const selfResult = computed(() => ratingResults.value.get(result.value?.selfId ?? snapshot.value?.selfId ?? -1));
const selfDelta = computed(() => {
  const p = selfResult.value;
  return p?.newRating != null && p.oldRating != null ? p.newRating - p.oldRating : null;
});
const selfKD = computed(() => {
  const p = selfResult.value;
  return p?.destructionScore != null && p.lossesScore != null && p.lossesScore > 0
    ? p.destructionScore / p.lossesScore : null;
});
function deltaFor(id: number | null) {
  if (unrankedResult.value) return null;
  const p = id == null ? null : ratingResults.value.get(id);
  return p?.newRating != null && p.oldRating != null ? p.newRating - p.oldRating : null;
}

// ---------------------------------------------------------------- 计时

const elapsed = computed(() => {
  const clock = current.value?.clock;
  return clock ? now.value - clock.startAt : null;
});

const timer = computed(() => {
  const m = current.value;
  if (!m) return "";
  if (m.phase === "ended") return tr("已结束");
  if (elapsed.value == null) return m.rejoined ? tr("未校准") : "";
  return elapsed.value < 0 ? tr("准备 {0}", mmss(-elapsed.value)) : mmss(elapsed.value);
});
const countingDown = computed(() => (elapsed.value ?? 0) < 0);

/** 下一条还没到点的提醒。 */
const pendingReminders = computed(() => (snapshot.value?.reminders ?? [])
  .flatMap(r => r.enabled && r.outcome == null && r.fireAt != null ? [{ label: r.label, fireAt: r.fireAt }] : [])
  .sort((a, b) => a.fireAt - b.fireAt));
const nextReminder = computed(() => replay.value ? null : pendingReminders.value.find(r => r.fireAt > now.value));
const reminderTime = computed(() => nextReminder.value ? mmss(nextReminder.value.fireAt - now.value) : "");

/** 15 秒内刚触发的提醒。 */
const activeAlert = computed(() => {
  const alert = snapshot.value?.alert;
  if (!alert || alert.matchId !== current.value?.matchId) return null;
  return now.value - alert.at < 15_000 ? alert : null;
});

// ---------------------------------------------------------------- 队伍

function beforeRating(p: RosterRow): number | null {
  return (p.id != null ? ratingResults.value.get(p.id)?.oldRating : null) ?? p.profile?.rating ?? null;
}
const lineupKey = computed(() => rosterLineupKey(current.value, !!snapshot.value?.log.selectedFile));
const memoryKey = computed(() => {
  const m = current.value;
  return m && !snapshot.value?.log.selectedFile && !replay.value && (m.connection === "connected" || m.phase === "ended") &&
    (!m.rosterKnown || m.selfTeam === "alpha" || m.selfTeam === "bravo") ? `${m.matchId}:${m.discoveredAt}` : "";
});
const lineupAdapter = useRosterLineupAdapter(lineupKey, current, computed(() => snapshot.value?.selfId ?? null),
  err => { failure.value = errorText(err); }, undefined, memoryKey);
const teams = computed(() => rosterGroups(current.value, memoryKey.value ? lineupAdapter.remembered.value : undefined)
  .map(g => {
    const values = g.players.flatMap(p => beforeRating(p) != null ? [beforeRating(p)!] : []);
    return { ...g, rated: values.length, averageValue: values.length ? values.reduce((a, b) => a + b, 0) / values.length : null };
  }));

/**
 * 名单排成一个列表：标题、玩家和只有昵称的连接都是其中一行，分队时已有的行滑到新位置。
 * 同一批新出现的行错开进场。延迟在行第一次出现时定下、之后不变：改动播放中的延迟会让动画跳帧。
 */
const staggers = new Map<string, number>();
const automaticItems = computed(() => overlayItems(current.value, teams.value));
const lineupAvailable = computed(() => !!lineupKey.value && automaticItems.value.some(i => i.kind === "player"));
const canEditTeam = computed(() => !!memoryKey.value && automaticItems.value.some(i => i.kind === "player"));
const editing = ref(false);
const activeLineup = lineupAdapter.applied;
const ownCountryKey = computed(() => {
  const id = snapshot.value?.selfId ?? current.value?.players.find(p => p.isSelf)?.id;
  return id ? `ui.allyCountry.${id}` : "";
});
const ownCountry = computed(() => {
  const v = snapshot.value?.ui[ownCountryKey.value];
  return v === "us" || v === "ru" ? v : null;
});
// Keep the last live enemy choice with this match when the forecast engine detaches.
const resultEnemy = ref<{ key: string; country: RosterCountry }>({ key: "", country: null });
watch([lineupKey, () => activeLineup.value.enemyCountry], ([key, country]) => {
  if (key) resultEnemy.value = { key, country };
}, { immediate: true });
async function saveChecks(moves: RosterMoves) {
  if (current.value?.rosterKnown || !lineupKey.value) return lineupAdapter.saveMemory(moves);
  const applied = lineupAdapter.applied.value;
  const sides = { ...applied.sides, ...moves.sides }, names = { ...applied.names, ...moves.names };
  for (const [id, side] of Object.entries(moves.sides)) if (side === "enemy") delete sides[+id];
  for (const [name, side] of Object.entries(moves.names)) if (side === "enemy") delete names[name];
  await lineupAdapter.commit(lineupKey.value, { ...applied, allyCountry: ownCountry.value, sides, names }, moves);
}
const picker = useMemoryPicker(memoryKey, current, lineupAdapter.remembered, saveChecks, lineupAdapter.pending);
const { saving, resolved: memoryMoves } = picker;
async function toggleCheck(row: number | string) {
  picker.toggle(row);
  try { await picker.save(); } catch (error) { picker.close(); throw error; }
}
const changingCountry = ref(false);
async function setCountry(tone: RosterGroup["tone"], country: RosterCountry) {
  const side = sideOfTone(tone);
  if (!side || !memoryKey.value || changingCountry.value || saving.value) return;
  changingCountry.value = true;
  try {
    if (side === "ally" && ownCountryKey.value) {
      await commands.setUiSetting(ownCountryKey.value, country);
    } else if (!lineupKey.value && side === "enemy") {
      resultEnemy.value = { key: memoryKey.value, country };
    } else if (lineupKey.value) {
      await lineupAdapter.commit(lineupKey.value, { ...activeLineup.value, allyCountry: ownCountry.value, [countryField(side)]: country }, { sides: {}, names: {} });
    }
  } finally { changingCountry.value = false; }
}
watch(memoryKey, () => { editing.value = false; });
const countries: RosterCountry[] = [null, "us", "ru"];
const countryLabel = (c: RosterCountry) => c === "us" ? tr("美军") : c === "ru" ? tr("俄军") : tr("未知");
const teamCountry = (tone: RosterGroup["tone"]) => {
  const side = sideOfTone(tone);
  if (side === "ally" && ownCountryKey.value) return ownCountry.value;
  if (side === "enemy" && !lineupKey.value) return resultEnemy.value.key === memoryKey.value ? resultEnemy.value.country : null;
  return side ? activeLineup.value[countryField(side)] : null;
};
watch(expanded, open => { if (!open) editing.value = false; });
const items = computed(() => {
  const projected = lineupAvailable.value ? projectRosterLineup(current.value, automaticItems.value, activeLineup.value, editing.value, lineupAdapter.remembered.value) : automaticItems.value;
  const list = visibleRows(projected, !!dock.value && !!current.value?.rosterKnown);
  const live = new Set(list.map(item => item.key));
  for (const key of [...staggers.keys()]) if (!live.has(key)) staggers.delete(key);
  let fresh = 0;
  for (const item of list) {
    if (!staggers.has(item.key)) staggers.set(item.key, item.kind === "head" ? 0 : Math.min(fresh++, 11) * 42);
  }
  return list;
});
/** 已有相遇记录时可立即显示次数，其余数据随资料到达更新。 */
function statsReady(p: RosterRow) {
  return p.encounters.total > 0 || p.profile != null || p.fetch.state === "failed" || (!!current.value?.rosterKnown && p.fetch.state === "idle");
}
const pendingLabels: Record<NameStatus, string> = {
  get searching() { return tr("查询中"); }, get missing() { return tr("未找到"); }, get unavailable() { return tr("查询失败"); },
};

/**
 * 行换位时滑过去而不是跳过去：分队、推测同队，或上方多出一行备注，都是同一批行换了位置。
 * 只在名单或行内情报变化时量更新前后的位置，计时和提示卡更新不参与。进出场的行自己有高度过渡，
 * 渲染当下不占位移，所以这里只会动到真正换了位置的行。
 * 没有用 TransitionGroup 自带的换位：它按屏幕坐标算位移，面板缩放不是 100% 时会算偏。
 */
const roster = ref<{ $el: HTMLElement } | null>(null);
function measureRows(list: HTMLElement) {
  const tops = new Map<string, number>();
  const origin = list.getBoundingClientRect().top;
  for (const row of list.children as HTMLCollectionOf<HTMLElement>) {
    if (row.dataset.key) tops.set(row.dataset.key, row.getBoundingClientRect().top - origin);
  }
  return tops;
}
async function animateRosterChanges() {
  const list = roster.value?.$el;
  if (!list || !expanded.value || !appearance.value.animations || window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  const rowTops = measureRows(list);
  await nextTick();
  if (roster.value?.$el !== list) return;
  const tops = measureRows(list);
  // 量到的是屏幕像素，写进样式的是缩放前的像素。
  const zoom = (list as HTMLElement & { currentCSSZoom?: number }).currentCSSZoom || 1;
  for (const row of list.children as HTMLCollectionOf<HTMLElement>) {
    const before = rowTops.get(row.dataset.key ?? "");
    const after = tops.get(row.dataset.key ?? "");
    if (before == null || after == null || Math.abs(before - after) < 1) continue;
    const from = `translateY(${(before - after) / zoom}px)`;
    // 分队时多行同时换位，途中会互相穿过。跨得远的行在途中压暗一下，交叠的文字就不抢眼。
    const far = Math.abs(before - after) / zoom > row.offsetHeight * 1.5;
    row.animate(far
      ? [{ transform: from, opacity: 1 }, { opacity: 0.2, offset: 0.12 }, { opacity: 0.2, offset: 0.3 }, { transform: "translateY(0)", opacity: 1 }]
      : [{ transform: from }, { transform: "translateY(0)" }],
      { duration: 460, easing: "cubic-bezier(.16, 1, .3, 1)" });
  }
}

const preferences = usePlayerValues(() => shown(snapshot.value, "overlay", "unitPreference")
  ? teams.value.flatMap(group => group.players.map(p => p.id)) : [], commands.unitPreferences);
const playerRatings = usePlayerRatings("overlay", () => teams.value.flatMap(group => group.players.map(p => p.id)),
  // 评级用到生涯统计：名单上的资料陆续取回后重算。
  () => current.value?.players.map(p => p.profileFetchedAt ?? 0).join(","));

/**
 * 收起时的双色计量条：按 ELO 的期望得分公式，由两队均分差算出左边一队的胜率，
 * E = 1 / (1 + 10^((右 − 左) / 400))。均分只算有 ELO 的玩家。
 */
const meter = computed(() => {
  if (!current.value?.rosterKnown) return null;
  const [left, right] = teams.value.filter(g => g.key !== "spectators");
  if (!left || !right) return null;
  const a = left.averageValue;
  const b = right.averageValue;
  if (a == null || b == null) return { left, right, share: 0.5, known: false, title: "" };
  const share = 1 / (1 + 10 ** ((b - a) / 400));
  const diff = Math.round(a - b);
  const title = [
    tr("{0}胜率 {1}，{2}胜率 {3}（按 ELO 均分差估算）", left.title, percent(share), right.title, percent(1 - share)),
    tr("均分差 {0}{1}", diff > 0 ? "+" : "", diff),
    tr("有 ELO 的玩家：{0} {1}/{2}，{3} {4}/{5}", left.title, left.rated, left.count, right.title, right.rated, right.count),
  ].join("\n");
  return { left, right, share, known: true, title };
});

/**
 * 展开时胜率不和名单抢时间：等参赛玩家的资料请求都有了结果再从名单下方滑出，
 * 有人迟迟取不到时最多等四秒。一场比赛只滑出一次，之后只更新数字。
 */
const oddsShown = ref(false);
const meterDropping = ref(false);
let oddsFor = "";
let rosterSeenAt: number | null = null;
let dropTimer = 0;
let mounted = false;
watch([current, now, meter], () => {
  const m = current.value;
  const identity = m ? `${m.matchId}:${m.discoveredAt}` : "";
  if (identity !== oddsFor || !m?.rosterKnown) {
    oddsFor = identity;
    rosterSeenAt = null;
    oddsShown.value = false;
  }
  if (!m?.rosterKnown) return;
  rosterSeenAt ??= now.value;
  if (oddsShown.value || !meter.value?.known) return;
  const waiting = m.players.some(p => p.team !== "spectators" && (p.fetch.state === "queued" || p.fetch.state === "fetching"));
  if (waiting && now.value - rosterSeenAt < 4000) return;
  oddsShown.value = true;
  // 应用启动时比赛已在进行：直接显示，不补播滑出。
  if (mounted && expanded.value) {
    meterDropping.value = true;
    clearTimeout(dropTimer);
    dropTimer = window.setTimeout(() => { meterDropping.value = false; }, 900);
  }
}, { immediate: true });
/** 滑出前计量条停在正中，出现时再滑向实际胜率。 */
const barShare = computed(() => meter.value && (oddsShown.value || !expanded.value) ? meter.value.share : 0.5);

const postMatch = computed(() => current.value?.phase === "ended" && appearance.value.showPostMatch);
const outcome = computed(() => {
  const report = result.value;
  if (!postMatch.value || !report) return null;
  if (report.isDraw) return { label: tr("平局"), tone: "draw", winner: null };
  const winner = report.analysis?.winner;
  if (winner !== "alpha" && winner !== "bravo") return null;
  const team = current.value?.selfTeam ?? report.selfTeam;
  if (team === "alpha" || team === "bravo") {
    const won = team === winner;
    return { label: won ? tr("胜利") : tr("失败"), tone: won ? "gain" : "loss", winner };
  }
  return { label: tr("{0}获胜", winner === "alpha" ? "Alpha" : "Bravo"), tone: winner, winner };
});
// The header also works with a partial roster. Only resolve the bar when both sides are placed.
const settled = computed(() => {
  const o = outcome.value, m = meter.value;
  if (!o || !m || expanded.value) return null;
  return o.winner == null ? 0.5 : o.winner === m.left.key ? 1 : o.winner === m.right.key ? 0 : null;
});

// 对局进行中读到计分 HUD 时，战况条顶替胜率条；HUD 消失后换回来。
const battleStatus = useBattle(captureAvailable);
const battle = computed(() => captureEnabled.value ? battleStatus.value : null);
// 收起的过程中仍要有内容可画，所以留着最后一次的读数。
const lastBattle = ref<BattleStatus | null>(null);
watch(battle, (status) => { if (status) lastBattle.value = status; }, { immediate: true });
/**
 * 开局：整个部署期，加开战后的头一分钟。胜率条在这段时间里显示，之后收起。
 * 开战后的时间以计分栏为准（整场 45 分钟倒数），读不到计分栏时用日志推算的开战时刻。
 */
const OPENING_SECS = 60;
const opening = computed(() => {
  const m = current.value;
  if (!m || m.phase === "ended") return false;
  if (m.phase === "deployment") return true;
  if (battle.value) return battle.value.remaining >= 45 * 60 - OPENING_SECS;
  return m.phase === "inBattle" && (elapsed.value == null || elapsed.value <= OPENING_SECS * 1000);
});
// 读到计分栏之后战况顶替胜率条；开局这一段两样都留着。
const meterVisible = computed(() => (current.value?.phase === "ended" || !battle.value || opening.value) && (!expanded.value || oddsShown.value));
const floatingAlerts = computed(() => battle.value?.alerts ?? []);

// 顶部原版 HUD 覆盖模式：按 622×115 基准帧自适应等比缩放以完整覆盖原版顶部计分栏，背景自动 100% 不透明，不锁死位置。
const BASE_COVER_WIDTH = 622;
const cover = ref<HudCover>({ active: false, width: 0, height: 0 });
const hudCover = computed(() => current.value?.phase !== "ended" && captureEnabled.value && cover.value.active && appearance.value.coverTopHud && battle.value != null);
const readingRoster = ref(false);
const stage = computed(() => dockStage(current.value, appearance.value, !snapshot.value || !!replay.value || !!snapshot.value.log.selectedFile, hudCover.value, readingRoster.value));
const { dock, dpr } = useOverlayDock(stage, () => { lastSize = ""; relayout(); });
// Use the same idle bar at the saved desktop position before the game starts.
const menu = computed(() => stage.value === "menu");
const menuOpen = ref(false);
watch(menu, () => { menuOpen.value = false; });
const menuLog = computed(() => logStatus(snapshot.value?.log));
const enabledAlerts = computed(() => snapshot.value?.reminders.filter(r => r.enabled) ?? []);
// The loading screen uses A/B; in combat and results the friendly team is on the left.
const firstSide = computed(() => dock.value?.stage !== "briefing" && current.value?.selfTeam === "bravo" ? "bravo" : "alpha");
const cells = computed(() => dock.value && !menu.value && current.value?.rosterKnown
  && (expanded.value || dock.value.stage === "briefing") ? boardCells(items.value, firstSide.value) : null);
const layout = computed(() => dock.value ? dockSize(dock.value, !!cells.value, dpr.value, appearance.value) : null);
const summaryStrip = computed(() => !!dock.value && !menu.value && !postMatch.value && !editing.value &&
  current.value?.rosterKnown && (cells.value && dock.value.stage === "briefing" ||
    !expanded.value && teams.value.some(t => t.key === "alpha" || t.key === "bravo")));
const selfName = computed(() => current.value?.players.find(p => p.isSelf)?.name ?? snapshot.value?.persona);
const matchContext = computed(() => {
  const m = current.value;
  if (!m) return "";
  if (dock.value && mode.value === "pve" && m.rosterKnown) {
    const humans = m.players.filter(p => p.team === "alpha" || p.team === "bravo").length;
    return "PvE · " + tr("{0} 人", humans);
  }
  return rosterSummary(m, result.value) || waitingSummary(m) || (dock.value ? matchModeNames[m.mode] : "");
});
const shortContext = computed(() => {
  const m = current.value;
  if (!m?.rosterKnown || dock.value?.stage !== "battle" || m.mode === "pve") return matchContext.value;
  return `${matchModeNames[m.mode]} · ${m.players.filter(p => p.team === "alpha").length}v${m.players.filter(p => p.team === "bravo").length}`;
});
const unrankedResult = computed(() => (dock.value?.stage === "result" || menu.value) && (mode.value === "custom" || mode.value === "pve"));
const phaseText = computed(() => {
  if (replay.value) return tr("回放");
  if (postMatch.value) return outcome.value?.label ?? (unrankedResult.value ? tr("已结束") : tr("等待赛果"));
  return current.value ? phaseNames[current.value.phase] : "BAX";
});
const clockText = computed(() => {
  if (replay.value) return `#${replay.value.matchId}`;
  if (dock.value?.stage !== "battle") return timer.value;
  return elapsed.value == null ? tr("未校准") : mmss(Math.abs(elapsed.value));
});

watch(() => appearance.value.expanded, value => setExpanded(value));
let replayId: number | null = null;
let beforeReplay = false;
watch([current, replay, appearance, now, dock], () => {
  if (replay.value) {
    if (replayId == null) beforeReplay = expanded.value;
    if (replayId !== replay.value.matchId && appearance.value.autoExpand) setExpanded(true, true);
    replayId = replay.value.matchId;
    return;
  }
  if (replayId != null) {
    replayId = null;
    setExpanded(appearance.value.autoExpand ? beforeReplay : appearance.value.expanded);
  }
  const next = automation.update(current.value, appearance.value, now.value, dock.value?.stage);
  readingRoster.value = automation.readingRoster;
  if (next != null) setExpanded(next, true);
}, { immediate: true });

const hudZoom = computed(() => (hudCover.value && cover.value.width > 0
  ? cover.value.width / BASE_COVER_WIDTH
  : layout.value?.zoom ?? appearance.value.scale));
watch([hudCover, hudZoom], async () => { await nextTick(); relayout(); });

// 空军计时：部署阶段和对局中显示。内容和计时都由外壳给出。
const airStatus = useAir();
const air = computed(() => appearance.value.airPredictionEnabled ? airStatus.value : null);
const airBox = ref<HTMLElement | null>(null);
const forecastEligible = computed(() => current.value?.mode === "ranked" || current.value?.mode === "unknown");
const airShown = computed(() => {
  const m = current.value;
  return !!air.value && !!m && !replay.value && !snapshot.value?.log.selectedFile && (forecastEligible.value || captureEnabled.value) && m.connection === "connected" && (m.phase === "deployment" || m.phase === "inBattle" || (forecastEligible.value && m.players.length > 0 && (m.phase === "waitingRoom" || m.phase === "loading")));
});
watch(airShown, async () => { await nextTick(); reportHotspot(); });

const airMatchKey = computed(() => current.value ? `${current.value.matchId}:${current.value.discoveredAt}` : "");
const airPost = computed(() => current.value?.phase === "inBattle" || (current.value?.phase === "deployment" && elapsed.value != null && elapsed.value >= 0));
const readyNotes = computed(() => airShown.value && captureEnabled.value
  ? justReady(air.value?.own ?? [], now.value).map(card => ({ key: card.key, text: tr("{0} 就绪", shortPlane(card.name)) }))
  : []);

const emptyText = computed(() => {
  const log = snapshot.value?.log;
  const state = logStatus(log);
  if (state.needsDirectory) return tr("{0} 可在主窗口选择目录。", state.text);
  return log?.ready ? tr("等待进入对局") : state.text;
});

function playerTitle(p: RosterRow): string {
  const parts: string[] = [];
  if (p.note) parts.push(tr("备注：{0}", p.note));
  if (p.logName && p.logName !== p.name) parts.push(tr("日志名 {0}", p.logName));
  const e = p.encounters;
  if (e.total > 0) parts.push(tr("以前同场 {0} 次（队友 {1}，对手 {2}）", e.total, e.asTeammate, e.asOpponent));
  if (p.profile && !p.profileCurrent) parts.push(tr("资料不是这场比赛取得的"));
  const state = fetchText(p.fetch);
  if (state) parts.push(state);
  const result = p.id != null ? ratingResults.value.get(p.id) : null;
  if (result?.oldRating != null && result.newRating != null) parts.push(tr("赛前 ELO {0} → 赛后 {1}", rating(result.oldRating), rating(result.newRating)));
  return parts.join("\n");
}

// ---------------------------------------------------------------- 操作

async function run(action: () => Promise<void>) {
  failure.value = null;
  try {
    await action();
  } catch (error) {
    failure.value = errorText(error);
  }
}

const toggleAir = async () => {
  await run(() => saveSetting(appearance.value, "ui.overlay", { airMinimized: !appearance.value.airMinimized }));
  // 面板的高度是过渡着变的：等它停下来再报一次可点区域。
  window.setTimeout(reportHotspot, 450);
};
// 对局中的布局：侧栏，或盖住游戏顶部计分栏的横条。设置页最上方是同一个开关。
const toggleLayout = () => run(() => saveSetting(appearance.value, "ui.overlay", { coverTopHud: !appearance.value.coverTopHud }));
const toggleExpanded = () => {
  setExpanded(!expanded.value);
  return run(() => saveSetting(appearance.value, "ui.overlay", { expanded: expanded.value }));
};

// ---------------------------------------------------------------- 锁定后锁按钮仍可点

// 锁定时窗口整体鼠标穿透。外壳轮询鼠标位置，鼠标落在这里报告的锁按钮上时暂时不穿透，
// 并用事件告诉页面显示悬停样式：恢复穿透后页面收不到鼠标离开，`:hover` 会卡住。
const lockButton = ref<HTMLElement | null>(null);
const lockHot = ref(false);
let lastHotspot = "";

function reportHotspot() {
  const scale = window.devicePixelRatio || 1;
  const physical = (rect: DOMRect) => ({ x: rect.left * scale, y: rect.top * scale, width: rect.width * scale, height: rect.height * scale });
  const rect = lockButton.value?.getBoundingClientRect();
  const hotspot = rect ? physical(rect) : null;
  const extra: { x: number; y: number; width: number; height: number }[] = [];
  const pushEl = (el: Element | null | undefined) => {
    const r = el?.getBoundingClientRect();
    if (r && r.height > 4 && r.width > 4) extra.push(physical(r));
  };
  if (airShown.value && !airBox.value?.closest("[inert]")) {
    pushEl(airBox.value?.querySelector(".air-toggle"));
    airBox.value?.querySelectorAll(".air-action").forEach(el => { if (!el.closest("[inert]")) pushEl(el); });
  }
  if (expanded.value && memoryKey.value) {
    panel.value?.querySelectorAll("[data-lineup-action]").forEach(el => pushEl(el));

  }
  if (hudCover.value) {
    pushEl(panel.value?.querySelector(".cover-air"));
    pushEl(panel.value?.querySelector(".cover-expand"));
  }
  if (dock.value || menu.value) pushEl(panel.value?.querySelector(".dock-expand"));
  if (menu.value) pushEl(panel.value?.querySelector(".menu-main"));
  const key = JSON.stringify([hotspot, extra]);
  if (key === lastHotspot) return;
  lastHotspot = key;
  commands.setOverlayHotspot(hotspot, extra).catch(() => {
    lastHotspot = "";
  });
}

watch(locked, async () => {
  lockHot.value = false;
  await nextTick();
  reportHotspot();
});

// ---------------------------------------------------------------- 窗口大小跟随内容

const root = ref<HTMLElement | null>(null);
const panel = ref<HTMLElement | null>(null);
let observer: ResizeObserver | null = null;
let lastSize = "";
const tipTop = ref(0);
let tipBottom = 0;
let tipOpen = false;
let baseScreenTop = 0;
let tipWorkHeight = screen.availHeight;
let fitting = false;
let fitPending = false;

provide(overlayTooltipKey, {
  bounds() {
    const rect = panel.value!.getBoundingClientRect();
    const monitorTop = (screen as Screen & { availTop?: number }).availTop ?? 0;
    if (!tipOpen) {
      const game = dock.value?.viewport;
      baseScreenTop = window.screenY + rect.top - (game ? game.y / dpr.value : monitorTop);
      tipWorkHeight = game ? game.height / dpr.value : screen.availHeight;
    }
    return { width: rect.width, height: tipWorkHeight, panelTop: rect.top, originTop: rect.top - tipTop.value, panelLeft: rect.left,
      panelHeight: rect.height, screenTop: baseScreenTop };
  },
  fit(top, bottom) {
    if (tipOpen && tipTop.value === top && tipBottom === bottom && lastSize) return;
    tipOpen = true;
    tipTop.value = top;
    tipBottom = bottom;
    void fitWindow();
  },
  release() {
    tipOpen = false;
    tipTop.value = 0;
    tipBottom = 0;
    void fitWindow();
  },
});
let layoutFrame = 0;

const workArea = ref({ width: screen.availWidth, height: screen.availHeight });
function onWindowResize() {
  if (workArea.value.width !== screen.availWidth || workArea.value.height !== screen.availHeight) {
    workArea.value = { width: screen.availWidth, height: screen.availHeight };
  }
  reportHotspot();
}

async function fitWindow() {
  if (fitting) {
    fitPending = true;
    return;
  }
  const el = root.value ?? panel.value;
  if (!el || !snapshot.value) return;
  const rect = el.getBoundingClientRect();
  const width = Math.ceil(rect.width);
  const height = Math.ceil(rect.height + tipTop.value + tipBottom);
  const inset = tipOpen ? tipTop.value : null;
  // A stage, monitor or client move can change the anchor without changing content size.
  const key = JSON.stringify([width, height, inset, dock.value, tipBottom, dpr.value]);
  if (key === lastSize || width === 0 || height === 0) return;
  lastSize = key;
  // 由外壳改大小：开启吸附边缘时要和位置一起算（贴着下边展开时保持贴边）
  fitting = true;
  try {
    await commands.fitOverlay(width, height, inset, dock.value, tipBottom);
  } catch {
    lastSize = "";
  } finally {
    fitting = false;
    if (fitPending) {
      fitPending = false;
      void fitWindow();
    }
  }
}

function relayout() {
  fitWindow();
  reportHotspot();
}

let unlistenHover: (() => void) | null = null;
// Read the opt-in capability after the asynchronous app status arrives.
watch(captureAvailable, (available, _, cleanup) => {
  if (!available) return;
  let active = true;
  const stop = getCurrentWebviewWindow().listen<HudCover>("bax://overlay-cover", event => {
    if (active) cover.value = event.payload;
  });
  void commands.getOverlayCover().then(initial => { if (active) cover.value = initial; }).catch(() => {});
  cleanup(() => { active = false; void stop.then(unlisten => unlisten()); });
}, { immediate: true });

onMounted(async () => {
  mounted = true;
  observer = new ResizeObserver(() => { cancelAnimationFrame(layoutFrame); layoutFrame = requestAnimationFrame(relayout); });
  if (root.value) observer.observe(root.value);
  else if (panel.value) observer.observe(panel.value);
  // 换到缩放比例不同的显示器时 devicePixelRatio 会变
  window.addEventListener("resize", onWindowResize);
  const win = getCurrentWebviewWindow();
  unlistenHover = await win.listen<boolean>("bax://overlay-lock-hover", (event) => {
    lockHot.value = event.payload;
  });

});
onUnmounted(() => {
  clearTimeout(dropTimer);
  observer?.disconnect();
  cancelAnimationFrame(layoutFrame);
  window.removeEventListener("resize", onWindowResize);
  unlistenHover?.();
});
watch(items, animateRosterChanges);
watch([items, editing, expanded, lineupAvailable], () => reportHotspot(), { flush: "post" });
watch([appearance, dock, dpr], relayout, { flush: "post" });
</script>

<template>
  <div
    ref="root"
    class="overlay-root"
    :style="{
      zoom: hudZoom,
      width: (hudCover ? BASE_COVER_WIDTH : layout?.width ?? Math.min(appearance.width, workArea.width / appearance.scale)) + 'px',
    }"
  >
  <div
    ref="panel"
    @scroll.passive="reportHotspot"
    class="panel"
    :data-dock="menu ? 'menu' : dock?.stage"
    :class="{ paired: cells, 'show-deltas': postMatch && !unrankedResult, strip: summaryStrip, folded: !expanded, unlocked: !locked, 'hud-cover': hudCover, alerting: activeAlert, 'automatic-motion': automaticMotion, 'no-motion': !appearance.animations }"
    :data-tauri-drag-region="hudCover && !locked ? '' : undefined"
    :style="{
      '--bax-opacity': hudCover ? 1 : appearance.opacity,
      '--bax-fade-position': `${hudCover ? 0 : appearance.fadePosition * 100}%`,
      '--bax-edge-opacity': hudCover ? 1 : appearance.opacity * appearance.fadeEndOpacity,
      '--bax-cover-height': hudCover && cover.height ? `${cover.height / hudZoom}px` : undefined,
      top: tipTop / hudZoom + 'px',
      maxHeight: (layout?.maxHeight ?? workArea.height / hudZoom) + 'px',
    }"
  >
    <div v-if="hudCover" class="cover-tools">
      <button v-if="airShown" class="cover-air" :class="{ open: !appearance.airMinimized }" :title="appearance.airMinimized ? tr('展开空军面板') : tr('收起空军面板')" :aria-expanded="!appearance.airMinimized" @click="toggleAir">{{ tr("空") }}</button>
      <button class="cover-expand" :title="expanded ? tr('收起名单') : tr('展开名单')" :aria-expanded="expanded" @click="toggleExpanded">
        <svg viewBox="0 0 16 16" aria-hidden="true">
          <path class="expand-chevron" :class="{ expanded }" d="M3.5 6L8 10.5L12.5 6" />
        </svg>
      </button>
      <button v-if="captureAvailable && !locked" :title="appearance.coverTopHud ? tr('对局中的布局：顶部计分栏。点击改为侧栏') : tr('对局中的布局：侧栏。点击改为顶部计分栏')" :aria-pressed="appearance.coverTopHud" @click="toggleLayout">
        <svg viewBox="0 0 16 16" aria-hidden="true"><rect x="2.5" y="3" width="11" height="10" rx="1.5" /><path :d="appearance.coverTopHud ? 'M2.5 6.5h11' : 'M9.5 3v10'" /></svg>
      </button>
      <button v-if="!locked" :title="tr('打开主窗口')" @click="run(commands.openMainWindow)">
        <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3 4.5h10M3 8h10M3 11.5h10" /></svg>
      </button>
      <button
        ref="lockButton"
        :class="{ hot: lockHot }"
        :title="locked ? tr('解锁：可以拖动、点击') : tr('锁定：鼠标穿透到游戏')"
        @click="run(() => commands.setOverlayLocked(!locked))"
      >
        <svg viewBox="0 0 16 16" aria-hidden="true">
          <rect x="3.5" y="7.25" width="9" height="6.25" rx="1.5" />
          <path :d="locked ? 'M5.5 7.25V5.5a2.5 2.5 0 0 1 5 0v1.75' : 'M5.5 7.25V5.5a2.5 2.5 0 0 1 4.85-.85'" />
        </svg>
      </button>
      <button v-if="!locked" :title="tr('隐藏')" @click="run(() => commands.setOverlayVisible(false))">
        <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4.5 4.5l7 7M11.5 4.5l-7 7" /></svg>
      </button>
    </div>

    <header v-if="!hudCover" :data-tauri-drag-region="locked ? undefined : ''">
      <template v-if="menu">
        <button class="menu-main" :title="tr('打开主窗口')" @click="run(commands.openMainWindow)">
          <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M1 4l9 5 9-5M1 10l9 5 9-5" /></svg>BAX
        </button>
        <span class="menu-status" role="status" :class="{ warn: menuLog.needsDirectory, ready: snapshot?.log.ready }"
          :title="emptyText" :data-tauri-drag-region="locked ? undefined : ''">
          {{ menuLog.needsDirectory ? tr("请检查日志目录") : emptyText }}
        </span>
      </template>
      <DockComparison v-else-if="summaryStrip" :groups="teams" :mode="mode" :first="firstSide"
        :animations="appearance.animations" :footer="expanded" :locked="locked" :context="shortContext" />
      <template v-else>
      <span class="phase" :class="[current?.phase, outcome && 'verdict', outcome?.tone]" :data-tauri-drag-region="locked ? undefined : ''">
        {{ phaseText }}
      </span>
      <span v-if="dock && !postMatch" class="context" :title="matchContext" :data-tauri-drag-region="locked ? undefined : ''">{{ shortContext }}</span>
      <span v-if="dock?.stage !== 'battle'" class="map" :title="displayMap ? mapLabel(displayMap) : undefined" :data-tauri-drag-region="locked ? undefined : ''">{{ dock && postMatch && !expanded && selfName ? selfName : displayMap ? mapLabel(displayMap) : "" }}</span>
      <span v-if="current?.phase !== 'ended'" class="timer num" :class="{ countdown: countingDown, 'replay-id': !!replay }">{{ clockText }}</span>
      </template>
      <span class="tools">
        <button v-if="menu" class="dock-expand" :aria-expanded="menuOpen" :title="menuOpen ? tr('收起') : tr('展开')" @click="menuOpen = !menuOpen">
          <svg viewBox="0 0 16 16" aria-hidden="true"><path class="expand-chevron" :class="{ expanded: menuOpen }" d="M3.5 6L8 10.5L12.5 6" /></svg>
        </button>
        <template v-else>
        <button v-if="dock && expanded && canEditTeam" data-lineup-action class="edit" :aria-expanded="editing" :title="editing ? tr('完成') : tr('编辑队伍')" @click="editing = !editing">
          <svg viewBox="0 0 16 16" aria-hidden="true">
            <path :d="editing ? 'M3 8l3 3 7-7' : 'M2 14l.8-3.6L11.4 2l2.6 2.6L5.6 13.2z M9.6 3.8l2.6 2.6'" />
          </svg>
        </button>
        <button v-if="!locked || dock" class="dock-expand" :title="expanded ? tr('收起') : tr('展开')" :aria-expanded="expanded" @click="toggleExpanded">
          <svg viewBox="0 0 16 16" aria-hidden="true">
            <path class="expand-chevron" :class="{ expanded: dock?.stage === 'result' ? !expanded : expanded }" d="M3.5 6L8 10.5L12.5 6" />
          </svg>
        </button>
        <template v-if="!locked">
          <button v-if="captureAvailable" :title="appearance.coverTopHud ? tr('对局中的布局：顶部计分栏。点击改为侧栏') : tr('对局中的布局：侧栏。点击改为顶部计分栏')" :aria-pressed="appearance.coverTopHud" @click="toggleLayout">
            <svg viewBox="0 0 16 16" aria-hidden="true"><rect x="2.5" y="3" width="11" height="10" rx="1.5" /><path :d="appearance.coverTopHud ? 'M2.5 6.5h11' : 'M9.5 3v10'" /></svg>
          </button>
          <button :title="tr('打开主窗口')" @click="run(commands.openMainWindow)">
            <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3 4.5h10M3 8h10M3 11.5h10" /></svg>
          </button>
        </template>
        </template>
        <button
          ref="lockButton" class="lock-toggle"
          :class="{ hot: lockHot }"
          :title="locked ? tr('解锁：可以拖动、点击') : tr('锁定：鼠标穿透到游戏')"
          @click="run(() => commands.setOverlayLocked(!locked))"
        >
          <svg viewBox="0 0 16 16" aria-hidden="true">
            <rect x="3.5" y="7.25" width="9" height="6.25" rx="1.5" />
            <path :d="locked ? 'M5.5 7.25V5.5a2.5 2.5 0 0 1 5 0v1.75' : 'M5.5 7.25V5.5a2.5 2.5 0 0 1 4.85-.85'" />
          </svg>
        </button>
        <button v-if="!locked" :title="tr('隐藏')" @click="run(() => commands.setOverlayVisible(false))">
          <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4.5 4.5l7 7M11.5 4.5l-7 7" /></svg>
        </button>
      </span>
    </header>
    <div v-if="menu && menuOpen" class="menu-details">
      <div v-if="postMatch && current"><b>{{ tr("上局") }} · {{ phaseText }}</b>
        <span>{{ displayMap ? mapLabel(displayMap) : '#' + current.matchId }}</span>
        <b v-if="selfDelta != null && !unrankedResult">ELO {{ selfDelta > 0 ? '+' : '' }}{{ selfDelta }}</b>
      </div>
      <div>{{ menuLog.text }}</div>
      <div v-if="enabledAlerts.length">{{ tr("计时提醒") }} · {{ enabledAlerts.map(r => r.label).join(' / ') }}</div>
    </div>
    <template v-if="!menu">
    <div v-if="current && !hudCover && (!dock || postMatch)" class="match-meta" :class="{ 'compact-result': postMatch && !expanded }">
      <div class="match-context" role="status">{{ matchContext }}</div>
      <div v-if="postMatch" class="result-summary" role="status">
        <template v-if="selfDelta != null && !unrankedResult">
          <span class="result-name">{{ expanded ? tr("本场 ELO") : "ELO" }}</span>
          <AnimatedNumber :key="current.matchId" class="result-delta" :class="{ gain: selfDelta > 0, loss: selfDelta < 0 }" :value="selfDelta" signed :enabled="appearance.animations" />
          <span class="result-total">{{ rating(selfResult?.oldRating) }} → {{ rating(selfResult?.newRating) }}</span>
        </template>
        <template v-else-if="unrankedResult">
          <span v-if="result?.analysis?.alphaPoints != null && result.analysis.bravoPoints != null" class="score num">
            A {{ result.analysis.alphaPoints }} : {{ result.analysis.bravoPoints }} B
          </span>
          <span v-else class="num">#{{ current.matchId }}</span>
        </template>
        <span v-else class="next">{{ result ? tr("本场没有 ELO 变化数据") : tr("比赛已结束 · 等待加分数据") }}</span>
      </div>
    </div>

    <div v-if="hudCover" class="cover-body" :data-tauri-drag-region="locked ? undefined : ''">
      <BattleStrip v-if="lastBattle" :status="lastBattle" :animations="appearance.animations" compact :draggable="!locked" />
      <div ref="airBox" class="reveal air-reveal" :class="{ visible: airShown && !appearance.airMinimized }" :aria-hidden="!airShown || appearance.airMinimized" :inert="!airShown || appearance.airMinimized"><div class="reveal-content">
        <AirPanel v-if="air && airShown" :air="air" :minimized="appearance.airMinimized" compact :draggable="!locked" @toggle="toggleAir" :post="airPost" :match-key="airMatchKey" :show-own="captureEnabled" :show-forecast="forecastEligible" />
      </div></div>
    </div>

    <div v-if="dock?.stage === 'result' && (selfResult?.destructionScore != null || selfResult?.lossesScore != null)"
      class="result-stats num">
      <span v-if="selfResult.objectives != null">{{ tr("占点") }} <b>{{ count(selfResult.objectives) }}</b></span>
      <span>{{ tr("摧毁分") }} <b>{{ count(selfResult.destructionScore) }}</b></span>
      <span>{{ tr("损失分") }} <b>{{ count(selfResult.lossesScore) }}</b></span>
      <span :title="tr('摧毁分 ÷ 损失分')">K/D <b>{{ ratio(selfKD) }}</b></span>
    </div>


    <div v-if="activeAlert" class="alert">
      <span class="alert-icon">⏰</span>
      <svg class="alert-dial" viewBox="0 0 16 16" aria-hidden="true">
        <circle cx="8" cy="9" r="5.5" />
        <path d="M6 1h4M8 6v3l2 1.5M12 4l1.5-1.5" />
      </svg>
      {{ activeAlert.label }}
    </div>
    <div v-else-if="!hudCover && nextReminder && current?.phase !== 'ended' && (!dock || (expanded && dock.stage === 'battle'))" class="next">
      <span class="reminder-label" :title="nextReminder.label">{{ tr("{0} · 还有", nextReminder.label) }}</span> <span class="num">{{ reminderTime }}</span>
    </div>

    <ReplayRoster v-if="replay" :replay="replay" :report="result" :self-id="snapshot?.selfId ?? null" :expanded="expanded"
      @player="id => run(() => commands.openBatracePlayer(id))" />
    <template v-else-if="current">
      <div class="reveal roster-reveal" :class="{ visible: expanded }" :aria-hidden="!expanded" :inert="!expanded" @keydown.esc="editing = false"><div class="reveal-content">
      <div v-if="dock?.stage === 'battle' && !editing" class="detail-map">
        {{ [displayMap && mapLabel(displayMap), shortContext !== matchContext && matchContext].filter(Boolean).join(" · ") }}
      </div>
      <div v-if="canEditTeam && (!dock || editing)" class="inline-toolbar">
        <span v-if="editing" role="status">{{ saving || changingCountry ? tr("保存中…") : tr("勾选记住队友 · 自动保存") }}</span>
        <button v-if="!dock" data-lineup-action type="button" :aria-expanded="editing" @click="editing = !editing">{{ editing ? tr("完成") : tr("编辑队伍") }}</button>
      </div>
      <TransitionGroup ref="roster" tag="ul" name="row" class="roster" :class="{ editing }" :style="{ '--n': items.length }">
        <li
          v-for="(item, index) in items"
          :key="item.key"
          :data-key="item.key"
          class="row"
          :class="[item.kind, item.tone, item.kind === 'player' && item.player ? { self: item.player.isSelf, stale: item.player.profile && !item.player.profileCurrent } : null]"
          :style="{ '--d': `${staggers.get(item.key) ?? 0}ms`, '--i': index, gridArea: cells?.[index] }"
          :title="item.kind === 'player' && item.player ? playerTitle(item.player) : undefined"
        ><div class="row-clip">
          <div v-if="item.kind === 'head'" class="row-body team-head" :data-team="item.group.key" :data-tauri-drag-region="dock && !locked && !editing ? '' : undefined">
            <b v-if="dock && !editing && ['alpha','bravo'].includes(item.group.key)" class="side-letter">{{ item.group.key === 'alpha' ? 'A' : 'B' }}</b>
            <template v-if="editing && memoryKey && sideOfTone(item.tone)">
              <span class="team-title">{{ item.group.title }}</span>
              <span class="inline-country" role="group" :aria-label="tr('{0}阵营', item.group.title)">
                <button v-for="c in countries" :key="c ?? 'unknown'" type="button" data-lineup-action :aria-pressed="teamCountry(item.tone) === c" :disabled="changingCountry || saving"
                  @click="run(() => setCountry(item.tone, c))">{{ countryLabel(c) }}</button>
              </span>
            </template>
            <template v-else>
              <span class="team-title">{{ item.group.title }}</span>
              <small v-if="memoryKey && teamCountry(item.tone)" class="country-read">{{ countryLabel(teamCountry(item.tone)) }}</small>
            </template>
            <span v-if="current.rosterKnown && item.group.key !== 'spectators'" class="team-avg num" :title="current.phase === 'ended' ? tr('赛前均分') : undefined">{{ dock ? tr("平均 ELO") : current.phase === 'ended' && !editing ? tr("赛前均分") : tr("均分") }} <AnimatedNumber :value="item.group.averageValue" :enabled="appearance.animations" /></span>
            <span class="team-count num">{{ cells && !editing && item.group.key !== "spectators" && item.group.rated < item.count
              ? `${item.group.rated}/${item.count}` : tr("{0} 人", item.count) }}</span>
            <div v-if="cells && !editing && item.group.key !== 'spectators'" class="hud-labels">
              <span>{{ tr("玩家") }}</span><span>{{ tr("相遇") }}</span>
              <span v-if="postMatch && !unrankedResult">±</span><span>{{ tr("胜率") }}</span><span>ELO</span>
            </div>
          </div>
          <div v-else class="row-body player">
            <div class="identity" :class="{ pending: !item.player }">
              <label v-if="memoryKey && editing && movableRosterRow(item) && (!current.rosterKnown || item.player?.team === current.selfTeam || (item.player && item.player.id in memoryMoves.sides))"
                data-lineup-action class="memory-choice" :title="item.name">
                <input type="checkbox" class="memory-check" :aria-label="tr('记住队友：{0}', item.name)"
                  :checked="picker.checked(item.player?.id ?? item.name)" :disabled="saving || changingCountry" @change="run(() => toggleCheck(item.player?.id ?? item.name))" />
                <span class="nickname">{{ item.name }}</span>
              </label>
              <PlayerNameHover v-else-if="item.player && !editing" :id="item.player.id" :name="item.name" :profile="item.player.profile" :row="item.player"
                  :card-preference="preferencePlace === 'hover' ? preferences[item.player.id] : undefined"
                  :card-rating="playerDisplay.overlay === 'compact' ? playerRatings[item.player.id] : undefined" v-slot="{ bind }">
                  <a v-bind="bind" class="nickname" :href="`https://dash.batrace.top/player/${item.player.id}`" target="_blank" rel="noopener noreferrer" title="" @click.prevent="run(() => commands.openBatracePlayer(item.player!.id))">{{ item.name }}</a>
              </PlayerNameHover>
              <span v-else class="nickname" :title="item.name">{{ item.name }}</span>
              <template v-if="item.player && !editing">
                <span class="marks">
                  <span v-if="item.player.fetch.state !== 'idle'" class="fetch" :class="item.player.fetch.state" :title="fetchText(item.player.fetch)">{{ item.player.fetch.state === "failed" ? "!" : "…" }}</span>
                  <UnitPreferenceBadge v-if="preferencePlace === 'row'" :preference="preferences[item.player.id]" />
                  <PlayerBadges page="overlay" :row="item.player" />
                  <PlayerRatingBadge compact :grade-only="playerDisplay.overlay === 'compact'" :rating="playerRatings[item.player.id]" />
                </span>
                <span v-if="item.player.note" class="row-detail">
                  <span v-if="item.player.note" class="note" :title="item.player.note">{{ item.player.note }}</span>
                </span>
              </template>
              <small v-else-if="item.pending" class="pending-status">{{ pendingLabels[item.pending] }}</small>
            </div>
            <span v-if="item.player" class="stats">
              <Transition name="sweep" appear appear-active-class="sweep-enter-active sweep-appear">
                <span v-if="statsReady(item.player)" class="stats-in">
                  <span class="met num">{{ cells ? (item.player.encounters.total > 99 ? "99+" : item.player.encounters.total || "–") : overlayEncounters(item.player.encounters.total) }}</span>
                  <AnimatedNumber v-if="deltaFor(item.player.id) != null" class="rating-delta" :class="{ gain: deltaFor(item.player.id)! > 0, loss: deltaFor(item.player.id)! < 0 }" :value="deltaFor(item.player.id)" signed :enabled="appearance.animations" />
                  <span v-else-if="cells && postMatch && !unrankedResult" class="num">–</span>
                  <span v-else class="lv num">{{ item.player.displayLevel != null ? `Lv${item.player.displayLevel}` : "" }}</span>
                  <span class="wr num">{{ percent(item.player.profile?.ranked?.winRate) }}</span>
                  <AnimatedNumber class="elo" :value="beforeRating(item.player)" :enabled="appearance.animations" />
                </span>
              </Transition>
            </span>
          </div>
        </div></li>
      </TransitionGroup>
    <div v-if="!hudCover" ref="airBox" class="reveal air-reveal" :class="{ visible: airShown }" :aria-hidden="!airShown" :inert="!airShown"><div class="reveal-content">
      <AirPanel v-if="air && airShown" :air="air" :minimized="appearance.airMinimized" @toggle="toggleAir" :post="airPost" :match-key="airMatchKey" :show-own="captureEnabled" :show-forecast="forecastEligible" />
    </div></div>
      </div></div>
      <div v-if="!dock && meter" class="reveal meter-reveal" :class="{ visible: meterVisible, dropping: meterDropping }" :aria-hidden="!meterVisible" :inert="!meterVisible"><div class="reveal-content">
      <section class="meter" :title="meter.title">
        <div class="meter-head">
          <span class="side" :class="meter.left.tone">
            <span class="side-title">{{ meter.left.title }}</span>
            <AnimatedNumber class="side-avg" :value="meter.left.averageValue" :enabled="appearance.animations" />
          </span>
          <span v-if="settled != null" class="odds odds-label">{{ meter.known ? tr("赛前 {0}", percent(meter.share)) : "—" }}</span>
          <span v-else-if="meter.known" class="odds num">
            <span :class="meter.left.tone"><AnimatedNumber :key="`l${oddsShown}`" :value="meter.share * 100" :enabled="appearance.animations" />%</span>
            <span class="odds-label">{{ compactLabel("胜率") }}</span>
            <span :class="meter.right.tone"><AnimatedNumber :key="`r${oddsShown}`" :value="100 - Math.round(meter.share * 100)" :enabled="appearance.animations" />%</span>
          </span>
          <span v-else class="odds odds-label">{{ tr("等待资料") }}</span>
          <span class="side" :class="meter.right.tone">
            <AnimatedNumber class="side-avg" :value="meter.right.averageValue" :enabled="appearance.animations" />
            <span class="side-title">{{ meter.right.title }}</span>
          </span>
        </div>
        <div class="bar" :class="{ unknown: !meter.known && settled == null, settled: settled != null, sweep: settled != null && meter.known }" :style="{ '--prediction': meter.share * 100 + '%' }">
          <span class="fill" :class="meter.left.tone" :style="{ width: `${(settled ?? barShare) * 100}%` }" />
          <span class="fill" :class="meter.right.tone" />
          <i v-if="settled != null && meter.known" class="prediction-tick" aria-hidden="true" />
        </div>
      </section>
      </div></div>

    </template>
    <div v-else-if="!battle" class="empty">{{ emptyText }}</div>

    <div v-if="!hudCover" class="reveal battle-reveal" :class="{ visible: battle != null }" :aria-hidden="battle == null" :inert="battle == null"><div class="reveal-content">
      <BattleStrip v-if="lastBattle" :status="lastBattle" :animations="appearance.animations" />
    </div></div>



    </template>
    <div v-if="failure || (!menu && reportFailure)" class="failure">{{ failure || reportFailure }}</div>
  </div>

  <!-- 开局核弹预警 + 阶段末尾提醒直接浮在黑框下方完全透明区：无底框、纯红闪烁、不发光、熄灭完全透明。
       己方战机就绪的浮字也在这里：己方颜色，带深色描边，闪三下后常亮到消失。 -->
  <div v-if="floatingAlerts.length || readyNotes.length" class="floating-alerts" aria-live="polite">
    <span v-for="note in readyNotes" :key="note.key" class="ready-note">{{ note.text }}</span>
    <span v-for="alert in floatingAlerts" :key="alert" class="floating-alert">{{ alertText[alert] }}</span>
  </div>
  </div>
</template>

<style scoped src="./adaptive.css"></style>
<style scoped>
.overlay-root {
  background: transparent;
  display: flex;
  flex-direction: column;
}
.floating-alerts {
  display: flex;
  flex-wrap: wrap;
  justify-content: center;
  gap: 3px 16px;
  padding: 5px 6px 0;
  background: transparent;
  border: none;
  pointer-events: none;
}
.floating-alert {
  font-size: 18px;
  font-weight: 800;
  color: #ff2626;
  text-shadow: none;
  box-shadow: none;
  filter: none;
  line-height: 1.2;
  white-space: nowrap;
  animation: floating-alert-blink 780ms linear infinite;
}
@keyframes floating-alert-blink {
  0%, 54% { opacity: 1; }
  54.01%, 100% { opacity: 0; }
}
.ready-note {
  font-size: 17px;
  font-weight: 800;
  line-height: 1.2;
  white-space: nowrap;
  color: var(--bax-friend);
  -webkit-text-stroke: 2px rgb(0 0 0 / .85);
  paint-order: stroke fill;
  animation: ready-note-in 1500ms ease-in-out both;
}
@keyframes ready-note-in {
  0% { opacity: 0; transform: translateY(-4px); }
  12%, 28%, 52%, 68%, 100% { opacity: 1; transform: translateY(0); }
  40%, 80% { opacity: .25; }
}
@media (prefers-reduced-motion: reduce) {
  .floating-alert, .ready-note { animation: none; }
}
.match-context { margin-top: 4px; color: var(--bax-muted); font-size: 11px; }
.panel {
  --reveal-duration: 240ms;
  --reveal-easing: cubic-bezier(.16, 1, .3, 1);
  --row-duration: 400ms;
  --sweep-duration: 680ms;
  box-sizing: border-box;
  overflow-y: auto;
  padding: 8px 10px 10px;
  border-radius: var(--bax-radius);
  /* 左缘的不透明度按设置淡出；皮肤可以用 --bax-overlay-fade-depth 只取一部分淡出深度（默认 1，完全按设置） */
  background: linear-gradient(to right, rgb(var(--bax-bg-rgb) / calc(var(--bax-opacity) - (var(--bax-opacity) - var(--bax-edge-opacity)) * var(--bax-overlay-fade-depth))) 0%, rgb(var(--bax-bg-rgb) / var(--bax-opacity)) var(--bax-fade-position));
  /* 渐变铺满边框所在的一圈；默认从内边距开始，透明边框下会平铺出另一端的颜色 */
  background-origin: border-box;
  border: var(--bax-overlay-border);
  font-size: 13px;
  line-height: 1.35;
  position: relative;
}
.panel:not(.hud-cover) { container: overlay-panel / inline-size; }
/* 顶部原版 HUD 覆盖模式：自动 100% 不透明以完整遮盖原版计分栏，仅顶部保留克制的敌我色细边 */
.panel.hud-cover {
  --bax-tools-space: 58px;
  min-height: var(--bax-cover-height, 115px);
  padding: 5px 8px 5px;
  border-radius: 0 0 7px 7px;
  border: 1px solid rgb(255 255 255 / 0.12);
  border-top: 0;
  background: linear-gradient(180deg, rgb(var(--bax-bg-rgb) / 1) 0%, color-mix(in srgb, rgb(var(--bax-bg-rgb)) 92%, #000) 100%);
  box-shadow: 0 4px 14px rgb(0 0 0 / 0.55);
  display: flex;
  flex-direction: column;
  line-height: 1.15;
}
.panel.hud-cover::after {
  content: "";
  position: absolute;
  inset: 0 0 auto;
  height: 2px;
  background: linear-gradient(90deg, var(--bax-friend) 0%, color-mix(in srgb, var(--bax-friend) 35%, transparent) 38%, transparent 50%, color-mix(in srgb, var(--bax-foe) 35%, transparent) 62%, var(--bax-foe) 100%);
  pointer-events: none;
}
.panel.hud-cover.unlocked { --bax-tools-space: 114px; }
.panel.hud-cover .meter { margin-top: 5px; }
.cover-body {
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.cover-tools {
  position: absolute;
  top: 3px;
  right: 6px;
  z-index: 4;
  display: flex;
  gap: 2px;
}
.cover-tools button {
  display: grid;
  place-items: center;
  min-width: 18px;
  height: 18px;
  padding: 0 3px;
  border: none;
  border-radius: 3px;
  background: transparent;
  color: rgb(255 255 255 / 0.58);
  font-size: 11px;
  font-weight: 700;
  line-height: 1;
  cursor: pointer;
}
.cover-tools .cover-air.open {
  background: color-mix(in srgb, var(--bax-friend) 22%, transparent);
  color: var(--bax-friend);
}
.cover-tools svg {
  width: 12px;
  height: 12px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.7;
  stroke-linecap: round;
  stroke-linejoin: round;
}
.panel.unlocked .cover-tools button:hover,
.cover-tools button.hot {
  background: var(--bax-surface-2);
  color: var(--bax-fg);
}
/* 解锁可拖动时，皮肤可以在面板上沿画一条标记（--bax-overlay-service-mark），绝对定位，不占位置 */
.panel.unlocked::before {
  content: "";
  position: absolute;
  inset: 0 0 auto;
  height: 4px;
  background: var(--bax-overlay-service-mark);
  pointer-events: none;
}
.panel.automatic-motion { --reveal-duration: 720ms; }
.reveal { display: grid; grid-template-rows: 0fr; opacity: 0; transition: grid-template-rows var(--reveal-duration) var(--reveal-easing), opacity var(--reveal-duration) var(--reveal-easing); }
.reveal.visible { grid-template-rows: 1fr; opacity: 1; }
.reveal-content { min-height: 0; overflow: hidden; }
.expand-chevron { transform-origin: center; transition: transform 460ms cubic-bezier(.34, 1.56, .64, 1); }
.expand-chevron.expanded { transform: rotate(180deg); }

/* 收起／展开名单：高度连续变化的同时，各行逐个错开——展开时自上而下从左侧滑入，
   收起时自下而上向左滑出，然后高度才合上；分组标题下的细线随之画出、收回。 */
.panel { --fold-step: 24ms; --fold-row: 380ms; }
.panel.automatic-motion { --fold-step: 34ms; --fold-row: 520ms; }
/* 展开：下沿跟着各行往下走，不是先弹开再填内容。收起：起步慢，让各行先滑出，再合上。 */
.roster-reveal { transition: grid-template-rows 480ms cubic-bezier(.3, .7, .2, 1), opacity 320ms ease-out; }
.roster-reveal:not(.visible) { transition: grid-template-rows 420ms cubic-bezier(.6, 0, .3, 1) 80ms, opacity 300ms ease-in 160ms; }
.panel.automatic-motion .roster-reveal { transition-duration: 760ms, 520ms; }
.panel.automatic-motion .roster-reveal:not(.visible) { transition-duration: 700ms, 480ms; }
.roster-reveal .row-clip {
  transition:
    opacity calc(var(--fold-row) * .8) var(--reveal-easing) calc(var(--i, 0) * var(--fold-step) + 40ms),
    transform var(--fold-row) var(--reveal-easing) calc(var(--i, 0) * var(--fold-step) + 40ms);
}
.roster-reveal:not(.visible) .row-clip {
  opacity: 0;
  transform: translateX(-18px);
  transition-duration: 200ms, 240ms;
  transition-delay: calc((var(--n, 1) - 1 - var(--i, 0)) * 12ms);
}
.roster-reveal .team-head::after {
  transition: transform 520ms var(--reveal-easing) calc(var(--i, 0) * var(--fold-step) + 80ms);
}
.roster-reveal:not(.visible) .team-head::after {
  transform: scaleX(0);
  transition-duration: 200ms;
  transition-delay: 0ms;
}
.result-summary { display: flex; align-items: baseline; gap: 10px; padding-top: 8px; }
.result-delta { font-size: 23px; font-weight: 600; animation: result-arrive 450ms cubic-bezier(.16, 1, .3, 1); }
.result-total { font-size: 11px; color: var(--bax-muted); }
.gain { color: var(--bax-good); }
.loss { color: var(--bax-bad); }
.rating-delta { text-align: right; font-size: 11px; font-weight: 600; }
@keyframes result-arrive { from { transform: translateY(5px); opacity: .4; } to { transform: translateY(0); opacity: 1; } }
.no-motion *, .no-motion { animation: none !important; transition: none !important; }
@media (prefers-reduced-motion: reduce) { .panel, .panel * { animation: none !important; transition-duration: 0s !important; } }

.panel.unlocked {
  border: var(--bax-overlay-unlocked-border);
}

.panel.alerting {
  animation: flash 1s ease-in-out 5;
}

@keyframes flash {
  50% {
    box-shadow: inset 0 0 0 2px var(--bax-warn);
  }
}

header {
  /* 标题行可以有自己的底色与一套文字颜色（皮肤把它做成深色读数条）；默认透明，颜色同全局。
     --bax-overlay-head-bleed 为 1 时铺满到面板边缘，为 0 时保持原来的位置 */
  --bax-fg: var(--bax-overlay-head-fg);
  --bax-muted: var(--bax-overlay-head-muted);
  --bax-surface-2: var(--bax-overlay-head-surface);
  --bax-good: var(--bax-overlay-head-good);
  --bax-warn: var(--bax-overlay-head-warn);
  --bax-overlay-value: var(--bax-overlay-head-value);
  display: flex;
  align-items: center;
  gap: 8px;
  min-height: 24px;
  margin: calc(-8px * var(--bax-overlay-head-bleed)) calc(-10px * var(--bax-overlay-head-bleed)) 0;
  padding: calc(6px * var(--bax-overlay-head-bleed)) calc(10px * var(--bax-overlay-head-bleed));
  background: var(--bax-overlay-head-bg);
}

.phase {
  font-size: 11px;
  padding: 1px 6px;
  border-radius: var(--bax-radius-xs);
  background: var(--bax-surface-2);
  color: var(--bax-muted);
  white-space: nowrap;
}

.phase.inBattle {
  color: var(--bax-good);
}

.phase.deployment {
  color: var(--bax-warn);
}

.map {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--bax-muted);
}

.timer {
  font-size: 18px;
  font-weight: 600;
  font-stretch: var(--bax-display-stretch);
  color: var(--bax-overlay-value);
}

.timer.replay-id { font-size:12px; }
.timer.countdown {
  color: var(--bax-warn);
  font-size: 15px;
}

.tools {
  display: flex;
  gap: 2px;
}

.tools button {
  display: grid;
  place-items: center;
  width: 24px;
  height: 24px;
  padding: 0;
  border: none;
  border-radius: var(--bax-radius-xs);
  background: transparent;
  color: var(--bax-muted);
  cursor: pointer;
}

.tools svg {
  width: 16px;
  height: 16px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.6;
  stroke-linecap: round;
  stroke-linejoin: round;
}

/* 锁定时页面收不到鼠标离开，悬停样式由外壳的事件驱动（.hot），不用 :hover */
.panel.unlocked .tools button:hover,
.tools button.hot {
  background: var(--bax-surface-2);
  color: var(--bax-fg);
}

/* ---------------------------------------------------------------- 颜色 */

.mine {
  --tone: var(--bax-friend);
}

.enemy {
  --tone: var(--bax-foe);
}

.alpha {
  --tone: var(--bax-alpha);
}

.bravo {
  --tone: var(--bax-bravo);
}

/* ---------------------------------------------------------------- 收起时的计量条 */

.meter {
  margin-top: 8px;
}

.meter-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 8px;
}

.side {
  display: flex;
  align-items: baseline;
  gap: 6px;
}

.side-title {
  font-weight: 600;
  color: var(--tone);
}

.side-avg {
  font-size: 15px;
  font-weight: 600;
  color: var(--bax-overlay-value);
}

.odds {
  display: flex;
  align-items: baseline;
  gap: 6px;
  font-weight: 600;
}

.odds .mine,
.odds .enemy,
.odds .alpha,
.odds .bravo {
  color: var(--tone);
}

.odds-label {
  font-size: 11px;
  font-weight: 400;
  color: var(--bax-faint);
}

.bar {
  display: flex;
  gap: 2px;
  height: 6px;
  margin-top: 4px;
}

.bar .fill {
  border-radius: min(3px, var(--bax-radius-xs));
  background: var(--tone);
  transition: width 420ms var(--reveal-easing);
}

.bar .fill:nth-child(2) {
  flex: 1;
}

.compact-result { display: flex; align-items: baseline; justify-content: space-between; gap: 4px 10px; flex-wrap: wrap; margin-top: 3px; }
.compact-result .match-context { margin: 0; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.compact-result:has(.result-delta) { flex-wrap: nowrap; }
.compact-result:has(.result-delta) .result-summary { flex-shrink: 0; white-space: nowrap; }
.compact-result .result-summary { align-items: baseline; margin-left: auto; padding: 0; gap: 5px; }
.compact-result .result-delta { font-size: 18px; order: 2; }
.compact-result .result-name { font-size: 10px; color: var(--bax-muted); order: 1; }
.compact-result .result-total { margin-right: 3px; }
.phase.verdict { font-size: 15px; font-weight: 700; color: var(--tone, var(--bax-overlay-value)); }
.phase.verdict.gain { color: var(--bax-good); }
.phase.verdict.loss { color: var(--bax-bad); }
.bar.settled { position: relative; gap: 0; }
.prediction-tick { position: absolute; top: -2px; bottom: -2px; left: clamp(1px, var(--prediction), calc(100% - 1px)); width: 2px; transform: translateX(-50%); background: var(--bax-overlay-value); box-shadow: 0 0 0 1px var(--bax-surface); pointer-events: none; }
.bar.sweep .fill:first-child { animation: settle-odds 720ms 250ms var(--reveal-easing) backwards; }
@keyframes settle-odds { from { width: var(--prediction); } }

.bar.unknown .fill {
  background: var(--bax-surface-2);
}

.alert-dial { display: none; }
.alert {
  margin-top: 6px;
  padding: 4px 8px;
  border-radius: var(--bax-radius-xs);
  background: color-mix(in srgb, var(--bax-warn) 18%, transparent);
  color: var(--bax-warn);
  font-weight: 600;
}

.next {
  margin-top: 4px;
  font-size: 11px;
  color: var(--bax-faint);
}

.team-head {
  display: flex;
  align-items: baseline;
  gap: 8px;
  margin: 8px 0 2px;
  padding-bottom: 2px;
  position: relative;
}
/* 标题下的细线单独画，收起展开时能从左向右画出来 */
.team-head::after {
  content: "";
  position: absolute;
  inset: auto 0 0;
  height: 1px;
  background: linear-gradient(90deg, color-mix(in srgb, var(--tone, var(--bax-border)) 70%, var(--bax-border)), var(--bax-border) 45%);
  transform-origin: left;
}

.team-title {
  font-weight: 600;
  color: var(--tone, var(--bax-fg));
}

.team-avg {
  margin-left: auto;
  color: var(--bax-fg);
}

.team-count {
  color: var(--bax-faint);
  font-size: 11px;
}

.roster {
  list-style: none;
  margin: 0;
  padding: 0;
}

.memory-choice { display: flex; align-items: center; gap: 7px; min-width: 0; flex: 1; min-height: 22px; cursor: pointer; }
.memory-check { flex: none; margin: 0; cursor: inherit; accent-color: var(--bax-accent); }
.memory-choice:has(:checked) { color: var(--bax-accent-text); }
.editing .row-body.player { min-height: 26px; box-sizing: border-box; }
.editing .identity > .nickname { padding-left: 20px; }
.editing .stats-in { grid-template-columns: auto 4.5ch; }
.editing .elo { grid-column: 2; }
.editing :is(.met, .lv, .wr) { display: none; }
.inline-toolbar {
  display: flex; align-items: center; justify-content: flex-end; gap: 6px;
  color: var(--bax-muted); font-size: 11px; line-height: 1.4;
  margin: 6px 0 0; padding: 3px 0; border-bottom: 1px solid var(--bax-border);
}
.inline-toolbar > span { margin-right: auto; color: var(--bax-soft); }
.inline-toolbar button, .inline-country button {
  border: 1px solid var(--bax-border); border-radius: var(--bax-radius-xs); background: var(--bax-surface-2);
  color: var(--bax-soft); cursor: pointer; font: inherit; padding: 3px 9px; white-space: nowrap;
}
.inline-toolbar button[aria-expanded=true] { color: var(--bax-accent-text); border-color: var(--bax-accent); font-weight: 700; }
.inline-toolbar button:hover, .inline-country button:enabled:hover { background: var(--bax-row-hover); }
.team-head:has(.inline-country) { column-gap: 6px; white-space: nowrap; flex-wrap: wrap; row-gap: 3px; }
.inline-country + .team-count { margin-left: auto; }
@container overlay-panel (max-width: 310px) {
  .team-head > .inline-country { order: 1; flex-basis: 100%; }
}
.inline-country { display: inline-flex; align-self: center; }
.inline-country button { font-size: 11px; line-height: 18px; padding: 1px 6px; margin-left: -1px; }
.inline-country button[aria-pressed=true] { color: var(--bax-accent-text); border-bottom-color: var(--bax-accent); background: var(--bax-selected-bg); }
.country-read { color: var(--bax-soft); font-size: 10px; }
.roster-reveal button:focus-visible { outline: 1px solid var(--bax-accent); outline-offset: -1px; }

/* 每一行外层是只有一条轨道的网格：进出场时轨道在 0fr 和 1fr 之间过渡，行高连续变化，
   面板和窗口跟着逐帧伸缩。间距写在最里层，外层才能收到零。 */
.row { display: grid; grid-template-rows: 1fr; }
.row-clip { min-height: 0; }
.row-enter-active > .row-clip, .row-leave-active > .row-clip { overflow: hidden; }

.row-body.player {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  align-items: center;
  column-gap: 4px;
  padding: 2px 4px;
  border-radius: var(--bax-radius-xs);
}

.row.self .row-body {
  background: var(--bax-self-bg);
  box-shadow: inset 2px 0 0 var(--bax-self-edge);
}
.panel.unlocked .row.player:hover .row-body, .panel.unlocked .row.player:focus-within .row-body { background: var(--bax-row-hover); }

/* 固定右侧三个数值的位置，相遇次数只占实际文字的宽度。 */
.stats-in {
  display: grid;
  grid-template-columns: auto 4ch 3.5ch 4.5ch;
  align-items: baseline;
  column-gap: 4px;
  position: relative;
  /* 三倍宽的遮罩，中间一段由实到虚。位置从 100% 移到 0 就是一道向右推进的软边。 */
  mask: linear-gradient(90deg, #000 33.4%, transparent 66.6%) 0 0 / 300% 100% no-repeat;
}
.pending-status { flex: none; color: var(--bax-muted); font-size: 11px; white-space: nowrap; }

/* ---------------------------------------------------------------- 名单动效 */

/* 行与昵称：高度展开的同时从左侧滑入。同一批新行按 --d 错开。 */
.row-enter-active, .row-leave-active {
  transition: grid-template-rows var(--row-duration) var(--reveal-easing) var(--d, 0ms), opacity 260ms ease-out var(--d, 0ms);
}
.row-enter-active .row-body { transition: transform var(--row-duration) var(--reveal-easing) var(--d, 0ms); }
.row-leave-active { transition-delay: 0ms; }
.row-enter-from, .row-leave-to { grid-template-rows: 0fr; opacity: 0; }
.row-enter-from .row-body { transform: translateX(-22px); }

/* 数据条：资料到达时向右扫出，先快后慢；软边前面带一道队伍颜色的光。 */
.sweep-enter-active { animation: stats-sweep var(--sweep-duration) var(--reveal-easing) both; }
/* 行和数据同时出现时（名单到达、已有本地资料），等行先滑入一点再扫。 */
.sweep-enter-active.sweep-appear { animation-delay: calc(var(--d, 0ms) + 140ms); }
.sweep-enter-active::after {
  content: "";
  position: absolute;
  inset: 1px auto 1px 0;
  width: 34px;
  border-radius: 2px;
  background: linear-gradient(90deg, transparent, color-mix(in srgb, var(--tone, var(--bax-accent)) 75%, transparent) 60%, transparent);
  pointer-events: none;
  animation: stats-glint var(--sweep-duration) var(--reveal-easing) both;
  animation-delay: inherit;
}
@keyframes stats-sweep {
  from { transform: translateX(-24px); opacity: 0; mask-position: 100% 0; }
  30% { opacity: 1; }
  to { transform: translateX(0); opacity: 1; mask-position: 0 0; }
}
@keyframes stats-glint {
  from { transform: translateX(-34px); opacity: 0; }
  20% { opacity: .85; }
  to { transform: translateX(150px); opacity: 0; }
}

/* 胜率：从名单下方滑出，自上而下显影。 */
.meter { mask: linear-gradient(180deg, #000 33.4%, transparent 66.6%) 0 0 / 100% 300% no-repeat; }
.meter-reveal.dropping { --reveal-duration: 620ms; }
.meter-reveal.dropping .meter { animation: meter-drop 620ms var(--reveal-easing) both; }
@keyframes meter-drop {
  from { transform: translateY(-18px); opacity: 0; mask-position: 0 100%; }
  35% { opacity: 1; }
  to { transform: translateY(0); opacity: 1; mask-position: 0 0; }
}

.elo {
  font-weight: 600;
  text-align: right;
}

.elo, .side-avg, .team-avg .num, .rating-delta, .result-delta, .result-total {
  text-shadow: var(--bax-overlay-halo);
}

.row.stale .elo {
  color: var(--bax-muted);
}

.lv,
.wr {
  color: var(--bax-muted);
  font-size: 11px;
  text-align: right;
}

.met {
  text-align: right;
  white-space: nowrap;
  font-size: 11px;
  color: var(--bax-accent-text);
}

.identity, .marks {
  display: flex;
  align-items: center;
  gap: 3px;
}
.identity { min-width: 0; white-space: nowrap; }
.identity.pending { grid-column: 1 / -1; }
.nickname, .row-detail { min-width: 0; overflow: hidden; text-overflow: ellipsis; }
.marks {
  /* 极端情况下只让徽标折行，为辨认昵称始终留出空间。 */
  flex: none;
  max-width: calc(100% - 4ch);
  flex-wrap: wrap;
  gap: 2px;
}
.marks:empty { display: none; }
.marks :deep(.unit-preference:not(:lang(en))) { width: auto; min-width: 1.45em; padding-inline: 1px; }
.row-detail { flex: 1 1 0; max-width: 45%; font-size: 11px; color: var(--bax-muted); }
.row-detail > span + span { margin-left: 4px; }
.note { color: var(--bax-warn); }
.identity a { color: inherit; text-decoration: underline; text-decoration-color: var(--bax-faint); text-underline-offset: 3px; }
.identity a:hover { color: var(--bax-accent-text); text-decoration-color: currentColor; }
.identity a:focus-visible { outline: 2px solid var(--bax-accent); outline-offset: 1px; border-radius: min(2px, var(--bax-radius-xs)); }

@container overlay-panel (max-width: 300px) {
  header { gap: 4px; }
  .tools { gap: 0; }
  .row-body.player { column-gap: 3px; padding-inline: 2px; }
  .stats-in { grid-template-columns: auto 3.8ch 3.3ch 4.3ch; column-gap: 3px; }
}

.fetch {
  color: var(--bax-faint);
  font-size: 11px;
}

.fetch.failed {
  color: var(--bax-bad);
  font-weight: 700;
}

.empty {
  margin-top: 6px;
  color: var(--bax-muted);
}

.failure {
  margin-top: 6px;
  font-size: 11px;
  color: var(--bax-bad);
}
header:lang(en) { gap: 4px; }
header:lang(en) .tools { gap: 0; }
.floating-alert:lang(en), .ready-note:lang(en) { max-width: 100%; white-space: normal; text-align: center; overflow-wrap: anywhere; }

/* 侧栏沿用主窗口的地平线和标尺；装饰只占现有留白，保留拖动区和按钮热区。 */
@container style(--bax-overlay-layout: instrument) {
  .panel:not(.hud-cover) { isolation: isolate; }
  header { position: relative; }
  header::before, header::after {
    content: "";
    position: absolute;
    pointer-events: none;
    z-index: -1;
  }
  header::before {
    inset: -8px -10px -23px;
    background: linear-gradient(var(--bax-surface) 5%, transparent 90%),
      var(--bax-mast-art) 28% bottom / max(100%, 500px) 100% no-repeat;
    mask-image: linear-gradient(90deg, transparent, black 44%);
    opacity: calc(.7 * var(--bax-opacity));
  }
  header::after {
    inset: auto 0 -5px;
    height: 6px;
    background:
      repeating-linear-gradient(90deg, var(--bax-soft) 0 1px, transparent 1px 32px),
      repeating-linear-gradient(90deg, var(--bax-faint) 0 1px, transparent 1px 8px) 0 2px / 100% 2px no-repeat,
      var(--bax-mast-rule) center / 100% 1px no-repeat;
    opacity: .8;
  }
  .phase {
    background: linear-gradient(90deg, color-mix(in srgb, currentColor 16%, transparent), transparent);
    box-shadow: inset 2px 0 currentColor;
    font-weight: 600;
  }
  .map { color: var(--bax-fg); }
  .timer:not(.replay-id) {
    position: relative;
    font-family: var(--bax-mono);
    letter-spacing: -.05em;
    text-shadow: var(--bax-player-glow);
  }
  .timer:not(.replay-id)::after {
    content: "";
    position: absolute;
    left: calc(50% - 2px);
    top: calc(50% + 12px);
    width: 4px;
    height: 4px;
    background: var(--bax-value);
    box-shadow: var(--bax-nav-edge-glow);
    pointer-events: none;
  }
  .result-delta { text-shadow: 0 0 10px color-mix(in srgb, currentColor 50%, transparent); }
  .panel:not(.hud-cover) > .alert {
    background: linear-gradient(90deg, color-mix(in srgb, var(--bax-accent) 20%, transparent), transparent);
    box-shadow: inset 2px 0 var(--bax-accent);
  }
  .panel:not(.hud-cover) .alert-icon { display: none; }
  .panel:not(.hud-cover) .alert-dial {
    display: inline-block;
    width: 14px;
    height: 14px;
    vertical-align: -2px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
  }
  .team-head {
    background: linear-gradient(90deg, color-mix(in srgb, var(--tone, var(--bax-muted)) 18%, transparent), transparent 68%);
  }
  .team-title { padding-left: 6px; }
  .team-title::before {
    content: "";
    display: inline-block;
    margin: 0 6px 2px 0;
    width: 5px;
    height: 5px;
    background: currentColor;
    box-shadow: 0 0 7px currentColor;
  }
  .team-avg { color: var(--tone, var(--bax-fg)); }
  .bar:not(.unknown) .fill {
    background: linear-gradient(var(--tone), color-mix(in srgb, var(--tone) 52%, transparent));
    mask-image: repeating-linear-gradient(90deg, black 0 7px, transparent 7px 8px);
  }
}
</style>
