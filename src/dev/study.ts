// 开发页专用：仅用 fixture 中的虚构比赛模拟 IPC。刷新页面即恢复，绝不写入本机库。
import type { FightPerformance } from "../shared/bindings/FightPerformance";
import type { PlayerReport } from "../shared/bindings/PlayerReport";
import type { CareerSummary } from "../shared/bindings/CareerSummary";
import type { StudyFilter } from "../shared/bindings/StudyFilter";
import type { StudyPage } from "../shared/bindings/StudyPage";
import type { StudyRow } from "../shared/bindings/StudyRow";
import type { StudyTotals } from "../shared/bindings/StudyTotals";
import type { MatchJournal } from "../shared/bindings/MatchJournal";
import { playerAverages } from "../shared/player-analysis";
import { mapLabel } from "../shared/format";
import { emptyFilter, localDay } from "../main/study/filters";
import { fixtureHistory, fixtureMatches, fixtureReport, fixtureSnapshot } from "./fixture";

const queueOf = (r: StudyRow) => r.journal.queue === "unknown" ? r.detectedQueue : r.journal.queue;

export function demoTotals(rows: StudyRow[]): StudyTotals {
  const count = (test: (row: StudyRow) => boolean) => rows.filter(test).length;
  const wins = count(r => r.outcome === "win"), losses = count(r => r.outcome === "loss");
  const ratings = rows.flatMap(r => [r.ratingBefore, r.ratingAfter]).filter(v => v != null);
  const deltas = rows.map(r => r.ratingDelta).filter(v => v != null);
  return {
    total: rows.length, wins, losses, draws: count(r => r.outcome === "draw"),
    cancelled: count(r => r.outcome === "cancelled"), unknown: count(r => r.outcome === "unknown"),
    winRate: wins + losses ? wins / (wins + losses) : null, ready: count(r => r.report.state === "ready"),
    dated: count(r => r.at != null), remoteOnly: count(r => !r.hasLocalLog),
    rated: deltas.length, ratingDelta: deltas.length ? deltas.reduce((a,b) => a+b) : null,
    peakRating: ratings.length ? Math.max(...ratings) : null,
    performanceSamples: count(r => !!r.performance), identifiedSpecs: count(r => !!r.specs.length),
    identifiedFaction: count(r => !!r.faction), knownVersion: count(r => !!r.version),
    knownQueue: count(r => queueOf(r) !== "unknown"),
  };
}

function demoPerformance(player: PlayerReport): FightPerformance {
  return {
    kills: player.destruction ?? 0, losses: player.losses ?? 0,
    destructionScore: player.destructionScore, lossScore: player.lossesScore,
    objectives: player.objectives ?? 0, suppliedAllies: player.supplyByAllies ?? 0,
    spawnedScore: player.spawnedScore,
  };
}

function pairedScores(games: FightPerformance[]) {
  let pairedDestructionScore = 0, pairedLossScore = 0, valueRatioSamples = 0;
  for (const g of games) {
    if (g.destructionScore == null || g.lossScore == null) continue;
    pairedDestructionScore += g.destructionScore;
    pairedLossScore += g.lossScore;
    valueRatioSamples++;
  }
  return { pairedDestructionScore, pairedLossScore, valueRatioSamples };
}

function demoPercentiles(rows: StudyRow[]): CareerSummary["percentiles"] {
  const mine: FightPerformance[] = [];
  const peers = new Map<number, FightPerformance[]>();
  for (const row of rows) {
    if (!row.performance) continue;
    mine.push(row.performance);
    for (const p of fixtureReport(row.matchId)?.analysis?.players ?? []) {
      if (p.id === row.selfId || p.team === "spectators") continue;
      const games = peers.get(p.id) ?? [];
      games.push(demoPerformance(p));
      peers.set(p.id, games);
    }
  }
  function mean(games: FightPerformance[], key: keyof FightPerformance) {
    const values = games.map(g => g[key]).filter(v => v != null);
    return values.reduce((a, b) => a + b, 0) / values.length;
  }
  function rank(key: keyof FightPerformance | "valueRatio") {
    const metric = (games: FightPerformance[]) => {
      if (key !== "valueRatio") return mean(games, key);
      const p = pairedScores(games);
      return p.pairedDestructionScore / p.pairedLossScore;
    };
    const value = metric(mine);
    let players = 0, beaten = 0;
    if (Number.isFinite(value)) {
      for (const games of peers.values()) {
        const other = metric(games);
        if (!Number.isFinite(other)) continue;
        players++;
        if (key === "losses" || key === "lossScore" ? value < other : value > other) beaten++;
      }
    }
    return { players, beaten };
  }
  return {
    kills: rank("kills"), losses: rank("losses"), objectives: rank("objectives"), suppliedAllies: rank("suppliedAllies"),
    destructionScore: rank("destructionScore"), lossScore: rank("lossScore"), spawnedScore: rank("spawnedScore"), valueRatio: rank("valueRatio"),
  };
}

