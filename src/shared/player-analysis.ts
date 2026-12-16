import { compactLabel, tr } from "../i18n/vue";
import type { PlayerFight } from "./bindings/PlayerFight";
import type { OpeningUnit } from "./bindings/OpeningUnit";
import type { ModelRanking } from "./bindings/ModelRanking";
import type { UnitClass } from "./bindings/UnitClass";
import type { UnitPreference } from "./bindings/UnitPreference";

// Player-level P10/P50/P90: destruction and loss use random local + external matches, recon sample B, all others sample A.
export interface RadarAxis { key:string; label:string; base:number; low:number; median:number; unit:string; symbol?:string; lowerIsBetter?:boolean }
export const combatAxes: RadarAxis[] = [
  {key:"destructionPer45", get label() { return compactLabel("击毁"); }, low:3360.378101614809, median:5876.230128690386, base:8705, get unit() { return tr("分/45分钟"); }},
  {key:"objectives", get label() { return compactLabel("占领"); }, low:1.0, median:2.2283720930232653, base:4.5, get unit() { return tr("次"); }},
  {key:"lossPer45", get label() { return tr("生存"); }, low:3525, median:6130.184010152285, base:8702.20588235294, get unit() { return tr("分/45分钟"); }, lowerIsBetter:true},
  {key:"efficiency", get label() { return tr("效率"); }, low:199.09448818897638, median:247.1240661756352, base:305.7284220209258, get unit() { return tr("分/分钟"); }},
];
export const preferenceAxes: (RadarAxis & {key:UnitClass; symbol:string; median:number})[] = [
  {key:"recon", get label() { return compactLabel("侦察"); }, get symbol() { return tr("侦"); }, low:4.89690198622153, median:11.58972355293363, base:17.94029415598852, unit:"%"},
  {key:"infantry", get label() { return tr("步兵"); }, get symbol() { return tr("步"); }, low:8.43747553776145, median:14.4199541886054, base:23.63725763901285, unit:"%"},
  {key:"ifv", get label() { return tr("步战"); }, get symbol() { return tr("战"); }, low:0.0, median:4.015658079136326, base:10.672498797419555, unit:"%"},
  {key:"tank", get label() { return tr("装甲"); }, get symbol() { return tr("装"); }, low:4.256655356180692, median:12.44204428175483, base:25.524888901797603, unit:"%"},
  {key:"artillery", get label() { return tr("火炮"); }, get symbol() { return tr("炮"); }, low:1.589082450085989, median:6.830829101133344, base:14.283573551201197, unit:"%"},
  {key:"airDefense", get label() { return tr("防空"); }, get symbol() { return tr("防"); }, low:4.493550387716513, median:10.439486461075866, base:17.386953770713202, unit:"%"},
  {key:"helicopter", get label() { return tr("直升机"); }, get symbol() { return tr("直"); }, low:3.7097886760042034, median:10.952882776357733, base:19.35276787492274, unit:"%"},
  {key:"jet", get label() { return compactLabel("固定翼"); }, get symbol() { return tr("空"); }, low:6.7236015178896995, median:23.710260487449894, base:44.493240925745894, unit:"%"},
];
export function validRadarAxis(axis: RadarAxis) {
  const low = axis.low;
  return Number.isFinite(low) && low >= 0 &&
    (Number.isFinite(axis.median) && axis.median >= low && axis.median <= axis.base) && Number.isFinite(axis.base) && axis.base > low &&
    Number.isFinite(Number.MAX_SAFE_INTEGER / (axis.base-low)) && (axis.unit !== "%" || axis.base <= 100);
}

export function calibratedPercentiles(axis: RadarAxis, sorted: readonly number[]) {
  if (sorted.length < 2) return null;
  const percentile = (p: number) => {
    const position = p * (sorted.length - 1);
    const lower = Math.floor(position);
    return sorted[lower] + (sorted[Math.ceil(position)] - sorted[lower]) * (position - lower);
  };
  const draft = { ...axis, low: percentile(0.1), median: percentile(0.5), base: percentile(0.9) };
  return validRadarAxis(draft) ? draft : null;
}

export type RadarField = "low" | "median" | "base";

