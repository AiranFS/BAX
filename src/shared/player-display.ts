import type { RosterRow } from "./roster";
import type { WarningEvidence } from "./bindings/WarningEvidence";
import { locale, tr } from "../i18n/vue";
import type { Snapshot } from "./bindings/Snapshot";
import type { JsonValue } from "./bindings/serde_json/JsonValue";

export const displayPages = {
  get match() { return tr("当前对局"); }, get overlay() { return tr("悬浮窗"); }, get history() { return tr("比赛记录"); }, get sidebar() { return tr("玩家边栏"); }, get profile() { return tr("玩家档案"); },
} as const;
export type DisplayPage = keyof typeof displayPages;
export const ratingModes = { get off() { return tr("停用"); }, get strength() { return tr("实力评级"); }, get maggot() { return tr("蛆指数"); }, get both() { return tr("同时显示蛆指数和实力评级"); } } as const;
export type RatingMode = keyof typeof ratingModes;
export const includesStrength = (mode: RatingMode) => mode === "strength" || mode === "both";
export const includesMaggot = (mode: RatingMode) => mode === "maggot" || mode === "both";
export const overlayModes = { get global() { return tr("跟随全局"); }, get compact() { return tr("精简"); }, get custom() { return tr("自定义"); } } as const;
export type OverlayMode = keyof typeof overlayModes;
export type Placement = "row" | "hover" | "hidden";

export const badgeNames: Record<string, string> = {
  get 作() { return tr("作者"); }, get 挂() { return tr("出兵或冷却超限"); }, get 疑() { return tr("疑似出兵分异常"); }, get 标() { return tr("社区标记"); }, get 远() { return tr("远程火力异常"); }, get 效() { return tr("单位击杀效率"); },
  get 小() { return tr("疑似小号"); }, get 空() { return tr("固定翼补给占比"); }, get 车() { return tr("疑似组排"); },
};
// The original symbols are stable keys in stored settings and game snapshots.
const englishSymbols: Record<string, string> = {
  作: "A", 挂: "!", 疑: "?", 标: "F", 远: "R", 效: "E", 小: "S", 空: "J", 车: "P",
};
export const badgeSymbol = (key: string) => locale.value === "en" ? englishSymbols[key] ?? key : key;

export const warningSymbols = ["挂", "疑", "远", "效", "空"];
export const badgeGroups = [
  { get name() { return tr("战报异常"); }, symbols: warningSymbols },
  { get name() { return tr("社区标记"); }, symbols: ["标"] },
  { get name() { return tr("身份与组队"); }, symbols: ["作", "小", "车"] },
];
export const features = ["unitPreference", ...Object.keys(badgeNames)];
export function featureName(key: string) {
  return key === "unitPreference" ? tr("单位偏好") : badgeNames[key] ?? key;
}

export type PageOverride = { rating?: RatingMode; placements?: Record<string, Placement> };
export type DisplaySettings = {
  rating: RatingMode;
  showPreviousTags: boolean;
  hidden: string[];
  overlay: OverlayMode;
  pages: Partial<Record<DisplayPage, PageOverride>>;
};
export const displaySettingsKey = "ui.playerDisplay";
const pageIds = Object.keys(displayPages) as DisplayPage[];
const defaults = (): DisplaySettings => ({ rating: "off", showPreviousTags: false, hidden: [], overlay: "global", pages: {} });
const isRating = (value: unknown): value is RatingMode =>
  typeof value === "string" && Object.hasOwn(ratingModes, value);
const object = (v: JsonValue | undefined): Record<string, JsonValue> =>
  v != null && typeof v === "object" && !Array.isArray(v) ? v : {};

function savedSettings(value: JsonValue): DisplaySettings {
  const raw = object(value);
  const settings = defaults();
  settings.showPreviousTags = raw.showPreviousTags === true;
  if (isRating(raw.rating)) settings.rating = raw.rating;
  if (raw.overlay === "custom" || raw.overlay === "compact") settings.overlay = raw.overlay;
  const hidden = raw.hidden;
  if (Array.isArray(hidden)) settings.hidden = features.filter(key => hidden.includes(key));
  for (const page of pageIds) {
    const saved = object(object(raw.pages)[page]);
    const options: PageOverride = {};
    if (isRating(saved.rating)) options.rating = saved.rating;
    for (const [key, place] of Object.entries(object(saved.placements))) {
      if (!features.includes(key) || (page === "history" && key !== "unitPreference")) continue;
      if (place === "row" || place === "hidden" || (page === "overlay" && place === "hover")) {
        (options.placements ??= {})[key] = place;
      }
    }
    if (Object.keys(options).length) settings.pages[page] = options;
  }
  return settings;
}

