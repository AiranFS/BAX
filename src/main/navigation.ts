// 主窗口里的页面、所选记录和玩家战报预览共用一个回退栈。
import { computed, shallowRef } from "vue";
import type { ComparisonPin } from "./study/compare";
import type { CareerView } from "./career/model";
import type { StudyFilter } from "../shared/bindings/StudyFilter";
import { activeFilters } from "./study/filters";
import type { Team } from "../shared/bindings/Team";

export type Tab = "match" | "career" | "history" | "replay" | "players" | "reminders" | "settings";
export const tabs: Tab[] = ["match", "career", "history", "replay", "players", "reminders", "settings"];
type Source = "local" | "batrace";
type PlayerScope = { id: number; name: string };
type Preview = { id: number; map: string | null };
export type ReplayTarget = {
  id: number; map?: string | null; observer?: number | null; selfId?: number | null; team?: Team | null;
  roster?: { id: number; team: Team | null }[];
};
type Page = {
  tab: Tab; source: Source; player: number | null; preview: Preview | null;
  match: number | null; scope: PlayerScope | null; filter: Partial<StudyFilter>;
  historyLimit: number; historyScroll: number; direct: boolean;
  career: CareerView;
  comparison: ComparisonPin | null;
  replay: ReplayTarget | null;
};

const params = new URLSearchParams(location.search);
function requestedId(key: string) {
  const id = Number(params.get(key));
  return Number.isFinite(id) && id > 0 ? id : null;
}

export const historyPageSize = 100;
export const careerPageSize = 20;
const replayId = requestedId("replay");
const page = shallowRef<Page>({
  tab: tabs.find(t => t === params.get("tab")) ?? "match", source: "local", player: requestedId("player"),
  preview: null, match: requestedId("match"), scope: null, filter: {}, historyLimit: historyPageSize, historyScroll: 0, direct: requestedId("match") != null,
  comparison: null,
  career: { accountId: null, days: 30, group: "maps", limit: careerPageSize, scroll: 0 },
  replay: replayId == null ? null : { id: replayId, observer: requestedId("observer") },
});
const visits = shallowRef<Page[]>([]);
export const canGoBack = computed(() => visits.value.length > 0);
export const currentTab = computed(() => page.value.tab);
export const selectedPlayer = computed(() => page.value.player);
export const playerSource = computed(() => page.value.source);
export const playerPreview = computed(() => page.value.preview);
export const careerView = computed({
  get: () => page.value.career,
  set: (career: CareerView) => { page.value = { ...page.value, career }; },
});
export const historyComparison = computed({
  get: () => page.value.comparison,
  set: (comparison: ComparisonPin | null) => { page.value = { ...page.value, comparison }; },
});
export const historyFilter = computed(() => page.value.filter);
// 独立查看允许未索引的比赛；openStudyHistory 指定的比赛仍须满足其范围。
export const directMatch = computed(() => page.value.direct);
export const historyPlayer = computed(() => page.value.scope);
export const selectedReplay = computed(() => page.value.replay);
// 自动选中第一场、输入搜索和加载下一页只更新当前页面。
export const selectedMatch = computed({
  get: () => page.value.match,
  set: (match: number | null) => { page.value = { ...page.value, match, direct: false }; },
});
export const historyQuery = computed({
  get: () => page.value.filter.query ?? "",
  set: (query: string) => {
    page.value = { ...page.value, filter: { ...historyFilter.value, query }, match: null, direct: false,
      historyLimit: historyPageSize, historyScroll: 0 };
  },
});
export const historyScroll = computed({
  get: () => page.value.historyScroll,
  set: (historyScroll: number) => { page.value = { ...page.value, historyScroll }; },
});
export const historyLimit = computed({
  get: () => page.value.historyLimit,
  set: (historyLimit: number) => { page.value = { ...page.value, historyLimit }; },
});

function visit(change: Partial<Page>) {
  const current = page.value;
  if ((Object.keys(change) as (keyof Page)[]).every(key => change[key] === current[key])) return;
  visits.value = [...visits.value, current];
  page.value = { ...current, ...change };
}
export function goBack() {
  const previous = visits.value.at(-1);
  if (!previous) return;
  visits.value = visits.value.slice(0, -1);
  page.value = previous;
}
export function openTab(tab: Tab) {
  visit({ tab });
}
export function setPlayerSource(source: Source) {
  visit({ source });
}
/** 下钻条件按值入栈。独立查号即使未出现在本机列表，也能在返回时恢复。 */
export function openStudyHistory(input: Partial<StudyFilter>, match: number | null = null, playerName?: string) {
  const filter = activeFilters(input);
  const id = filter.player;
  const scope = id == null ? null : {
    id, name: playerName ?? (historyPlayer.value?.id === id ? historyPlayer.value.name : "ID " + id),
  };
  visit({ tab: "history", comparison: null, filter, scope, match, direct: false, historyLimit: historyPageSize, historyScroll: 0 });
}
export function openPlayerHistory(id: number, name: string) {
  openStudyHistory({ player: id }, null, name);
}
export function clearHistoryPlayer() {
  openStudyHistory({ ...historyFilter.value, player: null, relation: null });
}
export function selectMatch(match: number, direct = false) {
  visit({ match, direct });
}
export function openMatch(id: number) {
  visit({ tab: "history", comparison: null, filter: {}, scope: null, match: id, direct: true, historyLimit: historyPageSize, historyScroll: 0 });
}
export function openReplay(replay: ReplayTarget) {
  visit({ tab: "replay", replay, preview: null });
}
export function openCareer(accountId: number) {
  const view = careerView.value;
  visit({ tab: "career", career: view.accountId === accountId ? view : { ...view, accountId, scroll: 0 } });
}
export function openPlayer(player: number, source: Source = "local") {
  visit({ tab: "players", source, player, preview: null });
}
export function openPlayerSearch() {
  visit({ tab: "players", source: "batrace", player: null, preview: null });
}
export function openPlayerPreview(preview: Preview) {
  visit({ preview });
}