export function radarFieldKey(axis: RadarAxis, field: RadarField) {
  if (field === "median") return axis.key + (axis.symbol ? ".valueReference" : ".reference");
  if (field === "low") return axis.key + (axis.symbol ? ".valueLow" : ".low");
  return axis.key + (axis.symbol ? ".valueHigh" : ".high");
}

// Values used by the last release with unversioned, value-based radar settings (v0.5.1).
const previousCombatRanges: Record<string, [number, number]> = {
  objectives: [1, 3], efficiency: [200, 340],
};
const previousPreferenceRanges: Record<string, [number, number, number]> = {
  recon: [4.781706406404668, 12.195121951219512, 22.86665379991257],
  infantry: [6.783549361660658, 15.547703180212014, 26.33417700510353],
  ifv: [0, 2.949852507374631, 13.70388713052538],
  tank: [0, 11.61524500907441, 24.091661615106798],
  artillery: [0, 5.825731222314142, 15.75657693951047],
  airDefense: [3.2090112640801007, 10.032102728731942, 19.71939394639825],
  helicopter: [0, 9.286463798530955, 19.172324990280956],
  jet: [4.79708119857165, 22.779043280182233, 47.3032252160011],
};

// Old releases wrote only overrides. Treat a stored copy of a displayed default as inherited too.
// Normalize on read so upgrading never requires a database write or opening Settings first.
function upgradeToCalibrationV2(saved: Record<string, number>): Record<string, number> {
  if (saved.calibrationVersion >= 2) return saved;
  const values = { ...saved, calibrationVersion: 2 } as Record<string, number>;
  // The local preview already used the new fields before its first versioned save.
  if ("kills.reference" in saved || "survival.reference" in saved || combatAxes.some(a => radarFieldKey(a, "median") in saved) ||
      preferenceAxes.some(a => radarFieldKey(a, "base") in saved)) return values;

  for (const axis of combatAxes) {
    const previous = previousCombatRanges[axis.key];
    if (!previous) continue;
    const [oldLow, oldHigh] = previous;
    const lowKey = radarFieldKey(axis, "low"), highKey = radarFieldKey(axis, "base");
    if (values[lowKey] === oldLow) delete values[lowKey];
    if (values[highKey] === oldHigh) delete values[highKey];
    // Retain the former opposite endpoint only when the new one would invalidate a custom range.
    const low = values[lowKey] ?? axis.low, high = values[highKey] ?? axis.base;
    if (low >= high) {
      if (!(lowKey in values) && oldLow < high) values[lowKey] = oldLow;
      if (!(highKey in values) && low < oldHigh) values[highKey] = oldHigh;
    }
  }
  for (const axis of preferenceAxes) {
    const key = radarFieldKey(axis, "median");
    if (!(key in values)) continue;
    const [oldLow, oldMedian, oldHigh] = previousPreferenceRanges[axis.key];
    const ref = values[key];
    if (ref === oldMedian || ref === Number(oldMedian.toFixed(4))) {
      delete values[key];
    } else if (ref >= oldLow && ref <= oldHigh) {
      if (ref < axis.low) values[radarFieldKey(axis, "low")] = oldLow;
      if (ref > axis.base) values[radarFieldKey(axis, "base")] = oldHigh;
    }
  }
  return values;
}

// v3: the two 45-minute axes now exclude matches shorter than 15 minutes.
const beforeMinDuration: Record<string, [number, number, number]> = {
  destructionPer45: [2972.940978077572, 5691.176470588235, 8674.642460170433],
  lossPer45: [3145, 5987.575301204819, 8754.162866449513],
};
export function upgradeRadarBaselines(saved: Record<string, number>): Record<string, number> {
  if (saved.calibrationVersion >= 3) return saved;
  const values: Record<string, number> = { ...upgradeToCalibrationV2(saved), calibrationVersion: 3 };
  for (const axis of combatAxes) {
    const old = beforeMinDuration[axis.key];
    if (!old) continue;
    const [lowKey, refKey, highKey] = (["low","median","base"] as const).map(field => radarFieldKey(axis, field));
    if (!(lowKey in values || refKey in values || highKey in values)) continue;
    const [low, median, base] = old;
    const previous = calibratedAxes([{ ...axis, low, median, base }], values)[0];
    if (values[lowKey] === low) delete values[lowKey];
    if (values[highKey] === base) delete values[highKey];
    if (!(lowKey in values || highKey in values) && values[refKey] === median) delete values[refKey];
    // Keep a valid custom setting when a new inherited endpoint would cross it.
    const nextLow = values[lowKey] ?? axis.low, nextHigh = values[highKey] ?? axis.base, ref = values[refKey];
    if (!(lowKey in values) && (nextLow >= nextHigh || ref < nextLow)) values[lowKey] = previous.low;
    if (!(highKey in values) && (nextLow >= nextHigh || ref > nextHigh)) values[highKey] = previous.base;
  }
  return values;
}

