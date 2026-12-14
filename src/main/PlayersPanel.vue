<script setup lang="ts">
import { tr } from "../i18n/vue";
import { computed, onActivated, onDeactivated, onMounted, onBeforeUnmount, ref, watch } from "vue";

import type { PlayerHit } from "../shared/bindings/PlayerHit";
import type { PlayerSearchHit } from "../shared/bindings/PlayerSearchHit";
import { commands, errorText, useSnapshot } from "../shared/engine";
import { archiveBadges, currentRelations } from "../shared/roster";
import { teammateSignal } from "../shared/teammate-signal";
import PlayerBadges from "../shared/PlayerBadges.vue";
import UnitPreferenceBadge from "../shared/UnitPreferenceBadge.vue";
import { usePlayerValues } from "../shared/usePlayerValues";
import { ago, rating } from "../shared/format";
import { useNow } from "../shared/useNow";
import { openPlayer, playerSource, selectedPlayer, setPlayerSource } from "./navigation";
import BatracePlayerSearch from "./BatracePlayerSearch.vue";
import PlayerDetailView from "./PlayerDetailView.vue";
import SidebarIdentity from "./SidebarIdentity.vue";
import PlayerBanBadge from "./PlayerBanBadge.vue";
import PlayerRatingBadge from "../shared/PlayerRatingBadge.vue";
import { usePlayerRatings } from "../shared/usePlayerRatings";
import { badgeNames, badgeSymbol, shown, warningSymbols } from "../shared/player-display";

const now = useNow(60_000);
const query = ref("");
const snapshot = useSnapshot();
const relations = computed(() => currentRelations(snapshot.value?.current));
const remembered = ref<ReadonlySet<number>>(new Set());
let memoryRevision = 0;
async function refreshRemembered() {
  const revision = ++memoryRevision, owner = snapshot.value?.selfId;
  if (!owner) return;
  try {
    const ids = await commands.rosterTeammates(owner, {});
    if (revision === memoryRevision) remembered.value = new Set(ids);
  } catch (error) { if (revision === memoryRevision) failure.value = errorText(error); }
}
function memoryChanged(e: StorageEvent) {
  if (e.key === teammateSignal) void refreshRemembered();
}
const sort = ref("recent");
const filter = ref("all");
const abnormalTags = [...warningSymbols, "标", "小"];
const tag = ref("");
const activeFilter = computed(() => filter.value === "abnormal" && tag.value
  ? `abnormal:${tag.value}` : filter.value);
watch(filter, () => { tag.value = ""; });
const busy = ref(true);
const more = ref(false);
const PAGE = 80;
const hits = ref<PlayerHit[]>([]);
const preferences = usePlayerValues(() => [
  ...(shown(snapshot.value, "sidebar", "unitPreference") && playerSource.value === "local" ? hits.value.map(hit => hit.id) : []),
  ...(shown(snapshot.value, "profile", "unitPreference") && selectedPlayer.value != null ? [selectedPlayer.value] : []),
], commands.unitPreferences);
const profileRevision = ref(0);
const sidebarRatings = usePlayerRatings("sidebar",
  () => playerSource.value === "local" ? hits.value.map(hit => hit.id) : [], () => profileRevision.value);
const profileRatings = usePlayerRatings("profile",
  () => selectedPlayer.value == null ? [] : [selectedPlayer.value], () => profileRevision.value);
const failure = ref<string | null>(null);
const selectedHit = ref<PlayerSearchHit | null>(null);
const emptyArchive = computed(() => !busy.value && !failure.value && !hits.value.length && !query.value.trim() && filter.value === "all");
let timer: number | undefined;
let latest = 0;

async function search(append = false, count = PAGE) {
  const ticket = ++latest;
  busy.value = true;
  try {
    const result: PlayerHit[] = [];
    const offset = append ? hits.value.length : 0;
    // 收藏可能移动跨页记录，从头重读当前已显示的范围。
    while (result.length < count) {
      const limit = Math.min(500, count - result.length);
      const page = await commands.searchPlayers(query.value, limit, sort.value, activeFilter.value, offset + result.length);
      if (ticket !== latest) return;
      result.push(...page);
      if (page.length < limit) break;
    }
    // 输入很快时，只采用最后一次查询的结果
    if (ticket === latest) {
      hits.value = append ? [...hits.value, ...result] : result;
      more.value = result.length === count;
      failure.value = null;
    }
  } catch (error) {
    if (ticket === latest) failure.value = errorText(error);
  } finally {
    if (ticket === latest) busy.value = false;
  }
}

