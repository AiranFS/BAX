// 在浏览器里预览界面：用 Tauri 官方的 mockIPC 冒充 Rust 一侧。只在 dev/ 预览页里使用，不进发布包。

import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { emit } from "@tauri-apps/api/event";
import type { JsonValue } from "../shared/bindings/serde_json/JsonValue";

import { createStudyDemo } from "./study";
import type { StudyFilter } from "../shared/bindings/StudyFilter";
import type { MatchJournal } from "../shared/bindings/MatchJournal";
import type { PlayerFight } from "../shared/bindings/PlayerFight";
import type { MatchReplay } from "../shared/bindings/MatchReplay";
import type { StrengthRating } from "../shared/bindings/StrengthRating";
import type { TeamFactionChoices } from "../shared/bindings/TeamFactionChoices";
import type { TeamOverview } from "../shared/bindings/TeamOverview";
import { combatAxes, playerAverages, preferenceAxes, preferredModels } from "../shared/player-analysis";
import { displaySettingsKey } from "../shared/player-display";
import { currentRelations, overlayItems, rosterGroups } from "../shared/roster";
import type { DockPlacement } from "../shared/overlay-layout";
import {
  adaptiveMatch, previewStages, type PreviewStage, type PreviewMode,
  fixtureDetail, fixtureHistory, fixtureHits, fixtureMatches, fixtureReport, fixtureSnapshot,
} from "./fixture";
import { demoSceneFile } from "./replay-demo-scene";
// Anonymized forecast probabilities with representative catalog loadouts for the preview.
import forecastExample from "./air-forecast.json";
import unitCountries from "../../src-tauri/src/air/unit-countries.json";
import { autoRosterLineup, projectRosterLineup, type RosterLineup } from "../shared/roster-lineup";
import type { EnemyAirStatus } from "../shared/air";
import airCatalog from "../../src-tauri/src/air/catalog.json";

function adaptiveMode(params: URLSearchParams): PreviewMode | null {
  const mode = params.get("adaptive");
  return mode === "ranked" || mode === "custom" || mode === "pve" ? mode : null;
}

function setAdaptiveScene(mode: PreviewMode, stage: PreviewStage) {
  const m = adaptiveMatch(mode, stage);
  fixtureSnapshot.current = m;
  fixtureSnapshot.alert = null;
  for (const r of fixtureSnapshot.reminders) r.fireAt = m?.clock ? m.clock.startAt + r.atSecs * 1000 : null;
}

export function previewReminder() {
  const match = fixtureSnapshot.current;
  const rule = fixtureSnapshot.reminders[0];
  if (!match || !rule) return;
  fixtureSnapshot.revision++;
  fixtureSnapshot.alert = {
    seq: fixtureSnapshot.revision, matchId: match.matchId, ruleId: rule.id, label: rule.label, at: Date.now(),
  };
  void emit("bax://snapshot", structuredClone(fixtureSnapshot));
}

/** 预览页控制按钮使用虚构快照模拟阶段变化，不进入正式构建。 */
export function previewOverlayStage(stage: PreviewStage) {
  const mode = adaptiveMode(new URLSearchParams(location.search));
  if (mode) {
    setAdaptiveScene(mode, stage);
    fixtureSnapshot.revision++;
    void emit("bax://snapshot", structuredClone(fixtureSnapshot));
    return;
  }
  if (stage === "menu") return;
  const match = fixtureSnapshot.current;
  if (!match) return;
  match.matchId = 8999927;
  if (new URLSearchParams(location.search).has("air")) void emit("bax://air", previewAir());
  match.phase = stage === "battle" ? "inBattle" : stage === "exited" ? "ended" : stage;
  match.connection = stage === "exited" ? "disconnected" : "connected";
  match.endedAt = match.phase === "ended" ? Date.now() : null;
  match.clock = stage === "deployment" ? { startAt: Date.now() + 65000, source: "logEstimate" } : null;
  fixtureSnapshot.alert = null;
  fixtureSnapshot.revision++;
  void emit("bax://snapshot", structuredClone(fixtureSnapshot));
}

/**
 * 预览页按实战日志的节奏重放一次开局：昵称逐个连入，查到账号后取资料，随后正式名单一次到齐。
 * 时间点固定，便于逐帧核对动效。`speed` 大于 1 时加快。
 */
export function previewRosterSequence(speed = 1) {
  const match = fixtureSnapshot.current;
  if (!match) return;
  const roster = structuredClone(match.players).map(p => p.id === 103 ? { ...p, name: "Cypress", logName: "Cypress" } : p);
  const labels = match.labels;
  const publish = () => {
    fixtureSnapshot.revision++;
    void emit("bax://snapshot", structuredClone(fixtureSnapshot));
  };
  const at = (ms: number, step: () => void) => window.setTimeout(() => { step(); publish(); }, ms / speed);
  const blank = (id: number) => {
    const p = roster.find(row => row.id === id)!;
    return { ...p, team: null, profile: null, profileFetchedAt: null, profileCurrent: false, traceCount: null, fetch: { state: "fetching" as const } };
  };
  const loaded = (id: number, team = false) => {
    const p = roster.find(row => row.id === id)!;
    const profile = p.profile ?? roster.find(row => row.id === 204)!.profile;
    return {
      ...p, team: team ? p.team : null, profile, profileFetchedAt: Date.now(), profileCurrent: true,
      traceCount: p.traceCount ?? 0, fetch: { state: "idle" as const }
    };
  };
  const replace = (next: (typeof roster)[number]) => {
    match.players = match.players.some(p => p.id === next.id)
      ? match.players.map(p => p.id === next.id ? next : p) : [...match.players, next];
  };
  match.matchId = 8999927; match.discoveredAt = Date.now();
  match.phase = "loading"; match.connection = "connected"; match.endedAt = null; match.clock = null;
  match.rosterKnown = false; match.selfTeam = null; match.players = []; match.teams = []; match.labels = {};
  match.connectingNames = []; match.pendingNames = {}; match.inferredParties = []; match.inferredTeammates = [];
  fixtureSnapshot.alert = null; fixtureSnapshot.reminders = [];
  publish();
  // 连入时刻（毫秒）与查询结果。Grove 模拟站点上查不到的昵称。
  const arrivals: [number, number, "found" | "missing"][] = [
    [400, 101, "found"], [800, 201, "found"], [2100, 104, "found"], [2500, 205, "missing"], [3600, 102, "found"],
    [3900, 203, "found"], [4300, 105, "found"], [6000, 204, "found"], [7400, 103, "found"],
  ];
  for (const [ms, id, outcome] of arrivals) {
    const name = roster.find(p => p.id === id)!.logName!;
    at(ms, () => { match.connectingNames.push(name); match.pendingNames[name] = "searching"; });
    if (outcome === "found") {
      at(ms + 450, () => {
        delete match.pendingNames[name]; replace(blank(id));
        if (id === 201) match.inferredTeammates = [id];
      });
      at(ms + 1100, () => replace(loaded(id)));
    } else {
      at(ms + 500, () => { match.pendingNames[name] = outcome; });
    }
  }
  at(5200, () => { match.inferredParties = [[101, 104]]; });
  // 最后一人连入后隔一段时间，正式名单一次写出，部署阶段同时开始。
  const listed = 9500;
  at(listed, () => {
    match.rosterKnown = true; match.selfTeam = "bravo"; match.phase = "deployment";
    match.clock = { startAt: Date.now() + 60_000, source: "logEstimate" };
    match.connectingNames = []; match.pendingNames = {}; match.inferredParties = []; match.inferredTeammates = []; match.labels = labels;
    match.players = roster.map(p => {
      const known = match.players.find(row => row.id === p.id);
      if (known) return { ...known, team: p.team };
      // 本机玩家有本地旧资料，名单一到就能显示，随后刷新。
      return p.id === 202 ? { ...loaded(202, true), profileCurrent: false, fetch: { state: "fetching" as const } }
        : { ...blank(p.id), team: p.team };
    });
  });
  at(listed + 500, () => replace(loaded(202, true)));
  at(listed + 1300, () => replace({ ...blank(205), team: "bravo", fetch: { state: "failed", kind: "notFound", retryAt: null } }));
}