// Existing custom combat ranges keep their midpoint as the reference.
export function withCombatRange<T extends RadarAxis>(axis: T, low: number, base: number): T {
  const median = low === axis.low && base === axis.base ? axis.median : low + (base - low) / 2;
  return {...axis, low, median, base};
}

export function calibratedAxes<T extends RadarAxis>(axes: T[], saved: Record<string, number>): T[] {
  return axes.map(axis => {
    const base = saved[radarFieldKey(axis, "base")] ?? axis.base;
    const low = saved[radarFieldKey(axis, "low")] ?? axis.low;
    const candidate = axis.symbol ? { ...axis, low, base } : withCombatRange(axis, low, base);
    candidate.median = saved[radarFieldKey(axis, "median")] ?? candidate.median;
    return validRadarAxis(candidate) ? candidate : axis;
  });
}

// A legacy combat range derives its reference from its midpoint when no explicit reference exists.
export function writeRadarAxis(settings: Record<string, number>, axis: RadarAxis, draft: RadarAxis) {
  const inherited = axis.symbol ? axis : withCombatRange(axis, draft.low, draft.base);
  for (const field of ["low", "median", "base"] as const) {
    const key = radarFieldKey(axis, field);
    const fallback = field === "median" ? inherited.median : axis[field];
    if (draft[field] === fallback) delete settings[key];
    else settings[key] = draft[field];
  }
}

export function referenceValue(axis: RadarAxis) {
  return axis.median;
}

export function axisRatio(axis: RadarAxis, raw: number) {
  // Orient the scale before interpolating; the settings and the CDF retain ascending raw values.
  const [low, median, base, value] = axis.lowerIsBetter
    ? [-axis.base, -axis.median, -axis.low, -raw] : [axis.low, axis.median, axis.base, raw];

  // When two quantiles coincide, a value at the reference belongs on the reference ring.
  if (value === median) return 0.5;
  if (value < median) {
    if (median === low) return 0;
    return 0.5 * (Math.max(0, value - low) / (median - low));
  }
  // A custom reference at P90 continues above it with the slope of the lower half.
  const upperSpan = base === median ? median - low : base - median;
  return 0.5 + 0.5 * ((value - median) / upperSpan);
}