watch([query, sort, activeFilter], () => {
  ++latest;
  busy.value = true;
  window.clearTimeout(timer);
  timer = window.setTimeout(() => void search(), 250);
});
watch([() => snapshot.value?.selfId, () => snapshot.value?.current?.matchId,
  () => Array.from(relations.value.entries()).join("|")], () => void search());
watch(() => filter.value === "abnormal" ? JSON.stringify(snapshot.value?.current?.players.map(p =>
  [p.id, p.traceCount, p.profile?.level, p.profile?.rating, snapshot.value?.current?.labels[p.id]])) : "", () => {
  if (filter.value === "abnormal") void search();
});
watch(() => snapshot.value?.selfId, () => {
  remembered.value = new Set(); void refreshRemembered();
}, { immediate: true });
onMounted(() => { window.addEventListener("storage", memoryChanged); void search(); });
onBeforeUnmount(() => { window.removeEventListener("storage", memoryChanged); memoryRevision++; });
// 设置页导入日志后，缓存的玩家列表需要重新读取同场次数与新增玩家。
let archiveSeqWhenHidden: number | undefined;
onDeactivated(() => { archiveSeqWhenHidden = snapshot.value?.archive.seq; });
onActivated(() => {
  if (archiveSeqWhenHidden != null && archiveSeqWhenHidden !== snapshot.value?.archive.seq) {
    reloadList();
  }
  archiveSeqWhenHidden = undefined;
});
onBeforeUnmount(() => { ++latest; window.clearTimeout(timer); });

function selectOnline(hit: PlayerSearchHit) {
  selectedHit.value = { ...hit };
  openPlayer(hit.id, "batrace");
}

watch(playerSource, () => { selectedHit.value = null; });

function reloadList() {
  profileRevision.value++;
  void search(false, Math.max(PAGE, Math.ceil(hits.value.length / PAGE) * PAGE));
}

function title(hit: PlayerHit): string {
  return hit.name ?? hit.logName ?? `ID ${hit.id}`;
}
</script>