/**
 * 预览页重放一段虚构的战况：阶段一的最后两分半钟，随后进入阶段二，最后 HUD 消失。
 * 计分规则按 src-tauri/src/battle/model.rs 重写了一遍，只供预览。`speed` 大于 1 时加快。
 */
export function previewBattleSequence(speed = 1) {
  const step = (score: number, lead: number) => {
    const held = Math.max(lead, 0);
    const next = score < 200 * held ? score + held - Math.floor(score / 200)
      : score > 200 * held ? score - (Math.ceil(score / 200) - held) : score;
    return Math.min(600, Math.max(0, next));
  };
  const after = (score: number, lead: number, secs: number) => { for (let i = 0; i < secs; i++) score = step(score, lead); return score; };
  const stars = (score: number) => Math.min(3, Math.floor(score / 200));
  const change = (score: number, lead: number, within: number) => {
    const before = stars(score);
    for (let secs = 1; secs <= within; secs++) {
      score = step(score, lead);
      if (stars(score) !== before) return { secs, stars: stars(score) };
    }
    return null;
  };
  const killStars = (lead: number) => Math.max(-3, Math.min(3, Math.trunc(lead / 1000)));
  const startInAlert = new URLSearchParams(location.search).has("alerts");
  const state = startInAlert
    ? { remaining: 1875, own: { conquest: 185, destroyed: 5900, zones: 4 }, enemy: { conquest: 200, destroyed: 5000, zones: 5 } }
    : { remaining: 1950, own: { conquest: 150, destroyed: 5400, zones: 5 }, enemy: { conquest: 0, destroyed: 4680, zones: 4 } };
  // 第几秒发生什么：击杀、丢点、踩点。
  const script: Record<number, () => void> = {
    6: () => { state.own.destroyed += 145; },
    14: () => { state.enemy.destroyed += 260; },
    24: () => { state.own.destroyed += 185; },
    40: () => { state.enemy.destroyed += 95; },
    58: () => { state.own.zones -= 1; },
    66: () => { state.enemy.zones += 1; },
    80: () => { state.own.destroyed += 330; },
    96: () => { state.own.zones += 1; },
    118: () => { state.enemy.zones -= 1; },
  };
  let second = 0;
  const publish = () => {
    const phaseRemaining = (state.remaining - 1) % 900 + 1;
    const lead = state.own.zones - state.enemy.zones;
    const killLead = state.own.destroyed - state.enemy.destroyed;
    const net = killStars(killLead);
    const side = (s: typeof state.own, l: number, kills: number) => ({
      ...s, conquestStars: stars(s.conquest), conquestChange: change(s.conquest, l, phaseRemaining),
      conquestStarsAtEnd: stars(after(s.conquest, l, phaseRemaining)), killStars: Math.max(0, killStars(kills)),
    });
    const own = side(state.own, lead, killLead);
    const enemy = side(state.enemy, -lead, -killLead);
    const alertWindow = phaseRemaining <= 120;
    const endStars = (score: number, l: number) => stars(after(score, l, phaseRemaining));
    const alerts: string[] = [];
    if (alertWindow) {
      if (killStars(killLead + 200) > net) alerts.push("getKills");
      if (killStars(killLead - 200) < net) alerts.push("limitLosses");
      if (endStars(state.enemy.conquest, -lead - 1) < enemy.conquestStarsAtEnd || endStars(state.own.conquest, lead + 1) > own.conquestStarsAtEnd) alerts.push("rushZone");
      if (endStars(state.own.conquest, lead - 1) < own.conquestStarsAtEnd) alerts.push("holdZone");
    }
    let killNeed: number | null = null;
    for (let x = 1; x <= 2000 && net < 3; x++) if (killStars(killLead + x) > net) { killNeed = x; break; }
    let killSpare: number | null = null;
    for (let x = 0; x < 2000 && net > -3 && killStars(killLead - x) === net; x++) killSpare = x;
    void emit("bax://battle", {
      phase: Math.min(2, Math.floor((2700 - state.remaining) / 900)) + 1, phaseRemaining, remaining: state.remaining,
      own, enemy, killLead, killNeed, killSpare, alertWindow, alerts,
      // 第 30 到 44 秒模拟 HUD 被单位卡片挡住
      staleSecs: second >= 30 && second < 45 ? second - 29 : 0,
    });
  };
  const tick = () => {
    script[second]?.();
    publish();
    second++;
    state.remaining--;
    if (state.remaining % 900 === 0) {
      // 阶段结算：占点分和击杀值清零
      state.own.conquest = state.enemy.conquest = 0;
      state.own.destroyed = state.enemy.destroyed = 0;
    } else {
      const lead = state.own.zones - state.enemy.zones;
      state.own.conquest = step(state.own.conquest, lead);
      state.enemy.conquest = step(state.enemy.conquest, -lead);
    }
    if (second < 175) window.setTimeout(tick, 1000 / speed);
    else window.setTimeout(() => void emit("bax://battle", null), 3000 / speed);
  };
  tick();
}

/**
 * 预览用的空军数据：按内置目录的默认挂载算一遍（规则见 src-tauri/src/air/model.rs），
 * 己方放一套虚构的卡组。
 */