export function leadingPreference(stats: UnitPreference | undefined, axes = preferenceAxes) {
  if (!stats?.games) return null;
  let best: {symbol: string; label: string; percent: number; threshold: number; ratio: number} | null = null;
  for (const axis of axes) {
    const percent = stats.percents[axis.key] ?? 0;
    if (!(percent > axis.base)) continue;
    const ratio = percent / axis.base;
    // 浮点舍入产生的微小差异视为并列，沿用雷达图的兵种顺序。
    if (!best || ratio - best.ratio > 1e-12 * Math.max(ratio, best.ratio)) {
      best = {symbol: axis.symbol, label: axis.label, percent, threshold: axis.base, ratio};
    }
  }
  return best;
}
const MIN_COMBAT_SCORE_SECS = 15 * 60;
type RadarFight = Pick<PlayerFight, "mode" | "team" | "performance" | "composition" | "durationSecs">;
const playing = (f: RadarFight) => f.mode === "ranked" && (f.team === "alpha" || f.team === "bravo");
export function playerAverages(fights: RadarFight[]) {
  const combat = combatAxes.map(() => 0);
  const preferences = preferenceAxes.map(() => 0);
  let games = 0, destructionGames = 0, lossGames = 0, preferenceGames = 0, efficiencyGames = 0;
  for (const f of fights.filter(playing)) {
    const values = preferenceAxes.map(axis => f.composition.find(c => c.class === axis.key)?.value ?? 0);
    const eligible = values.reduce((sum, value) => sum + value, 0);
    if (eligible > 0) {
      preferenceGames++;
      values.forEach((value, i) => { preferences[i] += (value / eligible) * 100; });
    }
    const total = f.composition.reduce((sum,c) => sum+c.count,0);
    const perf = f.performance;
    if (!total || !perf) continue;
    games++;
    if (f.durationSecs != null && f.durationSecs >= MIN_COMBAT_SCORE_SECS) {
      if (perf.destructionScore != null && perf.destructionScore >= 0) {
        combat[0] += perf.destructionScore * 2700 / f.durationSecs;
        destructionGames++;
      }
      if (perf.lossScore != null && perf.lossScore >= 0) {
        combat[2] += perf.lossScore * 2700 / f.durationSecs;
        lossGames++;
      }
    }
    combat[1] += perf.objectives;
    if (perf.spawnedScore != null && perf.spawnedScore >= 0 && f.durationSecs != null && f.durationSecs > 0) {
      combat[3] += perf.spawnedScore * 60 / f.durationSecs;
      efficiencyGames++;
    }
  }
  return {
    games, destructionGames, lossGames, efficiencyGames,
    combat:combat.map((n,i) => {
      const samples = i === 0 ? destructionGames : i === 2 ? lossGames : i === 3 ? efficiencyGames : games;
      return samples ? n/samples : null;
    }),
    preferenceGames, preferences:preferences.map(n => preferenceGames ? n/preferenceGames : 0),
  };
}

export function preferredModels(fights: PlayerFight[], opening: boolean) {
  const recent = fights.filter(playing).slice(0,20);
  const models = new Map<number, { unit: OpeningUnit; games: number; score: number }>();
  let samples = 0, totalScore = 0;
  for (const fight of recent) {
    const units = opening ? fight.opening : fight.deployedUnits;
    if (units == null || (!opening && fight.modelValues == null)) continue;
    samples++;
    const seen = new Set<number>();
    for (const unit of units) {
      if (seen.has(unit.id)) continue;
      const score = opening ? 0 : fight.modelValues?.[unit.id] ?? 0;
      if (!opening && score <= 0) continue;
      const entry = models.get(unit.id) ?? {unit, games:0, score:0};
      entry.games++;
      seen.add(unit.id);
      entry.score += score;
      totalScore += score;
      models.set(unit.id, entry);
    }
  }
  return { samples, totalScore, top: topModels([...models.values()], opening) };
}

type PreferenceRanking = Omit<ModelRanking, "top"> & {
  top: (ModelRanking["top"][number] & {
    variantKey?: string;
    cost?: number | null;
    configuration?: string[] | null;
    airOptionIds?: (number | null)[];
    thumbnail?: string | null;
  })[];
};

function topModels(entries: PreferenceRanking["top"], opening: boolean, limit = 5) {
  return entries.slice().sort((a,b) => (opening ? b.games-a.games : b.score-a.score)
    || a.unit.name.localeCompare(b.unit.name) || a.unit.id-b.unit.id
    || (a.variantKey ?? "").localeCompare(b.variantKey ?? "")).slice(0, limit);
}

export function unitPreferenceSections(fights: PlayerFight[]) {
  return modelSections(preferredModels(fights, false), preferredModels(fights, true));
}

function modelSections(deployed: PreferenceRanking, opening: PreferenceRanking) {
  return [
    { title: tr("偏好单位"), opening: false, scope: tr("全场"), ...deployed },
    { title: tr("开局偏好"), opening: true, scope: tr("前 3 分钟"), ...opening },
  ];
}

export function overviewSections(deployed: PreferenceRanking, opening: PreferenceRanking, limit?: number) {
  return modelSections({ ...deployed, top: topModels(deployed.top, false, limit) },
    { ...opening, top: topModels(opening.top, true, limit) });
}