<template>
  <div class="layout">
    <section class="card list">
      <div class="sources" role="group" :aria-label="tr('玩家搜索范围')">
        <button :aria-pressed="playerSource === 'local'" @click="setPlayerSource('local')">{{ tr("本地档案") }}</button>
        <button :aria-pressed="playerSource === 'batrace'" @click="setPlayerSource('batrace')">{{ tr("BATrace 搜索") }}</button>
      </div>
      <KeepAlive><BatracePlayerSearch v-if="playerSource === 'batrace'" :remembered="remembered" :initial-query="query" :selected="selectedPlayer" :profile-revision="profileRevision" @select="selectOnline" /></KeepAlive>
      <template v-if="playerSource === 'local'">
        <input v-model="query" type="text" class="search" :aria-label="tr('按名字或 ID 查找')" :placeholder="tr('按名字或 ID 查找')" />
        <div class="list-controls">
          <label>{{ tr("筛选") }}<select v-model="filter">
            <option value="all">{{ tr("全部玩家") }}</option>
            <option value="abnormal">{{ tr("异常玩家") }}</option>
            <option value="favorite">{{ tr("已收藏") }}</option>
            <option value="noted">{{ tr("有备注") }}</option>
            <option value="encountered">{{ tr("有同场记录") }}</option>
            <option value="rated">{{ tr("有 ELO") }}</option>
          </select></label>
          <label>{{ tr("排序") }}<select v-model="sort"><option value="recent">{{ tr("最近见过") }}</option><option value="encounters">{{ tr("同场最多") }}</option><option value="ratingDesc">{{ tr("ELO 从高到低") }}</option><option value="ratingAsc">{{ tr("ELO 从低到高") }}</option><option value="name">{{ tr("名字") }}</option></select></label>
          <label v-if="filter === 'abnormal'" class="tag-filter">{{ tr("异常标签") }}
            <select v-model="tag">
              <option value="">{{ tr("全部标签") }}</option>
              <option v-for="symbol in abnormalTags" :key="symbol" :value="symbol">{{ badgeSymbol(symbol) }} · {{ badgeNames[symbol] }}</option>
            </select>
          </label>
        </div>
        <p v-if="failure" class="error">{{ failure }}</p>
        <p class="hint" role="status">{{ busy ? tr("正在查询…") : tr("已显示 {0} 人", hits.length) }}</p>
        <ul>
          <li
            v-for="hit in hits"
            :key="hit.id"
            :class="{ active: hit.id === selectedPlayer, teammate: relations.get(hit.id) === '队友' || (!relations.has(hit.id) && remembered.has(hit.id)), opponent: relations.get(hit.id) === '对手' }"
            tabindex="0"
            @keydown.enter.self="openPlayer(hit.id)"
            @keydown.space.self.prevent="openPlayer(hit.id)"
            @click="openPlayer(hit.id)"
          >
            <SidebarIdentity>
              <template #name><span class="name" :class="{ 'banned-nickname': hit.rank === -1 && (hit.name || hit.logName) }" :title="title(hit)">{{ title(hit) }}</span></template>
              <template #value><span class="elo num">{{ rating(hit.rating) }}</span></template>
              <PlayerBanBadge v-if="hit.rank === -1" />
              <PlayerRatingBadge :rating="sidebarRatings[hit.id]" />
              <UnitPreferenceBadge v-if="shown(snapshot, 'sidebar', 'unitPreference')" :preference="preferences[hit.id]" />
              <PlayerBadges page="sidebar" :observed-warnings="hit.observedWarnings" :row="archiveBadges(hit.id, snapshot?.current, hit, hit.traceCount)" />
            </SidebarIdentity>
            <div class="row-sub hint">
              <span>ID {{ hit.id }}</span>
              <span v-if="hit.id === snapshot?.selfId" class="self-mark">{{ tr("本机") }}</span>
              <span v-if="relations.has(hit.id)" class="relation">{{ tr("本局{0}", tr(relations.get(hit.id)!)) }}</span>
              <span v-if="hit.hasNote" class="note-mark" :title="tr('有备注')">✎</span>
              <span v-if="hit.encounters > 0">{{ tr("同场 {0} 次", hit.encounters) }}</span>
              <span>{{ ago(hit.lastSeenAt, now) }}</span>
            </div>
          </li>
        </ul>
        <button v-if="more" class="more" :disabled="busy" @click="search(true)">{{ tr("加载更多") }}</button>
        <p v-if="!busy && !hits.length && !failure && !emptyArchive" class="hint">
          {{ filter === 'favorite' && !query.trim() ? tr("暂无收藏。点击玩家档案昵称旁的星标即可收藏。") : tr("没有符合条件的本地玩家。") }}
        </p>
      </template>
    </section>
    <PlayerDetailView v-if="selectedPlayer != null" :id="selectedPlayer"
      :preference="shown(snapshot, 'profile', 'unitPreference') ? preferences[selectedPlayer] : undefined"
      :player-rating="profileRatings[selectedPlayer]"
      :search-hit="selectedHit?.id === selectedPlayer ? selectedHit : null" @profile-saved="reloadList" />
    <section v-else-if="playerSource === 'local' && emptyArchive" class="card">
      <h2>{{ tr("还没有玩家档案") }}</h2>
      <p>{{ tr("可以先搜索玩家，或启动《断箭》并进入对局，BAX 会自动记录同场玩家。") }}</p>
      <button @click="setPlayerSource('batrace')">{{ tr("搜索 BATrace 玩家") }}</button>
    </section>
    <section v-else-if="playerSource === 'batrace' || hits.length" class="card">
      <h2>{{ tr("玩家档案") }}</h2>
      <p class="hint">{{ playerSource === 'batrace' ? tr("选择搜索结果即可查看玩家资料和比赛记录。") : tr("从列表中选择一名玩家，或者在“当前对局”里点玩家的名字。") }}</p>
    </section>
  </div>
</template>