function previewAir() {
  type Part = { cost: number; ref: number; res: number; p5: number };
  const planes = airCatalog.planes as Record<string, Part & { name: string; country: string; slots: { options: (Part & { name: string; default: boolean })[] }[] }>;
  const build = (id: string, pick: (options: (Part & { name: string; default: boolean })[]) => Part & { name: string }) => {
    const plane = planes[id];
    const chosen = plane.slots.filter(s => s.options.length).map(s => pick(s.options));
    const sum = (key: keyof Part) => plane[key] + chosen.reduce((total, c) => total + c[key], 0);
    const unscathed = Math.floor(60 + sum("ref"));
    const spent = 60 + sum("ref") + (sum("p5") > 0 ? sum("p5") ** 0.2 : 0);
    const outOfAmmo = Math.floor(spent);
    const options = chosen.map(c => c.name.replace(/^(dlc_\d+_)?Custom_Option_/, "").replace(/_/g, " ")).filter(name => name !== "Empty" && name !== "Default");
    const nuke = unscathed >= 1000 || outOfAmmo >= 2400 || options.some(o => o.toLowerCase().includes("nuke"));
    return {
      unitId: Number(id), name: plane.name, country: plane.country, cost: sum("cost"),
      unscathed, outOfAmmo, destroyed: Math.floor(2.5 * spent + sum("res")), nuke, options,
    };
  };
  const standard = (id: string) => build(id, options => options.find(o => o.default) ?? options[0]);
  const at = Date.now();
  const timers: Record<number, { reason: string; lostHp: number; startedAt: number; readyAt: number; calibrated: boolean }[]> = {
    1: [{ reason: "returned", lostHp: 34, startedAt: at - 60_000, readyAt: at - 60_000 + (standard("287").outOfAmmo + 79) * 1000, calibrated: false }],
    2: [{ reason: "destroyed", lostHp: 0, startedAt: at - 200_000, readyAt: at - 200_000 + standard("297").destroyed * 1000, calibrated: true }],
  };
  const own = ([["284", 2], ["287", 1], ["297", 2], ["282", 2], ["299", 1]] as const).map(([id, copies], i) => ({
    key: `own:${i}`, ...standard(id), copies, airborne: i === 0 ? 1 : 0, timers: timers[i] ?? [],
  }));
  const enemy = previewEnemy(autoRosterLineup(), 0);
  return { gameVersion: airCatalog.gameVersion, deck: "预览卡组", own, namesKnown: !new URLSearchParams(location.search).has("nonames"), enemy };
}

function previewEnemy(lineup: RosterLineup, revision: number): EnemyAirStatus {
  const m = fixtureSnapshot.current;
  const items = projectRosterLineup(m, overlayItems(m, rosterGroups(m)), lineup, true);
  const opponents = items.filter(row => row.kind === "player" && row.player && row.tone === "enemy").length;
  const country = lineup.enemyCountry === "us" ? 2 : lineup.enemyCountry === "ru" ? 1 : null;
  const keep = (r: {unitId: number}) => opponents > 0 && (!country || (unitCountries as Record<string,number>)[r.unitId] === country);
  // The checked-in example contains one five-opponent forecast, not per-player archives.
  // Only the native predictor can recalculate calibrated quantity ranges for a different lineup.
  const pair = (v: number[]): [number, number] => [v[0], v[1]];
  const rows = (list: EnemyAirStatus["later"]) => list.filter(keep);
  const example = forecastExample;
  const fullSample = !country && opponents === example.opponents && !Object.keys(lineup.sides).length && !Object.keys(lineup.names).length;
  return { ...example, matchKey: `${m?.matchId}:${m?.discoveredAt}`, revision, lineup, opponents,
    covered: Math.min(example.covered, opponents), playerGames: opponents ? example.playerGames : 0,
    opening: rows(example.opening), openingHelicopters: rows(example.openingHelicopters), later: rows(example.later),
    openingCount: fullSample ? pair(example.openingCount) : null, openingHelicopterCount: fullSample ? pair(example.openingHelicopterCount) : null,
    nukes: fullSample ? pair(example.nukes) : null };
}

type PreviewFit = { width: number; height: number; tooltipTop: number | null; dock?: DockPlacement | null };