export function createStudyDemo(params: URLSearchParams, hasReplay: (id: number) => boolean) {
  const journals = new Map<number, MatchJournal>();
  function read(id: number): MatchJournal {
    const original = journals.get(id);
    if (original) return original;
    const favorite = id === fixtureMatches[6].matchId;
    return { revision: 0, favorite, queue: favorite ? "party" : id === fixtureMatches[7].matchId ? "solo" : "unknown",
      note: favorite ? "Review" : "", tags: favorite ? ["Review"] : [], bookmarks: [] };
  }
  function save(id: number, journal: MatchJournal) {
    const current = read(id);
    if (JSON.stringify({ ...journal, revision: current.revision }) === JSON.stringify(current)) return current;
    if (journal.revision !== current.revision) throw Error("比赛笔记已更新，请重新读取后再保存");
    const next = { ...journal, revision: current.revision + 1 };
    journals.set(id, next);
    return next;
  }

  const roster = fixtureSnapshot.current?.players ?? [];
  let source: StudyRow[] | undefined;
  function rows(): StudyRow[] {
    if (params.has("emptyStudy")) return [];
    source ??= fixtureMatches.map((match): StudyRow => {
      const report = fixtureReport(match.matchId);
      const player = report?.analysis?.players.find(p => p.id === fixtureSnapshot.selfId);
      const hasLocalLog = fixtureHistory.includes(match);
      const spectator = match.selfTeam === "spectators";
      const mode = !report ? "unknown" : params.has("pve") ? "pve" : params.has("custom") ? "custom" : "ranked";
      const ranked = !spectator && mode === "ranked" && player;
      const ratingBefore = ranked && !params.has("noRating") ? player.oldRating : null;
      const ratingAfter = ranked && !params.has("noRating") ? player.newRating : null;
      return {
        ...match, at: report?.analysis?.startTime ?? match.at, mode, selfId: fixtureSnapshot.selfId, hasLocalLog,
        outcome: match.report.state === "cancelled" ? "cancelled" : match.isDraw ? "draw"
          : match.won == null ? "unknown" : match.won ? "win" : "loss",
        version: hasLocalLog ? fixtureSnapshot.gameVersion : null,
        specs: ranked ? [5, 6] : [], faction: ranked ? "us" : null,
        ratingBefore, ratingAfter, ratingDelta: ratingBefore != null && ratingAfter != null ? ratingAfter - ratingBefore : null,
        performance: ranked ? demoPerformance(player) : null,
        detectedQueue: ranked && hasLocalLog && match.matchId === fixtureMatches[7].matchId ? "party" : "unknown",
        journal: read(match.matchId),
      };
    });
    return source.map(row => ({ ...row, journal: read(row.matchId) }));
  }

  function page(input: Partial<StudyFilter>, limit = 100, offset = 0): StudyPage {
    const f = { ...emptyFilter(), ...input };
    f.personal ||= f.accountId != null;
    if (f.personal) f.accountId ??= fixtureSnapshot.selfId;
    const accounts = roster.filter(p => p.isSelf).map(({ id, name }) => ({ id, name }));
    const all = rows().filter(r => (!params.has("remoteOnly") || !r.hasLocalLog)
      && (!f.personal || f.accountId != null && r.selfId === f.accountId && r.selfTeam !== "spectators"));
    const query = f.query?.trim().toLowerCase();
    const filtered = all.filter(r => {
      const j = r.journal;
      const relation = (p: typeof roster[number]) => p.id === r.selfId || r.selfTeam === "spectators"
        ? "other" : p.team === r.selfTeam ? "teammate" : "opponent";
      return (["matchId", "mode", "outcome", "map", "version", "faction"] as const).every(k => f[k] == null || f[k] === r[k])
        && (f.from == null || r.at != null && r.at >= f.from)
        && (f.to == null || r.at != null && r.at < f.to)
        && (!f.day || r.at != null && localDay(r.at) === f.day)
        && (!f.specs || String(f.specs) === String(r.specs))
        && (f.spec == null || r.specs.includes(f.spec))
        && (!f.player && !f.relation || roster.some(p => (!f.player || f.player === p.id) && (!f.relation || f.relation === relation(p))))
        && (!f.teammateId || roster.some(p => f.teammateId === p.id && relation(p) === "teammate"))
        && (!f.report || f.report === r.report.state || f.report === "missing" && !["cancelled","ready"].includes(r.report.state))
        && (f.hasReplay == null || f.hasReplay === (r.outcome !== "cancelled" && hasReplay(r.matchId)))
        && (f.favorite == null || f.favorite === j.favorite)
        && (!f.tag || j.tags.includes(f.tag)) && (!f.queue || f.queue === queueOf(r))
        && (!f.note || j.note.toLowerCase().includes(f.note.trim().toLowerCase()))
        && (f.hasNote == null || f.hasNote === !!j.note.trim())
        && (!query || r.matchId === Number(query) || mapLabel(r.map ?? "").toLowerCase().includes(query)
          || roster.some(p => p.id === Number(query) || p.name?.toLowerCase().includes(query)));
    });
    return { filter: f, rows: filtered.slice(offset, offset + limit), total: filtered.length, totals: demoTotals(filtered),
      facets: { accounts, maps: [...new Set(all.map(r => r.map).filter(v => v != null))],
        versions: [...new Set(all.map(r => r.version).filter(v => v != null))],
        specs: [...new Map(all.filter(r => r.specs.length).map(r => [String(r.specs), r.specs])).values()],
        factions: [...new Set(all.map(r => r.faction).filter(v => v != null))],
        tags: [...new Set(all.flatMap(r => r.journal.tags))] },
    };
  }

  function career(input: Partial<StudyFilter>): CareerSummary {
    const { filter, rows, facets, totals } = page({ ...input, personal: true, mode: input.mode ?? "ranked" }, Number.MAX_SAFE_INTEGER);
    const coverage = page({ ...filter, mode: null }).totals;
    function groups<T>(values: T[], matches: (row: StudyRow, key: T) => boolean) {
      return values.map(key => ({ key, totals: demoTotals(rows.filter(r => matches(r, key))) })).filter(g => g.totals.total);
    }
    const ordered = [...rows].reverse().filter(r => r.at != null);
    const dates = [...new Set(ordered.map(r => localDay(r.at!)))];
    const streaks = { current: 0, longestWin: 0, longestLoss: 0 };
    for (const r of ordered) {
      streaks.current = r.outcome === "win" ? Math.max(0, streaks.current) + 1
        : r.outcome === "loss" ? Math.min(0, streaks.current) - 1 : 0;
      streaks.longestWin = Math.max(streaks.longestWin, streaks.current);
      streaks.longestLoss = Math.max(streaks.longestLoss, -streaks.current);
    }
    const performance: CareerSummary["performance"] = {
      kills: 0, losses: 0, objectives: 0, suppliedAllies: 0, destructionScore: 0, lossScore: 0, spawnedScore: 0,
      destructionScoreSamples: 0, lossScoreSamples: 0, spawnedScoreSamples: 0,
      ...pairedScores(rows.flatMap(r => r.performance ? [r.performance] : [])),
    };
    for (const { performance: p } of rows) {
      if (!p) continue;
      for (const key of ["kills", "losses", "objectives", "suppliedAllies"] as const) performance[key] += p[key];
      for (const key of ["destructionScore", "lossScore", "spawnedScore"] as const) {
        if (p[key] == null) continue;
        performance[key] += p[key];
        performance[`${key}Samples`]++;
      }
    }
    const radar = playerAverages(rows.map(r => {
      const match = fixtureReport(r.matchId)?.analysis;
      const composition = match?.players.find(p => p.id === r.selfId)?.composition ?? [];
      return { mode: r.mode, team: r.selfTeam, performance: r.performance, composition, durationSecs: match?.durationSecs ?? null };
    }));
    return {
      filter, facets, totals, coverage, streaks, performance, radar, percentiles: demoPercentiles(rows),
      daily: groups(dates, (r, day) => r.at != null && localDay(r.at) === day),
      maps: groups(facets.maps, (r, map) => r.map === map),
      factions: groups(facets.factions, (r, faction) => r.faction === faction),
      versions: groups(facets.versions, (r, version) => r.version === version),
      specs: groups(facets.specs, (r, specs) => String(r.specs) === String(specs)),
      queues: groups(["solo", "party", "unknown"] as const, (r, queue) => queueOf(r) === queue),
      teammates: roster.map(({ id, name }) => ({ id, name, totals: page({ ...filter, teammateId: id }).totals }))
        .filter(r => r.totals.total),
      ratings: ordered.filter(r => r.ratingBefore != null || r.ratingAfter != null)
        .map(r => ({ matchId: r.matchId, at: r.at, before: r.ratingBefore, after: r.ratingAfter })),
    };
  }
  return { page, read, save, career };
}