<style scoped>
.layout {
  display: grid;
  grid-template-columns: calc(300px * var(--bax-font-scale)) minmax(0, 1fr);
  gap: calc(16px * var(--bax-density));
  align-items: start;
}

.list {
  position: sticky;
  top: 0;
  max-height: calc(100vh - 40px * var(--bax-density));
  overflow: auto;
}

.search {
  width: 100%;
}
.sources { display: flex; gap: 4px; margin-bottom: 12px; }
.sources button { flex: 1; color: var(--bax-muted); background: transparent; }
.sources button[aria-pressed="true"] { color: var(--bax-fg); background: var(--bax-selected-bg); border-color: var(--bax-selected-edge); }
.list-controls { display: grid; grid-template-columns: 1fr 1.3fr; gap: 8px; margin-top: 10px; }
.tag-filter { grid-column: 1 / -1; grid-template-columns: minmax(0, 1fr); }
.list-controls label { display: grid; gap: 4px; color: var(--bax-muted); font-size: calc(12px * var(--bax-font-scale)); min-width: 0; }
.list-controls select { width: 100%; padding: 6px 3px; border: 1px solid var(--bax-border); border-radius: var(--bax-radius-xs); background: var(--bax-surface-2); color: var(--bax-fg); }
.self-mark { color: var(--bax-accent-text); font-size: calc(11px * var(--bax-font-scale)); }
.more { width: 100%; }
li:focus-visible, select:focus-visible { outline: 2px solid var(--bax-accent); outline-offset: 2px; }

ul {
  list-style: none;
  margin: 0;
  padding: 0;
}

li {
  padding: calc(6px * var(--bax-density)) 8px;
  border-radius: var(--bax-radius-sm);
  cursor: pointer;
}

li.teammate { --team-color: var(--bax-good); }
li.opponent { --team-color: var(--bax-bad); }
li.teammate, li.opponent { background: color-mix(in srgb, var(--team-color) 7%, transparent); }
.relation { color: var(--team-color); font-size: calc(12px * var(--bax-font-scale)); white-space: nowrap; }

li:hover {
  background: var(--bax-surface-2);
}

li.active {
  background: var(--bax-selected-bg);
  box-shadow: inset 2px 0 0 var(--bax-selected-edge);
}