export function installMock(options: {
  locked?: boolean; collapsed?: boolean; playerPreview?: boolean;
  fitOverlay?: (fit: PreviewFit) => void;
  resetDocks?: () => void;
} = {}) {
  mockWindows("main");
  const params = new URLSearchParams(location.search);
  const replayFiles = new Map<number, MatchReplay>();
  async function replayScene(id: number) {
    const real = params.get("replayScene");
    if (real) {
      const response = await fetch(`/.local/replay-scenes/${Number(real)}.json`);
      if (!response.ok) throw new Error(`没有 .local/replay-scenes/${real}.json`);
      return { ...await response.json(), match: id };
    }
    const players = fixtureReport(id)?.analysis?.players ?? [];
    return demoSceneFile(id, players.map(p => ({ id: p.id, name: p.name ?? "", team: p.team === "bravo" ? "bravo" : "alpha" })));
  }
  const reportMode = params.has("pve") ? "pve" : params.has("custom") ? "custom" : "ranked";
  function playerFights(id: number): PlayerFight[] {
    const player = fixtureDetail(id);
    return fixtureMatches.flatMap(m => {
      const report = fixtureReport(m.matchId);
      const p = report?.analysis?.players.find(row => row.id === id);
      if (!p || !report?.analysis) return [];
      const winner = report.analysis.winner;
      const modelValues: Record<number, number> = {};
      for (const u of p.units) modelValues[u.unitId] = (modelValues[u.unitId] ?? 0) + u.deployedScore;
      const deployedUnits = p.units.map(u => ({ id: u.unitId, name: u.unitName, class: u.class }));
      return [{
        hasLocalLog: fixtureHistory.some(local => local.matchId === m.matchId),
        relation: player?.matches.find(row => row.matchId === m.matchId)?.relation ?? null,
        playedTogether: id !== fixtureSnapshot.selfId && !!player?.matches.some(row => row.matchId === m.matchId),
        mode: reportMode, matchId: m.matchId, start: m.at, durationSecs: report.analysis.durationSecs, map: m.map,
        team: p.team, won: winner == null ? null : p.team === winner, winner, isDraw: report.isDraw,
        ratingDelta: reportMode !== "ranked" || p.newRating == null || p.oldRating == null ? null : p.newRating - p.oldRating,
        roster: report.analysis.players.map(({ id, name, team }) => ({ id, name, team })),
        performance: reportMode === "ranked" ? {
          kills: p.destruction ?? 0, destructionScore: p.destructionScore ?? ((p.destruction ?? 0) === 0 ? 0 : null), losses: p.losses ?? 0, lossScore: p.lossesScore ?? ((p.losses ?? 0) === 0 ? 0 : null), objectives: p.objectives ?? 0, suppliedAllies: p.supplyByAllies ?? 0,
          spawnedScore: p.units.reduce((sum, u) => sum + u.deployedScore, 0),
        } : null,
        modelValues: reportMode === "ranked" ? modelValues : null,
        composition: reportMode === "ranked" ? p.composition : [], deployedUnits: reportMode === "ranked" ? deployedUnits : [],
        opening: reportMode === "ranked" ? deployedUnits.filter((_, i) => (p.units[i].firstSpawnSecs ?? Infinity) < 180) : null,
        specs: reportMode === "ranked" ? report.specs[id] ?? [] : [],
      }];
    });
  }
  const emptyPlayers = params.has("emptyPlayers");
  const knownPlayers = new Set<number>();
  const viewedAt = new Map<number, number>();
  const refreshedAt = new Map<number, number>();
  if (emptyPlayers) {
    fixtureSnapshot.current = null;
    fixtureSnapshot.selfId = null;
    fixtureSnapshot.api = { inFlight: 0, queued: 0, pausedUntil: null, lastError: null };
    fixtureSnapshot.archive = { pending: 0, lastArchived: null, seq: 0, recentReports: [], reportSeq: 0, contextSeq: 0, resetSeq: 0, playerRevisions: {} };
    fixtureSnapshot.alert = null;
  }
  // 让个人战绩和下钻战报共用分散在不同本地日期的虚构样本。
  if (params.get("tab") === "career") {
    for (const [i, match] of fixtureMatches.entries()) {
      const at = new Date(match.at);
      match.at = at.setDate(at.getDate() - Math.max(0, i - 4));
    }
  }
  const study = createStudyDemo(params, id => replayFiles.has(id) || params.has("localReplay") && !!fixtureReport(id));
  const previewLogDir = fixtureSnapshot.log.dir;
  if (params.has("missingLog")) {
    fixtureSnapshot.current = null;
    fixtureSnapshot.log = { searching: false, dir: null, selectedFile: null, file: null, ready: false, error: null };
  }
  const saved = localStorage.getItem("bax.dev.ui");
  if (saved) fixtureSnapshot.ui = { ...fixtureSnapshot.ui, ...JSON.parse(saved) };
  if (params.get("ratingDemo") === "sidebar") {
    fixtureSnapshot.ui[displaySettingsKey] = { pages: { sidebar: { rating: "strength" } } };
  }
  // Separate preview tabs emulate the native app's window-wide settings snapshot.
  window.addEventListener("storage", event => {
    if (event.key !== "bax.dev.ui") return;
    const incoming = JSON.parse(event.newValue ?? "{}")[displaySettingsKey];
    if (JSON.stringify(incoming) === JSON.stringify(fixtureSnapshot.ui[displaySettingsKey])) return;
    if (incoming == null) delete fixtureSnapshot.ui[displaySettingsKey];
    else fixtureSnapshot.ui[displaySettingsKey] = incoming;
    fixtureSnapshot.revision++;
    void emit("bax://snapshot", structuredClone(fixtureSnapshot));
  });
  // ?skin=broken-arrow 直接用某个皮肤预览
  const skin = params.get("skin");
  // ?appearance={"fontScale":1.2,"density":"compact"} 叠加个人调整，字段见 src/shared/appearance.ts
  const look = params.get("appearance");
  if (skin || look) {
    const saved = fixtureSnapshot.ui["ui.skin"];
    fixtureSnapshot.ui["ui.skin"] = {
      ...(saved && typeof saved === "object" && !Array.isArray(saved) ? saved : {}),
      ...(look ? JSON.parse(look) : {}),
      ...(skin ? { id: skin } : {}),
    };
  }
  if (params.has("air")) {
    fixtureSnapshot.ui["ui.overlay"] = { ...fixtureSnapshot.ui["ui.overlay"] as object, showExperimentalFeatures: true, airPredictionEnabled: true, airMinimized: false };
  }
  if (options.collapsed || options.playerPreview) {
    const overlay = fixtureSnapshot.ui["ui.overlay"];
    fixtureSnapshot.ui["ui.overlay"] = {
      ...(overlay && typeof overlay === "object" && !Array.isArray(overlay) ? overlay : {}),
      expanded: !options.collapsed, autoExpand: false,
    };
  }
  if (params.has("ended") && fixtureSnapshot.current) {
    const mode = params.get("ended");
    const sample = fixtureMatches.find(m => mode === "win" ? m.won === true : mode === "loss" ? m.won === false
      : mode === "draw" ? m.isDraw : mode === "pending" ? m.report.state === "pending" : false);
    fixtureSnapshot.current.matchId = sample?.matchId ?? 8999927;
    fixtureSnapshot.current.phase = "ended";
    fixtureSnapshot.current.endedAt = Date.now();
    fixtureSnapshot.alert = null;
  }
  if (params.has("deployment") && fixtureSnapshot.current) {
    fixtureSnapshot.current.phase = "deployment";
    fixtureSnapshot.current.clock = { startAt: Date.now() + 65000, source: "logEstimate" };
    fixtureSnapshot.alert = null;
  }
  if (params.has("custom") && fixtureSnapshot.current) {
    const m = fixtureSnapshot.current;
    m.mode = "custom";
    m.players = m.players.filter(p => [101, 201, 202].includes(p.id));
    m.players.find(p => p.id === 201)!.team = "spectators";
    m.teams = m.teams.map(t => ({ ...t, players: 1, rated: 1 }));
  }
  if (params.has("pve") && fixtureSnapshot.current) {
    const m = fixtureSnapshot.current;
    m.mode = "pve"; m.scenario = "Example_Skirmish";
    m.players = m.players.filter(p => p.team === "bravo").slice(0, 2);
    m.teams = m.teams.map(t => ({ ...t, players: t.team === "bravo" ? 2 : 0 }));
  }
  if (new URLSearchParams(location.search).has("pregame") && fixtureSnapshot.current) {
    const m = fixtureSnapshot.current;
    fixtureSnapshot.alert = null;
    m.phase = "waitingRoom"; m.rosterKnown = false; m.clock = null;
    m.players = []; m.teams = [];
  }
  if (params.has("connecting") && fixtureSnapshot.current) {
    const m = fixtureSnapshot.current;
    fixtureSnapshot.alert = null;
    m.phase = "loading"; m.clock = null; m.rosterKnown = false; m.selfTeam = null;
    m.players = m.players.filter(p => [101, 104, 201, 202, 204].includes(p.id)).map(p => ({ ...p, team: null }));
    m.connectingNames = [...m.players.map(p => p.name!), "Kestrel", "Echo"];
    m.pendingNames = { Kestrel: "searching", Echo: "missing" };
    m.inferredParties = [[201, 202], [101, 104]];
    m.inferredTeammates = [201];
    m.teams = []; m.labels = {};
    fixtureSnapshot.reminders = [];
  }
  // Independent links into the actual overlay. Keep the opening fixture at deployment
  // until the reviewer chooses the next scene, even if the tab stays open for a while.
  const lineupScene = params.get("lineupScene");
  if (["waiting", "opening", "later"].includes(lineupScene ?? "") && fixtureSnapshot.current) {
    const m = fixtureSnapshot.current;
    m.mode = "ranked";
    m.phase = lineupScene === "waiting" ? "waitingRoom" : lineupScene === "opening" ? "deployment" : "inBattle";
    m.clock = lineupScene === "later" ? { startAt: Date.now() - 180_000, source: "logEstimate" } : null;
    fixtureSnapshot.alert = null;
    fixtureSnapshot.reminders = [];
    fixtureSnapshot.ui["ui.overlay"] = {
      ...fixtureSnapshot.ui["ui.overlay"] as object, width: 340, scale: 1, expanded: true, autoExpand: false, airMinimized: false,
    };
    const unnamed = m.players.find(p => p.id === 103);
    if (unnamed) unnamed.name = unnamed.logName = "Cypress";
    if (lineupScene === "waiting") {
      m.rosterKnown = false; m.selfTeam = null; m.teams = [];
      m.connectingNames = m.players.map(p => p.logName ?? p.name ?? "").filter(Boolean);
      m.players = m.players.filter(p => p !== unnamed).map(p => ({ ...p, team: null }));
      m.pendingNames = { Cypress: "searching" };
      m.inferredParties = []; m.inferredTeammates = [];
    }
  }
  if (params.has("replay") && fixtureSnapshot.current) {
    const id = Number(params.get("replay")) || 8999927;
    fixtureSnapshot.replay = {
      matchId: id, map: "Baltiisk",
      players: fixtureSnapshot.current.players.filter(p => p.team).map(p => ({
        id: p.id, name: p.name, team: p.team!,
      })),
    };
  }
  const adaptive = adaptiveMode(params);
  if (!adaptive && options.fitOverlay) {
    // The legacy dev page deliberately previews the free sidebar without a game viewport.
    fixtureSnapshot.ui["ui.overlay"] = { ...fixtureSnapshot.ui["ui.overlay"] as object, adaptiveLayout: false };
  }
  if (adaptive) {
    setAdaptiveScene(adaptive, previewStages.find(s => s === params.get("stage")) ?? "loading");
    fixtureSnapshot.ui["ui.overlay"] = {
      ...fixtureSnapshot.ui["ui.overlay"] as object,
      adaptiveLayout: true, autoExpand: true, showExperimentalFeatures: false, airPredictionEnabled: false,
    };
  }
  let lastReminderId = Math.max(0, ...fixtureSnapshot.reminders.map(r => r.id));
  let overlayLocked = options.locked ?? false;
  const airState = adaptive || params.has("noair") ? null : previewAir();
  let banMonitorEnabled = false;
  let banMonitorAll = false;
  let demoNotice = params.has("notice");
  const appStatus = () => ({
    banMonitorEnabled,
    banMonitorAll,
    notice: !demoNotice ? null : params.get("notice") === "1.0.0"
      ? { id: "release-1.0.0", kind: "release", title: "🎉 BAX v1.0.0 正式版发布", text: "BAX 终于迎来了第一个正式版本！" }
      : { id: "dev-notice", kind: "bans", checkedAt: 1796853600, players: [[201, "Dune"]] },
    windowCaptureAvailable: false,
    update: { currentVersion: "0.2.0", canInstall: true, automatic: localStorage.getItem("bax.dev.automaticUpdates") !== "false", build: "安装版", state: "available", version: "0.2.1", notes: "预览数据：常用专精与自动更新。", downloaded: 0, total: null, message: "发现新版本 0.2.1" },
    overlayVisible: true,
    overlayLocked,
    hotkeyErrors: [],
    dataDir: "C:\\Users\\example\\AppData\\Local\\BAX",
    diagDir: "C:\\Users\\example\\AppData\\Local\\BAX\\diag",
    diagLockedBy: null,
    diagError: null,
  });
  mockIPC((cmd, args) => {
    switch (cmd) {
      case "get_game_autostart": return localStorage.getItem("bax.dev.gameAutostart") === "true";
      case "set_game_autostart":
        localStorage.setItem("bax.dev.gameAutostart", String((args as { enabled: boolean }).enabled));
        return null;
      case "pick_log_dir":
        return previewLogDir;
      case "pick_log_files":
        return [`${previewLogDir}\\选中的日志.log`];
      case "import_history": {
        const count = (args as { files?: string[] }).files?.length ?? 3;
        fixtureSnapshot.archive.seq++;
        fixtureSnapshot.archive.contextSeq++;
        fixtureSnapshot.archive.resetSeq = fixtureSnapshot.archive.seq;
        fixtureSnapshot.archive.playerRevisions = {};
        void emit("bax://snapshot", structuredClone(fixtureSnapshot));
        return { files: count, matches: count, failed: 0 };
      }
      case "reveal_file_location":
        return null;
      case "open_match_report_file":
        return `C:\\BAX\\match-reports\\fight_${(args as { id: number }).id}.json`;
      case "locate_match_file": {
        const { id } = args as { id: number };
        return id === fixtureSnapshot.current?.matchId && fixtureSnapshot.log.file
          ? { kind: "gameLog", path: fixtureSnapshot.log.file }
          : { kind: "report", path: `C:\\BAX\\match-reports\\fight_${id}.json` };
      }
      case "set_log_dir":
      case "set_log_file": {
        const selectedFile = (args as { file?: string }).file ?? null;
        const dir = selectedFile ? selectedFile.slice(0, selectedFile.lastIndexOf("\\")) : (args as { dir: string | null }).dir;
        const pending = { searching: dir == null, dir, selectedFile, file: null, ready: false, error: null };
        fixtureSnapshot.log = pending;
        fixtureSnapshot.revision++;
        void emit("bax://snapshot", structuredClone(fixtureSnapshot));
        window.setTimeout(() => {
          if (fixtureSnapshot.log !== pending) return;
          const found = dir ?? previewLogDir;
          fixtureSnapshot.log = { searching: false, dir: found, selectedFile, file: selectedFile ?? (found ? "Gamelog__preview.log" : null), ready: !!found, error: null };
          fixtureSnapshot.revision++;
          void emit("bax://snapshot", structuredClone(fixtureSnapshot));
        }, 300);
        return null;
      }
      case "reserve_reminder_id":
        return ++lastReminderId;
      case "data_health": {
        const count = (state: (typeof fixtureMatches)[number]["report"]["state"]) => fixtureMatches.filter(m => m.report.state === state).length;
        return {
          archive: {
            logMatches: fixtureHistory.length, players: fixtureHits("").length, reports: count("ready"),
            missing: count("pending") + count("gaveUp"), cancelled: count("cancelled"),
            pending: count("pending"), retryable: count("gaveUp"), retryLimit: 10,
          },
          cacheBytes: 0, replayBytes: 4362076,
        };
      }
      case "retry_missing_reports": {
        const missed = fixtureHistory.filter(m => m.report.state === "gaveUp").slice(0, 10);
        for (const row of missed) row.report = { state: "pending", attempts: 0, nextAt: Date.now() };
        return missed.length;
      }
      case "api_request_counts":
        return { stb: 128, batrace: 36, total: 164 };
      case "check_data_sources":
        return new Promise(resolve => setTimeout(() => resolve([
          { name: "主源 · 玩家资料", available: true, message: "样本查询成功", latencyMs: 180, checkedAt: Math.floor(Date.now() / 1000) },
          { name: "主源 · 战报样本", available: true, message: "样本查询成功", latencyMs: 240, checkedAt: Math.floor(Date.now() / 1000) },
          { name: "主源 · 近期对局", available: true, message: "样本查询成功", latencyMs: 180, checkedAt: Math.floor(Date.now() / 1000) },
          ...["社区标记", "昵称搜索"].map(name => ({ name: `BATrace · ${name}`, available: false, message: "接口返回 HTTP 404，未通过样本检查", latencyMs: 120, checkedAt: Math.floor(Date.now() / 1000) })),
        ]), 900));
      case "get_snapshot":
        return structuredClone(fixtureSnapshot);
      case "set_ui_setting": {
        const { key, value } = args as { key: string; value: JsonValue };
        fixtureSnapshot.ui[key] = value;
        fixtureSnapshot.revision++;
        const savedUi = JSON.parse(localStorage.getItem("bax.dev.ui") ?? "{}");
        savedUi[key] = value;
        localStorage.setItem("bax.dev.ui", JSON.stringify(savedUi));
        void emit("bax://snapshot", structuredClone(fixtureSnapshot));
        return null;
      }
      case "get_app_status":
        return appStatus();
      case "ban_history":
        return emptyPlayers ? [] : [
          { id: 201, name: "Dune", checkedAt: 1796853600 },
          ...(banMonitorAll ? [{ id: 101, name: "Ash", checkedAt: null }] : []),
        ];
      case "data_transfer": {
        const { action, english } = args as { action: string; english: boolean };
        if (action === "export") return english ? "Preview only · BAX-example.db" : "仅预览 · BAX-example.db";
        if (action === "open") return english ? "Preview: opens File Explorer in BAX." : "预览：桌面版会打开数据文件夹。";
        if (action === "import") return english ? "Preview: choose a backup and confirm before restarting." : "预览：桌面版会让你选择备份文件，确认后重启迁入。";
        return english ? "Preview: choose an empty folder and confirm the move." : "预览：桌面版会让你选择一个空文件夹，确认后迁移。";
      }
      case "set_ban_monitor":
        banMonitorEnabled = Boolean((args as { enabled: boolean }).enabled);
        banMonitorAll = Boolean((args as { allBans: boolean }).allBans);
        void emit("bax://app", appStatus());
        return null;
      case "notice_presented":
        demoNotice = false;
        void emit("bax://app", appStatus());
        return null;
      case "set_overlay_locked": {
        overlayLocked = Boolean((args as { locked?: boolean }).locked);
        void emit("bax://app", appStatus());
        return null;
      }
      case "set_air_lineup": {
        const { matchKey, lineup } = args as { matchKey: string; lineup: RosterLineup };
        const m = fixtureSnapshot.current;
        if (!airState || !m || matchKey !== airState.enemy.matchKey) throw Error("Stale preview match");
        airState.enemy = previewEnemy(lineup, airState.enemy.revision + 1);
        const revision = airState.enemy.revision;
        return emit("bax://air", structuredClone(airState)).then(() => revision);
      }
      case "get_air_status":
        return airState;
      case "get_overlay_viewport":
        return adaptive ? { x: 0, y: 0, width: innerWidth * devicePixelRatio, height: innerHeight * devicePixelRatio } : null;
      case "fit_overlay":
        if (adaptive) options.fitOverlay?.(args as PreviewFit);
        return null;
      case "reset_overlay_docks":
        if (adaptive) options.resetDocks?.();
        return null;
      case "get_overlay_cover":
        if (adaptive) return { active: false, width: 0, height: 0 };
        return params.has("cover") ? { active: true, width: 622, height: 115 } : { active: false, width: 0, height: 0 };
      case "export_diag":
        return "C:\\Users\\example\\AppData\\Local\\BAX\\diag\\export\\bax-diag-20261117-203015.txt";
      case "set_automatic_updates": {
        const enabled = (args as { enabled: boolean }).enabled;
        localStorage.setItem("bax.dev.automaticUpdates", String(enabled));
        void emit("bax://app", appStatus());
        return null;
      }
      case "check_update":
      case "install_update":
      case "open_releases":
        return null;
      case "radar_distributions": {
        const ids = new Set(fixtureMatches.flatMap(m => fixtureReport(m.matchId)?.analysis?.players.map(p => p.id) ?? []));
        const axes = [...combatAxes, ...preferenceAxes];
        const series = axes.map(() => ({ values: [] as number[], games: 0, matches: new Set<number>() }));
        for (const id of ids) {
          const fights = playerFights(id);
          const stats = playerAverages(fights);
          [...stats.combat, ...stats.preferences].forEach((value, i) => {
            const games = i === 0 ? stats.destructionGames : i === 2 ? stats.lossGames : i < 3 ? stats.games : i === 3 ? stats.efficiencyGames : stats.preferenceGames;
            if (value == null || !games) return;
            series[i].values.push(value);
            series[i].games += games;
          });
          for (const fight of fights) {
            const sample = playerAverages([fight]);
            series.forEach((s, i) => {
              if (i === 0 ? sample.destructionGames : i === 2 ? sample.lossGames : i < 3 ? sample.games : i === 3 ? sample.efficiencyGames : sample.preferenceGames) s.matches.add(fight.matchId);
            });
          }
        }
        return Object.fromEntries(axes.map((axis, i) => [axis.key, {
          values: series[i].values.sort((a,b) => a-b), playerGames: series[i].games, matches: series[i].matches.size,
        }]));
      }
      case "unit_preferences": {
        const { ids } = args as { ids: number[] };
        return Object.fromEntries(ids.flatMap(id => {
          const { preferences, preferenceGames } = playerAverages(playerFights(id));
          if (!preferenceGames) return [];
          const percents = Object.fromEntries(preferenceAxes.map((axis, i) => [axis.key, preferences[i]]));
          return [[id, { percents, games: preferenceGames }]];
        }));
      }
      case "maggot_scores": {
        const { ids } = args as { ids: number[] };
        const sample: Record<number, number> = { 101: 2.0, 102: 4.3, 201: 7.6, 202: 6.1, 204: 9.2 };
        return params.has("maggotDemo") && reportMode === "ranked"
          ? Object.fromEntries(ids.filter(id => id in sample).map(id => [id, sample[id]])) : {};
      }
      case "strength_ratings": {
        const { ids } = args as { ids: number[] };
        const sample: Record<number, StrengthRating> = {
          101: { score: 88.4, grade: "A+", style: "frontline", matches: 42, summaries: 30, career: true, smurf: false },
          102: { score: 66.1, grade: "B+", style: "mixed", matches: 17, summaries: 0, career: true, smurf: false },
          201: { score: 73.0, grade: "A-", style: null, matches: 0, summaries: 0, career: true, smurf: true },
          202: { score: 47.5, grade: "C", style: "support", matches: 9, summaries: 0, career: true, smurf: false },
          204: { score: 24.9, grade: "D", style: "support", matches: 5, summaries: 0, career: false, smurf: false },
        };
        return params.has("ratingDemo") && reportMode === "ranked"
          ? Object.fromEntries(ids.filter(id => id in sample).map(id => [id, sample[id]])) : {};
      }
      case "lookup_strength": return null;
      case "player_overview": {
        const { id } = args as { id: number };
        const fights = playerFights(id);
        const { games, destructionGames, lossGames, efficiencyGames, combat, preferences, preferenceGames } = playerAverages(fights);
        const percents = Object.fromEntries(preferenceAxes.map((axis, i) => [axis.key, preferences[i]]));
        const profile = !emptyPlayers || (knownPlayers.has(id) && refreshedAt.has(id)) ? fixtureDetail(id)?.profile : null;
        return { profile: profile ?? null, games, destructionGames, lossGames, efficiencyGames, combat,
          preference: preferenceGames ? { games: preferenceGames, percents } : null,
          deployed: preferredModels(fights, false), opening: preferredModels(fights, true) };
      }
      case "match_team_overview": {
        const { id, choices, history } = args as { id: number; choices: TeamFactionChoices; history: boolean };
        const report = history ? fixtureReport(id) : null;
        const match = history
          ? report?.analysis && { matchId: id, rosterKnown: true, phase: "ended", mode: report.mode, players: report.analysis.players }
          : fixtureSnapshot.current;
        if (!match?.rosterKnown || match.matchId !== id) return [];
        return (["alpha", "bravo"] as const).map((team): TeamOverview => {
          const rosterSize = new Set(match.players.filter(p => p.team === team && p.id > 0).map(p => p.id)).size;
          const factionConfirmed = match.phase === "ended";
          const faction = factionConfirmed ? team === "alpha" ? (match.mode === "custom" ? "mixed" : "us") : "ru" : choices[team];
          const units = [];
          if (faction === "us" || faction === "mixed") units.push({ id: 29, name: "LAV-25", class: "recon" as const });
          if (faction === "ru" || faction === "mixed") units.push({ id: 31, name: "Tor", class: "airDefense" as const });
          const loaded: TeamOverview["deployed"]["top"] = units.map(unit => ({
            unit, variantKey: unit.id === 29 ? "29:[19]" : "31:[372]",
            configuration: unit.id === 29 ? ["现代化改装 · A2型装甲, 光学系统, 烟雾弹"] : ["武器系统 · 16x 导弹"],
            cost: unit.id === 29 ? 70 : 200, thumbnail: null, games: 8, score: unit.id === 29 ? 3150 : 3200,
          }));
          if (faction === "us" || faction === "mixed") {
            const unit = { id: 299, name: "B-2 Spirit", class: "jet" as const };
            loaded.push(
              { unit, variantKey: "299:[1083]", cost: 1400, configuration: ["弹舱 · B61-12型战术核弹"], thumbnail: null, games: 2, score: 2800 },
              { unit, variantKey: "299:[1082]", cost: 900, configuration: ["弹舱 · 16x AGM-158 JASSM"], thumbnail: null, games: 4, score: 3600 },
            );
          }
          if (faction === "ru" || faction === "mixed") {
            loaded.push({
              unit: { id: 168, name: "Su-34", class: "jet" }, variantKey: "168:[1136,1141,1155,1168]", cost: 420,
              configuration: ["机腹挂架 · 1x Kh-59MK巡航导弹", "内侧挂架 · 2x Kh-31P反辐射导弹",
                "中间挂架 · 4x FAB-500ShL高阻炸弹", "外侧挂架 · 2x R-73近程空空导弹"],
              thumbnail: "RU_SU34-Label.webp", games: 7, score: 4200,
            });
          }
          if (faction === "us" || faction === "mixed") {
            loaded.push({
              unit: { id: 8, name: "AH-64D Longbow", class: "helicopter" }, variantKey: "8:[346,350]", cost: 250,
              configuration: ["内侧挂架 · 8x 地狱火-L导弹(射后不管)(Hellfire-L F&F)", "外侧挂架 · 38x 九头蛇火箭弹 (Hydra)"],
              thumbnail: "US_AH64_LONGBOW-Label.webp", games: 9, score: 4500,
            });
          }
          return {
            team, faction, factionConfirmed, rosterSize, sampledPlayers: Math.max(0, rosterSize - 1),
            combat: team === "alpha" ? [6100, 2.2, 6300, 260] : [5350, 3.1, 5800, 245],
            combatSamples: [42, 48, 42, 46],
            preference: faction ? { games: 36, percents: { recon: 12, infantry: 14, ifv: 6, tank: 20,
              artillery: 8, airDefense: 11, helicopter: 9, jet: 20 } } : null,
            deployed: { samples: faction ? 30 : 0, totalScore: loaded.reduce((sum, unit) => sum + unit.score, 0),
              top: loaded },
            opening: { samples: faction ? 24 : 0, totalScore: 0,
              top: loaded.map(unit => ({ ...unit, score: 0, games: Math.min(unit.games, 6) })) },
            nuclear: faction ? { chance: team === "alpha" ? 0.28 : 0, players: Math.max(0, rosterSize - 1),
              samples: 30, observedSamples: 34 } : null,
          };
        });
      }
      case "player_fights": {
        const id = Number((args as { id: number }).id);
        const at = localStorage.getItem(`bax.dev.fightQuery.${id}`);
        const fights = playerFights(id);
        return { hasSyncedFights: at != null, lastQueriedAt: at == null ? null : Number(at),
          sync: { completedAt: at == null ? null : Number(at), retryAt: null }, fights };
      }
      case "stop_player_fights": return null;
      case "sync_player_fights":
        localStorage.setItem(`bax.dev.fightQuery.${(args as { id: number }).id}`, String(Date.now()));
        return { stopped: false, saved: 3, reused: 6, skipped: 0, failure: null };
      case "refresh_player": {
        const { id } = args as { id: number };
        knownPlayers.add(id);
        refreshedAt.set(id, Date.now());
        return null;
      }
      case "save_batrace_player": {
        const { hit } = args as { hit: { id: number } };
        knownPlayers.add(hit.id);
        viewedAt.set(hit.id, Date.now());
        return null;
      }
      case "roster_teammates": {
        const { owner, changes } = args as { owner: number; changes: Record<number, boolean> };
        const key = `bax.dev.rosterTeammates.${owner}`;
        const ids = new Set<number>(JSON.parse(localStorage.getItem(key) ?? "[]"));
        for (const [id, ally] of Object.entries(changes)) {
          if (ally) ids.add(Number(id)); else ids.delete(Number(id));
        }
        if (Object.keys(changes).length) localStorage.setItem(key, JSON.stringify([...ids]));
        return [...ids];
      }
      case "player_detail": {
        const { id } = args as { id: number };
        const detail = fixtureDetail(id);
        if (!detail || (emptyPlayers && !knownPlayers.has(id))) return null;
        const at = refreshedAt.get(id);
        if (!emptyPlayers) return { ...detail, fetchedAt: at ?? detail.fetchedAt };
        return { ...detail, firstSeenAt: null, lastSeenAt: null, logName: null,
          fetchedAt: at ?? null, profile: at == null ? null : detail.profile };
      }
      case "career_summary": return study.career((args as { filter: Partial<StudyFilter> }).filter);
      case "study_export": return study.page((args as { filter: Partial<StudyFilter> }).filter, Number.MAX_SAFE_INTEGER).rows;
      case "study_page": {
        const { filter, limit, offset } = args as { filter: Partial<StudyFilter>; limit: number; offset: number };
        return study.page(filter, limit, offset);
      }
      case "match_journal": return study.read((args as { id: number }).id);
      case "save_match_journal": {
        const { id, journal } = args as { id: number; journal: MatchJournal };
        return study.save(id, journal);
      }
      case "match_history": {
        const { query = "", player, limit = 100, offset = 0 } = args as { query?: string; player?: number; limit?: number; offset?: number };
        const q = query.trim().toLowerCase();
        const members = fixtureHits("").map(hit => ({
          ...hit, matches: new Set(fixtureDetail(hit.id)?.matches.map(row => row.matchId)),
        }));
        return fixtureHistory.filter(row => {
          const roster = members.filter(p => p.matches.has(row.matchId));
          return (!player || roster.some(p => p.id === player)) && (!q || row.matchId === Number(q)
            || row.map?.toLowerCase().includes(q) || roster.some(p => p.id === Number(q)
              || p.name?.toLowerCase().includes(q) || p.logName?.toLowerCase().includes(q)));
        }).slice(offset, offset + limit);
      }
      case "open_batrace_bans":
        window.open("https://dash.batrace.top/trace-express?tab=bans", "_blank", "noopener,noreferrer");
        return null;
      case "open_batrace_player":
        window.open(`https://dash.batrace.top/player/${Number((args as { id: number }).id)}`, "_blank", "noopener,noreferrer");
        return null;
      case "has_match_replay": {
        const { id } = args as { id: number };
        return replayFiles.has(id) || params.has("localReplay") && !!fixtureReport(id);
      }
      case "replay_scene": {
        // ?replayScene=<比赛编号> 读本机 .local/replay-scenes 里 bax replay-scene 导出的真实对局，否则用虚构场景
        const { id } = args as { id: number };
        const local = replayFiles.has(id) || params.has("replayScene") || (params.has("localReplay") && fixtureReport(id));
        return local ? replayScene(id) : null;
      }
      case "match_destructions":
      case "match_replay":
      case "download_replay":
      case "download_replay_file":
      case "import_replay": {
        const id = cmd === "import_replay"
          ? Number(params.get("importReplay") ?? fixtureMatches[4].matchId)
          : (args as { id: number }).id;
        if (cmd === "match_replay" && !params.has("localReplay")) return replayFiles.get(id) ?? null;
        const roster = fixtureReport(id)?.analysis?.players ?? [];
        if (!roster.length && cmd === "match_destructions") return null;
        if (!roster.length) throw new Error("官方暂未提供本场回放");
        const replay: MatchReplay = {
          matchId: id, path: `C:\\BAX\\replays\\fight_${id}.replay.zip`, deathCount: 1,
          players: roster.map((p, i) => ({
            id: p.id, name: p.name, units: [{
              netId: 301 + i, name: p.units[0]?.unitName ?? "测试单位",
              kills: i === 0 ? [{ seconds: 95, victimNetId: 302 }] : [],
            }]
          })),
        };
        if (cmd === "match_destructions") return { updatedUnitValues: false, matchId: id, deathCount: replay.deathCount, players: replay.players };
        replayFiles.set(id, replay);
        if (cmd === "download_replay_file") return null;
        return cmd === "match_replay" ? replay : replayScene(id);
      }
      case "lookup_match_report":
        if (!fixtureReport(Number((args as { id: number }).id))) throw new Error("预览中没有此战报");
        return null;
      case "match_report": {
        const report = fixtureReport(Number((args as { id?: number } | undefined)?.id));
        if (report && !fixtureHistory.some(r => r.matchId === report.matchId)) {
          report.selfId = null;
          report.selfTeam = null;
          report.map = null;
        }
        if (report && reportMode !== "ranked") {
          report.mode = reportMode;
          if (reportMode === "pve") {
            report.analysis = null;
            report.supply = [];
          }
          report.specs = {};
        }
        return report;
      }
      case "set_player_favorite": {
        const { id, favorite } = args as { id: number; favorite: boolean };
        const key = `bax.dev.favorite.${id}`;
        if (favorite) localStorage.setItem(key, "1");
        else localStorage.removeItem(key);
        return null;
      }
      case "search_players": {
        const { query = "", sort = "recent", filter = "all", limit = 80, offset = 0 } = args as { query?: string; sort?: string; filter?: string; limit?: number; offset?: number };
        const hits = fixtureHits(query).filter(p => !emptyPlayers || knownPlayers.has(p.id))
          .map(p => ({ ...p, lastSeenAt: Math.max(emptyPlayers ? 0 : p.lastSeenAt ?? 0, viewedAt.get(p.id) ?? 0) || null,
            encounters: emptyPlayers ? 0 : p.encounters }))
          .filter(p => {
            if (filter === "abnormal" || filter.startsWith("abnormal:")) {
              const tags = p.observedWarnings?.split("、") ?? [];
              if ((p.traceCount ?? 0) > 0) tags.push("标");
              if (p.level != null && p.rating != null && ((p.level < 30 && p.rating > 2000) || (p.level < 50 && p.rating > 2500))) tags.push("小");
              return filter === "abnormal" ? tags.length > 0 : tags.includes(filter.slice("abnormal:".length));
            }
            switch (filter) {
              case "favorite": return p.isFavorite;
              case "noted": return p.hasNote;
              case "rated": return p.rating != null;
              case "encountered": return p.encounters > 0;
              default: return true;
            }
          });
        const relations = currentRelations(fixtureSnapshot.current);
        const tier = (p: (typeof hits)[number]) => {
          if (p.id === fixtureSnapshot.selfId) return 0;
          if (relations.has(p.id)) return 1;
          return p.isFavorite ? 2 : 3;
        };
        hits.sort((a, b) => {
          const exact = Number(b.id === Number(query.trim())) - Number(a.id === Number(query.trim()));
          if (exact) return exact;
          if (sort === "recent" || sort === "default") {
            return tier(a) - tier(b) || (b.lastSeenAt ?? 0) - (a.lastSeenAt ?? 0) || a.id - b.id;
          }
          const priority = Number(relations.has(b.id)) - Number(relations.has(a.id));
          if (priority) return priority;
          if (sort === "name") return (a.name ?? a.logName ?? "").localeCompare(b.name ?? b.logName ?? "");
          if (sort === "ratingDesc" || sort === "ratingAsc") return Number(a.rating == null) - Number(b.rating == null) || ((a.rating ?? 0) - (b.rating ?? 0)) * (sort === "ratingDesc" ? -1 : 1);
          return Number(b.id === fixtureSnapshot.selfId) - Number(a.id === fixtureSnapshot.selfId) || b.encounters - a.encounters;
        });
        return hits.slice(offset, offset + limit);
      }
      case "cached_badge_profiles": {
        const { ids } = args as { ids: number[] };
        return Object.fromEntries(fixtureHits("").filter(p => ids.includes(p.id) && (!emptyPlayers || knownPlayers.has(p.id)))
          .map(p => [p.id, { level: p.level, rating: p.rating, rank: p.rank, traceCount: p.traceCount }]));
      }
      case "search_batrace_players": {
        const query = (args as { query: string }).query.trim().toLowerCase();
        const players = fixtureHits("").map(hit => ({
          id: hit.id, name: hit.name ?? "", level: hit.level, steam_id: fixtureDetail(hit.id)?.steamId ?? null,
        })).filter(p => query && (p.name.toLowerCase().includes(query) || String(p.id) === query || p.steam_id === query));
        return { players, count: players.length };
      }
      default:
        // 事件订阅、窗口大小等调用一律当作成功
        return null;
    }
  }, { shouldMockEvents: true });
}