// Promote common legacy choices to global defaults and retain every page's effective display.
function fromLegacy(ui: Snapshot["ui"]): DisplaySettings {
  const settings = defaults();
  const modeFor = (page: DisplayPage) => ui[`ui.playerDisplay.${page}.ratingMode`];
  const modes = pageIds.map(page => modeFor(page)).map(mode => isRating(mode) ? mode : "off");
  const count = (mode: RatingMode) => modes.filter(value => value === mode).length;
  for (const mode of Object.keys(ratingModes) as RatingMode[]) {
    if (count(mode) > count(settings.rating)) settings.rating = mode;
  }
  for (const [i, page] of pageIds.entries()) {
    if (modes[i] !== settings.rating) settings.pages[page] = { rating: modes[i] };
  }
  for (const key of features) {
    const pages = pageIds.filter(page => page !== "history" || key === "unitPreference");
    const disabled = pages.filter(page => ui[`ui.playerDisplay.${page}.${key}`] === false);
    const hidden = disabled.length > pages.length / 2;
    if (hidden) settings.hidden.push(key);
    for (const page of pages) {
      if (disabled.includes(page) === hidden) continue;
      const options = settings.pages[page] ??= {};
      (options.placements ??= {})[key] = hidden ? "row" : "hidden";
    }
  }
  if (settings.pages.overlay) settings.overlay = "custom";
  return settings;
}

const cache = new WeakMap<Snapshot["ui"], DisplaySettings>();
export function displaySettings(snapshot: Snapshot | null): DisplaySettings {
  if (!snapshot) return defaults();
  const ui = snapshot.ui;
  const known = cache.get(ui);
  if (known) return known;
  const raw = ui[displaySettingsKey];
  const settings = raw && typeof raw === "object" && !Array.isArray(raw) ? savedSettings(raw) : fromLegacy(ui);
  cache.set(ui, settings);
  return settings;
}

export function pageRating(settings: DisplaySettings, page: DisplayPage): RatingMode {
  if (page === "overlay" && settings.overlay !== "custom") return settings.rating;
  return settings.pages[page]?.rating ?? settings.rating;
}
export function ratingMode(snapshot: Snapshot | null, page: DisplayPage): RatingMode {
  return pageRating(displaySettings(snapshot), page);
}

export function placement(settings: DisplaySettings, page: DisplayPage, key: string): Placement {
  if (page === "history" && key !== "unitPreference") return "hidden";
  if (page !== "overlay" || settings.overlay === "custom") {
    const override = settings.pages[page]?.placements?.[key];
    if (override) return override;
  }
  if (settings.hidden.includes(key)) return "hidden";
  if (page === "overlay" && settings.overlay === "compact" && !["挂", "疑", "标"].includes(key)) return "hover";
  return "row";
}
export function shown(snapshot: Snapshot | null, page: DisplayPage, key: string) {
  return placement(displaySettings(snapshot), page, key) !== "hidden";
}

export function previousTags(settings: DisplaySettings, page: DisplayPage, observed: string | null | undefined,
  active: readonly { symbol: string }[]): string[] {
  if (!settings.showPreviousTags || !observed || (page !== "sidebar" && page !== "profile")) return [];
  const recorded = observed.split("、");
  return warningSymbols.filter(symbol => recorded.includes(symbol)
    && !active.some(tag => tag.symbol === symbol) && placement(settings, page, symbol) === "row");
}

export type BadgeRow = Pick<RosterRow, "labels" | "traceCount"> & {
  profile: Pick<NonNullable<RosterRow["profile"]>, "level" | "rating"> | null;
};

function badgeDetail(tag: { detail: string; detailEn?: string | null }) {
  return locale.value === "en" ? tag.detailEn ?? tag.detail : tag.detail;
}

/** Tooltip and profile explanations share the same current/previous tags and page overrides. */
export function visibleBadges(row: BadgeRow, settings: DisplaySettings, page: DisplayPage, options: {
  inCard?: boolean;
  observedWarnings?: string | null;
  observations?: WarningEvidence[];
  currentMatchId?: number;
} = {}) {
  const { labels, traceCount, profile } = row;
  const list = labels.map(tag => ({ symbol: tag.symbol, detail: badgeDetail(tag) }));
  if (traceCount != null && traceCount > 0) {
    list.push({ symbol: "标", detail: tr("BATrace 社区标记次数大于 0。\n\n共 {0} 次标记", traceCount) });
  }
  const level = profile?.level;
  const rating = profile?.rating;
  if (level != null && rating != null && ((level < 30 && rating > 2000) || (level < 50 && rating > 2500))) {
    list.push({
      symbol: "小",
      detail: [
        tr("满足以下任一项："),
        tr("① 等级低于 30，且 ELO 高于 2000。"),
        tr("② 等级低于 50，且 ELO 高于 2500。"),
        "",
        tr("当前等级 {0}  ·  ELO {1}", level, rating),
      ].join("\n"),
    });
  }
  const order = "作挂疑标远效小空车";
  const visible = list.filter(b => placement(settings, page, b.symbol) === (options.inCard ? "hover" : "row"))
    .sort((a, b) => order.indexOf(a.symbol) - order.indexOf(b.symbol))
    .map(b => ({ ...b, name: badgeNames[b.symbol], previous: false,
      evidence: options.observations?.find(e => e.symbol === b.symbol && e.observedIn === options.currentMatchId
        && badgeDetail(e) === b.detail) }));
  for (const symbol of previousTags(settings, page, options.observedWarnings, labels)) {
    const evidence = options.observations?.find(e => e.symbol === symbol);
    visible.push({ symbol, name: tr("曾标记 {0}", badgeNames[symbol]), previous: true, evidence,
      detail: evidence ? badgeDetail(evidence) : tr("本机曾记录此标签，本局暂无该标记。") });
  }
  return visible;
}
