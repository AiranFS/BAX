import type { CareerSummary } from "../../shared/bindings/CareerSummary";
import type { StudyFilter } from "../../shared/bindings/StudyFilter";
import type { StudyTotals } from "../../shared/bindings/StudyTotals";
import { tr } from "../../i18n/vue";
import { mapLabel } from "../../shared/format";
import { rangeDays } from "../study/filters";
import { eloLabel, specLabel, studyLabels, winRateLabel } from "../study/labels";

export const periods = [7, 30, 90, 0] as const;
export const groups = {
  daily: "日期", maps: "地图", factions: "阵营", specs: "专精组合", versions: "游戏版本",
  teammates: "常见队友", queues: "组队方式",
} as const;
export type CareerView = {
  accountId: number | null;
  days: typeof periods[number];
  group: keyof typeof groups;
  limit: number;
  scroll: number;
  methodOpen?: boolean;
  timeScale?: "match" | "day";
};

export function careerFilter(accountId: number | null, days: CareerView["days"], now = new Date()): Partial<StudyFilter> {
  return { personal: true, accountId, mode: "ranked", ...rangeDays(days, now) };
}

export function careerStats(t: StudyTotals) {
  return { decided: t.wins + t.losses, winRate: winRateLabel(t.winRate), change: eloLabel(t.ratingDelta, true) };
}

/** 用服务端实际采用的本人和时间范围下钻；显示名仅作标签，保留原始键。 */
export function careerRows(s: CareerSummary, group: CareerView["group"]) {
  const row = (label: string, totals: StudyTotals, match: Partial<StudyFilter>) =>
    ({ label, totals, filter: { ...s.filter, ...match } });
  const byCount = (a: {totals: StudyTotals}, b: {totals: StudyTotals}) => b.totals.total - a.totals.total;
  switch (group) {
    case "maps": return s.maps.map(({ key, totals }) => row(mapLabel(key), totals, { map: key })).sort(byCount);
    case "factions": return s.factions.map(({ key, totals }) => row(tr(studyLabels.faction[key]), totals, { faction: key })).sort(byCount);
    case "specs": return s.specs.map(({ key, totals }) => row(specLabel(key), totals, { specs: key })).sort(byCount);
    case "versions": return s.versions.map(({ key, totals }) => row(key, totals, { version: key })).sort(byCount);
    case "queues": return s.queues.map(({ key, totals }) => row(tr(studyLabels.queue[key]), totals, { queue: key }));
    case "teammates": return s.teammates.map(({ id, name, totals }) =>
      row(name ? name + " · ID " + id : "ID " + id, totals, { teammateId: id }));
    case "daily": return s.daily.map(({ key, totals }) => row(key, totals, { day: key })).reverse();
  }
}
