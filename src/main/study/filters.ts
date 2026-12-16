import type { StudyFilter } from "../../shared/bindings/StudyFilter";

export function emptyFilter(): StudyFilter {
  return { personal: false, accountId: null, from: null, to: null, day: null, query: null, matchId: null, mode: null,
    map: null, version: null, faction: null, specs: null, spec: null, player: null, relation: null,
    teammateId: null, outcome: null, report: null, hasReplay: null, favorite: null, tag: null, note: null,
    hasNote: null, queue: null };
}

/** 空控件不构成筛选。保留显式的 false（如无回放）和 0；组合专精按值复制。 */
export function activeFilters(filter: Partial<StudyFilter>): Partial<StudyFilter> {
  const values = Object.entries(filter).filter(([key, value]) => value != null
    && (typeof value !== "string" || value.trim())
    && (key !== "personal" || value));
  return Object.fromEntries(values.map(([key, value]) => [key, Array.isArray(value) ? [...value] : value]));
}

export function lookupId(filter: Partial<StudyFilter>) {
  const { query, ...rest } = activeFilters(filter);
  const text = query?.trim() ?? "", id = Number(text);
  return !Object.keys(rest).length && /^\d+$/.test(text) && Number.isSafeInteger(id) && id > 0 ? id : null;
}

export function localDay(at: number) {
  const d = new Date(at);
  return [d.getFullYear(), String(d.getMonth() + 1).padStart(2, "0"), String(d.getDate()).padStart(2, "0")].join("-");
}

/** 本地日历日的闭区间转换为后端毫秒半开区间。按日历跨日，夏令时当天未必 24 小时。 */
export function dayBoundary(day: string, end = false) {
  if (!day) return null;
  const [year, month, date] = day.split("-").map(Number);
  return new Date(year, month - 1, date + Number(end)).getTime();
}

export function rangeDays(days: number, now = new Date()): Partial<StudyFilter> {
  if (!days) return {};
  const end = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1);
  const to = end.getTime();
  return { from: end.setDate(end.getDate() - days), to };
}