.name {
  min-width: 0;
  line-height: 1.5;
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.note-mark {
  color: var(--bax-warn);
  font-size: calc(12px * var(--bax-font-scale));
}

.elo {
  margin-left: auto;
  font-weight: 600;
}

.row-sub {
  display: flex;
  flex-wrap: wrap;
  gap: 0 8px;
}

@container style(--bax-player-layout: console) {
  .layout {
    grid-template-columns: clamp(16em, 29.5%, calc(300px * var(--bax-font-scale))) minmax(0, 1fr);
    gap: 1.5%;
  }
  .layout > .card {
    min-width: 0;
    border-image: linear-gradient(90deg, var(--bax-fg) 0 6px, var(--bax-border) 6px calc(100% - 6px), var(--bax-fg) calc(100% - 6px)) 1 0;
    box-shadow: inset 1px 0 var(--bax-border), inset -1px 0 var(--bax-border), var(--bax-card-shadow);
  }
  .list {
    --inset: calc(12px * var(--bax-density));
    padding: 0 var(--inset);
    max-height: calc(100vh - var(--mast-height) - var(--panel-inset, 17px));
    scrollbar-width: thin;
  }
  .sources, ul { margin-inline: calc(-1 * var(--inset)); }
  .sources { gap: 0; margin-bottom: 13px; }
  .sources button {
    min-height: calc(38px * var(--bax-density));
    padding-inline: 4px;
    border: 0;
    border-bottom: 1px solid var(--bax-divider);
    background: var(--bax-surface-2);
    font-size: calc(13px * var(--bax-font-scale));
  }
  .sources button[aria-pressed="true"] {
    font-weight: 600;
    color: var(--bax-nav-fg);
    border-color: var(--bax-accent-text);
    background: linear-gradient(var(--bax-surface-2), color-mix(in srgb, var(--bax-accent) 19%, transparent));
  }
  .search, .list-controls select { font-size: calc(12px * var(--bax-font-scale)); }
  .search { background: var(--bax-player-field); min-height: 33px; text-align: center; }
  .search::placeholder { color: var(--bax-muted); }
  .list-controls { grid-template-columns: 1fr 1.2fr; gap: 7px; }
  .list-controls select { padding-block: 5px; }
  .list > p[role="status"] {
    display: flex;
    justify-content: space-between;
    margin: 13px 0 5px;
    font: calc(11px * var(--bax-font-scale))/1.5 var(--bax-mono);
  }
  .list > p[role="status"]::after { content: "ELO"; letter-spacing: .12em; }
  li {
    position: relative;
    padding: var(--inset) 13px;
    border-top: 1px solid var(--bax-divider);
  }
  li:focus-visible { outline-offset: -2px; }
  li.active {
    color: var(--bax-nav-fg);
    border-color: color-mix(in srgb, var(--bax-selected-edge) 45%, transparent);
    box-shadow: inset 0 -1px color-mix(in srgb, var(--bax-selected-edge) 32%, transparent);
  }
  li.active::before {
    content: "";
    position: absolute;
    inset: 5px auto 5px 0;
    width: 2px;
    background: var(--bax-value);
    box-shadow: var(--bax-nav-edge-glow);
  }
  .name, .elo { font-size: calc(15px * var(--bax-font-scale)); line-height: 1.35; font-weight: 600; }
  .elo { font-family: var(--bax-mono); }
  li.active .elo { color: var(--bax-value); text-shadow: var(--bax-player-glow); }
  .row-sub {
    justify-content: space-between;
    gap: 0 4px;
    margin-top: 5px;
    font: calc(11px * var(--bax-font-scale))/1.5 var(--bax-mono);
  }
  .row-sub > span { white-space: nowrap; font-size: inherit; }
  li.active .row-sub { color: color-mix(in srgb, var(--bax-soft), var(--bax-accent-text) 38%); }
}

@container style(--bax-panel-finish: ironbow) {
  li.active::after {
    content: "";
    position: absolute;
    inset: 2px;
    pointer-events: none;
    border: 2px solid #ffba40;
    mask: linear-gradient(90deg, black 8px, transparent 8px calc(100% - 8px), black 0)
          top / 100% 8px no-repeat,
          linear-gradient(90deg, black 8px, transparent 8px calc(100% - 8px), black 0)
          bottom / 100% 8px no-repeat;
  }
  li.active .row-sub { color: var(--bax-fg); }
}

@container style(--bax-panel-finish: glass) {
  .layout > .card {
    border-image: none;
    box-shadow: none;
  }
  .sources button[aria-pressed="true"] {
    background: var(--bax-surface-2);
    border-bottom: 2px solid var(--bax-accent);
  }
  .search { text-align: start; }
  ul { margin-inline: calc(5px - var(--inset)); }
  li { padding: calc(9px * var(--bax-density)) 9px; }
  li.active { border-color: transparent; box-shadow: inset 0 0 0 2px var(--bax-selected-edge); }
  li.active::before { content: none; }
  li.active .row-sub { color: var(--bax-muted); }
  .name { font-family: var(--bax-title-font); font-weight: 700; }
}

/* Available panel width, including the user’s font scale, governs split view. */
@container workspace (max-width: 49em) {
  .layout { grid-template-columns: minmax(0, 1fr); row-gap: calc(16px * var(--bax-density)); }
  .list { position: static; max-height: min(210px, 32vh); overflow: auto; }
}
@container workspace (max-width: 49em) and style(--bax-player-layout: console) {
  .list { max-height: 14em; }
  .sources { margin-bottom: 5px; }
  .sources button { min-height: 2.3em; }
  .list > p[role="status"] { margin-block: 6px 3px; }
  .list-controls { margin-top: 0; }
  .list-controls label { gap: 1px; }
  li { padding-block: 7px; }
}
@container workspace (28em <= width <= 49em) and style(--bax-player-layout: console) {
  .list:has(> .search) {
    display: grid;
    grid-template-columns: minmax(0, 2fr) minmax(0, 3fr);
    column-gap: 8px;
    align-items: end;
  }
  .list > :not(.search, .list-controls) { grid-column: 1 / -1; }
  .search { min-width: 0; min-height: 30px; }
}
</style>
