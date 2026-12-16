<script setup lang="ts">
import { locale, specializationName, tr } from "../i18n/vue";
import { computed, onActivated, onBeforeUnmount, onDeactivated, reactive, ref, shallowRef, watch } from "vue";

import type { PlayerDetail } from "../shared/bindings/PlayerDetail";
import type { PlayerSearchHit } from "../shared/bindings/PlayerSearchHit";
import { commands, errorText, useSnapshot } from "../shared/engine";
import { ago, minutes, percent, rating, ratio } from "../shared/format";
import { useNow } from "../shared/useNow";
import type { PlayerFight } from "../shared/bindings/PlayerFight";
import { playerAverages, combatAxes, preferenceAxes, unitPreferenceSections } from "../shared/player-analysis";
import { playerArchiveRevision } from "../shared/player-archive";
import { profileRefreshes, refreshProfile, syncFights } from "./player-fight-sync";
import { careerView, goBack, openCareer, openPlayer, openPlayerHistory, openPlayerPreview, playerPreview as preview } from "./navigation";
import PlayerRadar from "../shared/PlayerRadar.vue";
import PlayerUnitPreferences from "./PlayerUnitPreferences.vue";
import PlayerFightArchive from "./PlayerFightArchive.vue";
import PlayerReportPreview from "./PlayerReportPreview.vue";
import { archiveBadges } from "../shared/roster";
import UnitPreferenceBadge from "../shared/UnitPreferenceBadge.vue";
import type { UnitPreference } from "../shared/bindings/UnitPreference";
import PlayerBadges from "../shared/PlayerBadges.vue";
import { countries } from "../../crates/bax-engine/src/spec-units.json";
import Sparkline from "./Sparkline.vue";
import SpecIcon from "../shared/SpecIcon.vue";
import { badgeNames, displaySettings, includesStrength, ratingMode, visibleBadges } from "../shared/player-display";
import PlayerRatingBadge from "../shared/PlayerRatingBadge.vue";
import PlayerBanBadge from "./PlayerBanBadge.vue";
import type { PlayerRating } from "../shared/usePlayerRatings";

const props = defineProps<{ id: number; searchHit?: PlayerSearchHit | null; playerRating?: PlayerRating; preference?: UnitPreference }>();
const emit = defineEmits<{ profileSaved: [] }>();

const archiveReady = ref(false);
const hasSyncedFights = ref(false);
const fights = shallowRef<PlayerFight[]>([]);
const averages = computed(() => playerAverages(fights.value));
const preferenceSections = computed(() => unitPreferenceSections(fights.value));
const now = useNow(60_000);
const detail = shallowRef<PlayerDetail | null>(null);
const coPlayerQuery = ref("");
const coPlayerList = ref<HTMLUListElement>();
const coPlayers = computed(() => detail.value?.coPlayers ?? []);
const filteredCoPlayers = computed(() => {
  const query = coPlayerQuery.value.trim().normalize("NFKC").toLowerCase();
  return query ? coPlayers.value.filter(p => String(p.id).includes(query) ||
    p.name?.normalize("NFKC").toLowerCase().includes(query)) : coPlayers.value;
});
// 搜索始终覆盖完整名单；滚动或键盘走到末尾才追加节点。
const chunkSize = 60;
const renderLimit = ref(chunkSize);
const visibleCoPlayers = computed(() => filteredCoPlayers.value.slice(0, renderLimit.value));
function revealCoPlayers() {
  const list = coPlayerList.value;
  if (list && list.scrollHeight - list.scrollTop - list.clientHeight < 160 && renderLimit.value < filteredCoPlayers.value.length) {
    renderLimit.value += chunkSize;
  }
}
watch(coPlayerQuery, () => {
  renderLimit.value = chunkSize;
  if (coPlayerList.value) coPlayerList.value.scrollTop = 0;
});
const loading = ref(false);
const missing = ref(false);
const failure = ref<string | null>(null);
const drafts = reactive(new Map<number, string>());
const pendingSaves = reactive(new Set<number>());
const savingFavorites = reactive(new Set<number>());
const noteDirty = computed(() => drafts.has(props.id));
const savingNote = computed(() => pendingSaves.has(props.id));
const noteMessage = ref<{ ok: boolean; text: string } | null>(null);
const noteDraft = computed({
  get: () => drafts.get(props.id) ?? detail.value?.note?.body ?? "",
  set(body: string) {
    drafts.set(props.id, body);
    noteMessage.value = null;
  },
});
const refreshingPlayers = reactive(new Set<number>());
const refreshing = computed(() => refreshingPlayers.has(props.id));
const snapshot = useSnapshot();
const badgeRow = computed(() => archiveBadges(props.id, snapshot.value?.current, detail.value?.profile, detail.value?.traceCount));
const badges = computed(() => visibleBadges(badgeRow.value, displaySettings(snapshot.value), "profile", {
  observedWarnings: detail.value?.observedWarnings,
  observations: detail.value?.warningEvidence,
  currentMatchId: snapshot.value?.current?.matchId,
}));
const showTrace = computed(() => badges.value.some(tag => tag.symbol === "标"));
const traceCheckedAt = computed(() => badgeRow.value.traceCount === detail.value?.traceCount ? detail.value?.traceCheckedAt : null);
function checkedTime(at: number) {
  return new Date(at).toLocaleString(locale.value, { dateStyle: "medium", timeStyle: "short", hour12: false });
}
const showStrength = computed(() => includesStrength(ratingMode(snapshot.value, "profile")));
const pageActive = ref(true);
const profileMaxAge = 24 * 60 * 60 * 1000;
let loadSequence = 0;
let checkFreshness = false;

async function load() {
  const sequence = ++loadSequence;
  const requestedId = props.id;
  loading.value = true;
  failure.value = null;
  try {
    const result = await commands.playerDetail(requestedId);
    if (sequence === loadSequence && requestedId === props.id) {
      detail.value = result;
      missing.value = result == null;
      if (checkFreshness) {
        checkFreshness = false;
        if (profileRefreshes.has(requestedId) || !result?.profile || result.fetchedAt == null
          || Date.now() - result.fetchedAt >= profileMaxAge) {
          void refresh(requestedId, false);
        }
      }
    }
  } catch (error) {
    if (sequence === loadSequence) failure.value = errorText(error);
  } finally {
    if (sequence === loadSequence) loading.value = false;
  }
}

watch(() => props.id, () => {
  noteMessage.value = null;
  detail.value = null;
  coPlayerQuery.value = "";
  renderLimit.value = chunkSize;
  missing.value = false;
  fights.value = [];
  archiveReady.value = false;
  hasSyncedFights.value = false;
}, { immediate: true });

onActivated(() => { pageActive.value = true; });
onDeactivated(() => { pageActive.value = false; });
onBeforeUnmount(() => { pageActive.value = false; });
let savedSelection: PlayerSearchHit | null = null;
watch([() => props.id, () => props.searchHit, pageActive], async ([id, hit, active], _, cleanup) => {
  if (!active) return;
  let current = true;
  cleanup(() => { current = false; checkFreshness = false; ++loadSequence; });
  if (hit?.id === id && hit !== savedSelection) {
    try {
      await commands.saveBatracePlayer(hit);
      if (current) savedSelection = hit;
    } catch (error) {
      if (current) failure.value = tr("保存玩家失败：{0}", errorText(error));
      return;
    }
    if (!current) return;
    emit("profileSaved");
  }
  checkFreshness = true;
  await load();
}, { immediate: true });
// Merge a burst of related reports. Hidden profiles read current data when reactivated.
let reloadTimer: number | undefined;
function cancelReload() {
  window.clearTimeout(reloadTimer);
  reloadTimer = undefined;
}
watch([() => props.id, pageActive], cancelReload);
onBeforeUnmount(cancelReload);
function queueReload() {
  if (!pageActive.value) return;
  cancelReload();
  reloadTimer = window.setTimeout(() => { reloadTimer = undefined; void load(); }, 350);
}
watch([() => props.id, () => playerArchiveRevision(snapshot.value?.archive, props.id)], ([id], [previousId]) => {
  if (id === previousId) queueReload();
});
watch(() => {
  const match = snapshot.value?.current;
  return match?.players?.find(p => p.id === props.id)?.traceCount;
}, count => {
  if (count != null && count !== detail.value?.traceCount) queueReload();
});

const nickname = computed(() => {
  const d = detail.value;
  return d?.name ?? d?.logName ?? props.searchHit?.name;
});
const title = computed(() => nickname.value ?? `ID ${props.id}`);

const specCountry: Record<string, number> = countries;
const factions = [{ id: 2, get name() { return tr("美军"); } }, { id: 1, get name() { return tr("俄军"); } }];
const factionFavorites = computed(() => factions.map(faction => {
  const usage = detail.value?.profile?.favoriteSpecPairs ?? [];
  const pairs = usage.filter(pair => pair.ids.length === 2 && pair.ids.every(id => specCountry[id] === faction.id));
  const top = pairs.filter(pair => pair.games === pairs[0]?.games);
  return { ...faction, top };
}));
const maxSpecGames = computed(() => Math.max(1, ...(detail.value?.profile?.favoriteSpecs.map(s => s.games) ?? [])));

async function saveNote() {
  if (savingNote.value || !noteDirty.value) return;
  const id = props.id;
  const body = noteDraft.value;
  pendingSaves.add(id);
  try {
    await commands.setNote(id, body);
    if (props.id === id) await load();
    if (drafts.get(id) === body) {
      drafts.delete(id);
      if (props.id === id) noteMessage.value = { ok: true, text: body.trim() ? tr("已保存") : tr("已删除") };
    }
  } catch (error) {
    if (props.id === id) noteMessage.value = { ok: false, text: errorText(error) };
  } finally {
    pendingSaves.delete(id);
  }
}

async function toggleFavorite() {
  const id = props.id;
  if (!detail.value || savingFavorites.has(id)) return;
  savingFavorites.add(id);
  try {
    await commands.setPlayerFavorite(id, !detail.value.isFavorite);
    emit("profileSaved");
    if (props.id === id) await load();
  } catch (error) {
    if (props.id === id) failure.value = errorText(error);
  } finally {
    savingFavorites.delete(id);
  }
}

async function refresh(id: number, manual = true) {
  if (refreshingPlayers.has(id)) return;
  checkFreshness = false;
  refreshingPlayers.add(id);
  if (props.id === id) failure.value = null;
  try {
    const job = refreshProfile(id, showStrength.value);
    const archiveJob = manual ? syncFights(id) : Promise.resolve();
    const updated = job.profile.then(() => {
      emit("profileSaved");
      if (pageActive.value && props.id === id) {
        cancelReload();
        return load();
      }
    }, () => {});
    if (showStrength.value) void job.strength.then(() => emit("profileSaved"), () => {});
    const [profile, archive, strength] = await Promise.allSettled([job.profile, archiveJob, job.strength]);
    await updated;
    if (pageActive.value && props.id === id) {
      const errors = [
        profile.status === "rejected" ? tr("资料刷新失败：")+errorText(profile.reason) : "",
        archive.status === "rejected" ? tr("对局刷新失败：")+errorText(archive.reason) : "",
        strength.status === "rejected" ? tr("评级用的比赛摘要没有取到：")+errorText(strength.reason) : "",
      ].filter(Boolean);
      if (errors.length) failure.value = errors.join("；");
    }
  } finally {
    refreshingPlayers.delete(id);
  }
}
</script>

<template>
  <section class="card detail">
    <div class="row head">
      <div class="dossier">
        <div class="identity">
          <h2 :class="{ 'banned-nickname': detail?.profile?.rank === -1 && nickname }">{{ title }}</h2>
          <PlayerBanBadge v-if="detail?.profile?.rank === -1" />
          <UnitPreferenceBadge :preference="preference" />
          <PlayerBadges page="profile" :observed-warnings="detail?.observedWarnings" :row="badgeRow" />
          <button v-if="detail" type="button" class="favorite" :aria-pressed="detail.isFavorite"
            :disabled="savingFavorites.has(id)" :aria-label="tr('收藏玩家')" :title="detail.isFavorite ? tr('取消收藏') : tr('收藏玩家')" @click="toggleFavorite">
            <svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true">
              <path d="m12 3 2.8 5.7 6.3.9-4.5 4.4 1.1 6.2-5.7-3-5.7 3 1.1-6.2-4.5-4.4 6.3-.9Z" />
            </svg>
          </button>
        </div>
        <PlayerRatingBadge detailed :rating="playerRating" />
        <span v-if="refreshing && showStrength" class="hint" role="status">{{ playerRating?.strength ? tr("正在更新评级…") : tr("正在计算评级…") }}</span>
        <span v-if="detail?.isSelf" class="tag">{{ tr("本机") }}</span>
        <div class="metadata">
          <span class="hint">ID {{ id }}</span>
          <span v-if="detail?.logName && detail.logName !== detail.name" class="hint">{{ tr("日志名 {0}", detail.logName) }}</span>
          <span v-if="detail?.steamId || searchHit?.steam_id" class="hint">Steam64 {{ detail?.steamId ?? searchHit?.steam_id }}</span>
        </div>
      </div>
      <div class="refresh">
        <small v-if="detail?.firstSeenAt != null && archiveReady && !hasSyncedFights && !refreshing" class="hint first-sync">
          {{ tr("尚未查询近期战局，当前统计仅基于本地战报。") }}
        </small>
        <button v-if="detail?.isSelf || careerView.accountId === id" type="button" @click="openCareer(id)">{{ tr("我的战绩") }}</button>
        <button v-else type="button" :title="tr('在比赛记录中查看包含这名玩家的对局')" @click="openPlayerHistory(id, title)">{{ tr("同场记录") }}</button>
        <button class="feature-action" :title="tr('刷新玩家资料和最近 20 场对局')" :disabled="refreshing" @click="refresh(id)">{{ refreshing ? tr("正在刷新…") : tr("刷新资料") }}</button>
      </div>
    </div>
    <p v-if="failure" class="error">{{ failure }}</p>
    <p v-if="missing && refreshing" class="hint" role="status">{{ tr("正在获取玩家资料…") }}</p>
    <p v-else-if="missing" class="hint">{{ tr("本地还没有这名玩家的资料。点击“刷新资料”可从 STB 获取。") }}</p>

    <details v-if="detail && badges.length" :key="id" class="badge-evidence">
      <summary>{{ tr("标记依据") }}</summary>
      <section v-for="tag in badges" :key="tag.symbol">
        <div class="row">
          <strong>{{ badgeNames[tag.symbol] }}</strong>
          <span class="hint">{{ tag.previous ? tr("历史标记") : tr("当前标记") }}</span>
          <span v-if="tag.evidence" class="hint">{{ tr("本机记录于对局 {0} · {1}", tag.evidence.observedIn, checkedTime(tag.evidence.observedAt)) }}</span>
          <span v-else-if="tag.symbol === '标' && traceCheckedAt != null" class="hint">{{ tr("标记查询时间 {0}", checkedTime(traceCheckedAt)) }}</span>
          <span v-else-if="tag.symbol === '小' && detail.fetchedAt != null" class="hint">{{ tr("玩家资料 · {0}", checkedTime(detail.fetchedAt)) }}</span>
          <span v-if="tag.evidence || (!tag.previous && !['标', '小', '作'].includes(tag.symbol))" class="hint">{{ tr("战报样本") }}</span>
        </div>
        <p>{{ tag.previous && !tag.evidence ? tr("旧记录只保留了标签，缺少依据和时间。") : tag.detail }}</p>
      </section>
      <small class="hint">{{ tr("标记仅供参考，请结合实际对局判断。") }}</small>
    </details>

    <div v-if="detail" class="overview">
    <div class="stats">
      <div><label>ELO</label><span class="num big">{{ rating(detail.profile?.rating) }}</span></div>
      <div><label>{{ tr("等级") }}</label><span class="num">{{ detail.profile?.level ?? "–" }}</span></div>
      <div v-if="showTrace" :title="traceCheckedAt != null ? tr('标记查询时间 {0}', checkedTime(traceCheckedAt)) : undefined"><label>{{ tr("BATrace 标记") }}</label><span class="num">{{ tr("{0} 次", badgeRow.traceCount) }}</span></div>
      <div><label>{{ tr("排名") }}</label><span class="num">{{ detail.profile?.rank ?? "–" }}</span></div>
      <div><label>{{ tr("排位场次") }}</label><span class="num">{{ detail.profile?.ratingGames ?? "–" }}</span></div>
      <div><label>{{ tr("胜率") }}</label><span class="num">{{ percent(detail.profile?.ranked?.winRate) }}</span></div>
      <div><label>{{ tr("离场") }}</label><span class="num">{{ detail.profile?.ranked?.leaves ?? "–" }}</span></div>
      <div><label>{{ tr("损毁比") }}</label><span class="num">{{ ratio(detail.profile?.ranked?.killLossRatio) }}</span></div>
      <div><label>{{ tr("价值比") }}</label><span class="num">{{ ratio(detail.profile?.ranked?.costRatio) }}</span></div>
      <div><label>{{ tr("场均时长") }}</label><span class="num">{{ minutes(detail.profile?.ranked?.averageMinutes) }}</span></div>
      <div><label>{{ tr("资料时间") }}</label><span>{{ ago(detail.fetchedAt, now) }}</span></div>
    </div>
    <div class="radars">
      <PlayerRadar :title="tr('作战效能')" :axes="combatAxes" :values="averages.combat" :games="averages.games" :destruction-games="averages.destructionGames" :loss-games="averages.lossGames" :efficiency-games="averages.efficiencyGames" />
      <PlayerRadar :title="tr('单位偏好')" :axes="preferenceAxes" :values="averages.preferences" :games="averages.preferenceGames" />
      <p v-if="archiveReady && Math.min(averages.destructionGames, averages.lossGames, averages.efficiencyGames, averages.preferenceGames) < 5" class="sample-warning" role="status">{{ tr("部分统计的有效对局不足 5 场，作战效能与单位偏好可能不准确。") }}</p>
    </div>
    </div>
    <p v-else-if="loading" class="hint">{{ tr("正在读取…") }}</p>

    <template v-if="detail">
      <h3 data-code="NOTES">{{ tr("备注") }}</h3>
      <textarea
        v-model="noteDraft"
        :aria-label="tr('玩家备注')"
        rows="3"
        maxlength="2000"
        :placeholder="tr('只保存在本机，对局时显示在悬浮窗上')"
      />
      <div class="row">
        <button class="primary" :disabled="!noteDirty || savingNote" @click="saveNote">{{ savingNote ? tr("保存中…") : tr("保存备注") }}</button>
        <button v-if="noteDirty" :disabled="savingNote" @click="drafts.delete(id); noteMessage = null">{{ tr("放弃修改") }}</button>
        <span v-if="noteDirty" class="hint">{{ tr("未保存") }}</span>
        <span class="hint num">{{ noteDraft.length }}/2000</span>
        <span v-if="detail.note && !noteDirty" class="hint">{{ tr("更新于 {0}", ago(detail.note.updatedAt, now)) }}</span>
        <span v-if="noteMessage" :class="noteMessage.ok ? 'ok' : 'error'">{{ noteMessage.text }}</span>
      </div>

      <h3 data-code="SPECIALIZATIONS">{{ tr("专精使用") }}</h3>
      <div class="faction-specs">
        <section v-for="faction in factionFavorites" :key="faction.id">
          <h4>{{ tr("{0}常用专精", faction.name) }}</h4>
          <div v-for="pair in faction.top" :key="pair.ids.join('-')" class="favorite-pair">
            <span class="pair-icons"><SpecIcon v-for="id in pair.ids" :key="id" :id="id" :label="pair.name" /></span>
            <span>{{ specializationName(pair.name) }}</span><small>{{ tr("{0} 场", pair.games) }}</small>
          </div>
          <small v-if="!faction.top.length" class="hint">{{ tr("暂无已识别组合") }}</small>
        </section>
      </div>
      <p v-if="detail.profile?.specSampleMatches" class="hint">{{ tr("最近 {0} 场多人战报 · 已识别 {1} 场", detail.profile.specSampleMatches, detail.profile.specIdentifiedMatches) }}</p>
      <ul v-if="detail.profile?.favoriteSpecs.length" class="spec-chart" :aria-label="tr('专精使用场次')">
        <li v-for="spec in detail.profile.favoriteSpecs" :key="spec.ids[0]" :aria-label="tr('{0}：{1} 场', specializationName(spec.name), spec.games)" class="reading-row">
          <SpecIcon :id="spec.ids[0]!" :label="spec.name" />
          <span class="spec-name">{{ specializationName(spec.name) }}</span>
          <span class="spec-track" aria-hidden="true"><span :style="{ width: `${spec.games / maxSpecGames * 100}%` }" /></span>
          <span class="num spec-count">{{ tr("{0} 场", spec.games) }}</span>
        </li>
      </ul>
      <p v-else class="hint">{{ tr("暂无可识别的多人战报。") }}</p>

      <PlayerUnitPreferences :sections="preferenceSections" />

      <div class="archive-summary">
        <section class="peers" :class="{ compact: coPlayers.length < 9 }">
          <h3>{{ tr("同场玩家") }} <span v-if="coPlayers.length" class="num hint" aria-live="polite">
            {{ coPlayerQuery.trim() ? filteredCoPlayers.length + " / " : "" }}{{ coPlayers.length }}
          </span></h3>
          <template v-if="coPlayers.length">
            <input v-model="coPlayerQuery" type="search" :placeholder="tr('按昵称或 ID 搜索')"
              :aria-label="tr('搜索同场玩家')" @keydown.esc.stop="coPlayerQuery = ''" />
            <ul v-if="filteredCoPlayers.length" ref="coPlayerList" class="co-players" @scroll.passive="revealCoPlayers">
              <li v-for="(player, index) in visibleCoPlayers" :key="player.id">
                <a :href="`?tab=players&player=${player.id}`" :title="`ID ${player.id}`" @click.exact.prevent="openPlayer(player.id)"
                  @focus="index === renderLimit - 1 && (renderLimit += chunkSize)">{{ player.name || `ID ${player.id}` }}</a>
                <span class="num">{{ tr("{0} 场", player.games) }}</span>
              </li>
            </ul>
            <p v-else class="hint" role="status">{{ tr("没有匹配的同场玩家。") }}</p>
          </template>
          <p v-else class="hint">{{ tr("收录的对局中，暂无同场两次及以上的玩家。") }}</p>
        </section>
        <section id="elo-history"><h3>{{ tr("ELO 变化") }}</h3><Sparkline :key="id" :matches="detail.matchRatings ?? []" :history="detail.history" /></section>
      </div>

    </template>

    <PlayerFightArchive :page-active="pageActive" v-model:fights="fights" v-model:ready="archiveReady" v-model:has-synced="hasSyncedFights" :id="id" :encounters="detail?.isSelf ? [] : (detail?.matches ?? [])" @preview="openPlayerPreview" />
    <PlayerReportPreview v-if="preview" :match-id="preview.id" :map="preview.map" :player-id="id" :player-name="title" @close="goBack" />

  </section>
</template>

<style scoped>
.head h2 {
  margin: 0;
}
.badge-evidence { margin-top: calc(10px * var(--bax-density)); overflow-wrap: anywhere; }
.badge-evidence summary { width: fit-content; cursor: pointer; color: var(--bax-link); padding: 3px 0; }
.badge-evidence summary:hover { text-decoration: underline; }
.badge-evidence summary:focus-visible { outline: 2px solid var(--bax-accent); outline-offset: 2px; }
.badge-evidence section { margin-block: 8px; padding-top: 8px; border-top: 1px solid var(--bax-border); }
.badge-evidence .row { flex-wrap: wrap; }
.badge-evidence p { white-space: pre-line; line-height: 1.5; margin: 5px 0; font-variant-numeric: tabular-nums; }
.dossier, .metadata { display: contents; }

.faction-specs {display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,15em),1fr));gap:12px;}
.faction-specs h4 {margin:0 0 5px;font-size:inherit;}
.favorite-pair {display:grid;grid-template-columns:auto minmax(0,1fr) max-content;align-items:center;gap:6px;margin:4px 0;}
.favorite-pair > span { overflow-wrap:anywhere; }
.pair-icons {display:flex;flex:none;}
.favorite-pair small {white-space:nowrap;color:var(--bax-muted);}
.spec-chart { list-style: none; padding: 0; margin: 12px 0 24px; max-width: 760px; }
.spec-chart { display: grid; grid-template-columns: 28px minmax(0, 1fr) minmax(40px, 2fr) max-content; gap: 8px 10px; }
.spec-chart li { display: grid; grid-column: 1 / -1; grid-template-columns: subgrid; align-items: center; }
.spec-name { overflow-wrap: anywhere; font-size: calc(13px * var(--bax-font-scale)); }
.spec-track { display: block; height: 8px; border-radius: min(3px, var(--bax-radius-xs)); background: var(--bax-surface-2); }
.spec-track > span { display: block; height: 100%; border-radius: inherit; background: var(--bax-data); }
.spec-count { text-align: right; font-size: calc(12px * var(--bax-font-scale)); }

.tag {
  padding: 1px 8px;
  border-radius: var(--bax-radius-xs);
  background: color-mix(in srgb, var(--bax-accent) 15%, transparent);
  color: var(--bax-accent-text);
  font-size: calc(12px * var(--bax-font-scale));
}

.identity { display: inline-flex; align-items: center; flex-wrap: wrap; gap: 3px; min-width: 0; }
.identity h2 { overflow-wrap: anywhere; }
.favorite { display: grid; place-items: center; flex: none; width: 28px; height: 28px; padding: 0; background: transparent; border: 0; color: var(--bax-muted); }
.favorite path { fill: none; stroke: currentColor; stroke-width: 1.6; stroke-linejoin: round; }
.favorite:hover, .favorite[aria-pressed="true"] { color: var(--bax-accent-text); }
.favorite[aria-pressed="true"] path { fill: currentColor; }
.favorite:focus-visible { outline: 2px solid var(--bax-accent); }
.refresh { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; margin-left: auto; }
.first-sync { color: var(--bax-warn); }

.detail {container-type:inline-size;}
.archive-summary { display:grid; grid-template-columns:minmax(0,1fr) minmax(0,1.6fr); gap:16px; margin-block:18px; }
.archive-summary section { min-width:0; padding:12px; border:1px solid var(--bax-border); border-radius:var(--bax-radius-sm); }
.archive-summary h3 { margin:0 0 10px; }
.archive-summary p { margin:0; }
.peers { display:flex; flex-direction:column; }
.peers h3 { display:flex; align-items:center; justify-content:space-between; }
.peers input { width:100%; padding:.45em .65em; margin-bottom:.45em; color:var(--bax-fg); background:var(--bax-surface-2); border:1px solid var(--bax-border); border-radius:var(--bax-radius-sm); }
.peers p { padding:.4em 0; }
.co-players { list-style:none; padding:0; margin:0; overflow:auto; overscroll-behavior:contain; min-height:12em; flex:1 0 0; }
.peers.compact { align-self:start; }
.compact .co-players { flex:auto; min-height:0; }
.co-players li { display:flex; align-items:baseline; justify-content:space-between; gap:8px; padding:.42em .3em; }
.co-players li + li { border-top:1px solid var(--bax-divider); }
.co-players li:hover { background:var(--bax-row-hover); }
.co-players a { text-overflow:ellipsis; white-space:nowrap; overflow:hidden; color:var(--bax-link); }
.co-players .num { flex:none; color:var(--bax-soft); }
.peers :focus-visible { outline:2px solid var(--bax-accent-text); outline-offset:1px; }
@container (max-width:38em) {
  .archive-summary { grid-template-columns:minmax(0,1fr); }
  .peers:not(.compact) .co-players { min-height:16em; }
}
.overview {display:grid;grid-template-columns:minmax(185px,1fr) minmax(0,2fr);align-items:start;gap:16px;margin:20px 0 8px;}
.radars {min-width:0;display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:8px 16px;}
.sample-warning {grid-column:1/-1;text-align:center;margin:0;font-size:calc(12px * var(--bax-font-scale));line-height:1.45;color:var(--bax-caution);}
@container (max-width:760px) {.overview {grid-template-columns:minmax(0,1fr);}.overview .stats {grid-column:1/-1;grid-template-columns:repeat(auto-fit,minmax(calc(88px * var(--bax-font-scale)),1fr));}}
@container (max-width:470px) {.radars {grid-template-columns:minmax(0,1fr);}.overview .radar {width:100%;}}
.stats {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: calc(12px * var(--bax-density));
  margin-top: 0;
}

.stats div {
  display: grid;
  grid-row: span 2;
  grid-template-rows: subgrid;
  row-gap: 2px;
  min-width: 0;
  overflow-wrap: anywhere;
}

.stats label {
  font-size: calc(12px * var(--bax-font-scale));
  color: var(--bax-muted);
}

.big {
  font-size: calc(20px * var(--bax-font-scale));
  font-weight: 600;
  color: var(--bax-value);
}

textarea {
  width: 100%;
  padding: 8px;
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-sm);
  background: var(--bax-surface-2);
  color: inherit;
  font: inherit;
  resize: vertical;
}

textarea:focus {
  outline: none;
  border-color: var(--bax-accent);
}

@container style(--bax-player-layout: console) {
  .detail { background: var(--bax-player-bg); padding-top: calc(10px * var(--bax-density)); }
  .head { padding-bottom: calc(9px * var(--bax-density)); border-bottom: 1px solid var(--bax-divider); }
  .dossier, .metadata {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 5px 10px;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .dossier { flex: 1 1 17em; }
  .identity { gap: 5px; }
  .identity h2 {
    font: 700 calc(20px * var(--bax-font-scale))/1.1 "Barlow Semi Condensed", var(--bax-font);
    color: var(--bax-brand);
    letter-spacing: .015em;
  }
  .metadata { flex-basis: 100%; row-gap: 2px; }
  .metadata .hint, textarea + .row .hint { font: calc(11px * var(--bax-font-scale))/1.4 var(--bax-mono); }
  .refresh { flex: 0 1 auto; justify-content: end; }
  .refresh button, textarea + .row button { font-size: calc(12px * var(--bax-font-scale)); padding: 5px 11px; }
  .overview { margin: 0; align-items: center; }
  .stats { gap: calc(12px * var(--bax-density)) 0; padding-block: calc(12px * var(--bax-density)); }
  .stats div { row-gap: 0; }
  .stats div:nth-child(even) { padding-left: .8em; border-left: 1px solid var(--bax-divider); }
  .stats span { line-height: calc(26px * var(--bax-font-scale)); }
  .stats .num { font-family: var(--bax-mono); font-weight: 500; font-size: calc(18px * var(--bax-font-scale)); }
  .stats .big { font-weight: 700; font-size: calc(24px * var(--bax-font-scale)); letter-spacing: .02em; text-shadow: var(--bax-player-glow); }
  .detail > h3 {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-top: calc(14px * var(--bax-density));
    font-size: inherit;
    color: var(--bax-fg);
    letter-spacing: .04em;
  }
  .detail > h3:lang(zh)::before {
    content: attr(data-code);
    order: 1;
    color: var(--bax-muted);
    font: calc(10px * var(--bax-font-scale)) var(--bax-mono);
    letter-spacing: .13em;
  }
  .detail > h3::after {
    content: "";
    order: 2;
    flex: 1;
    height: 5px;
    background: linear-gradient(var(--bax-divider), var(--bax-divider)) center / 100% 1px no-repeat;
    border-right: 1px solid var(--bax-muted);
  }
  textarea {
    display: block;
    height: 4.4em;
    padding: 7px 10px;
    background: var(--bax-player-field);
    font-size: calc(13px * var(--bax-font-scale));
  }
  textarea + .row { margin-top: 8px; gap: 11px; }
  textarea + .row button.primary:disabled {
    opacity: 1;
    color: var(--bax-accent-text);
    background: color-mix(in srgb, var(--bax-accent) 14%, transparent);
    border-color: color-mix(in srgb, var(--bax-accent) 48%, transparent);
    font-weight: 400;
  }
  .faction-specs { gap: 16px; }
  .faction-specs section {
    --side: var(--bax-alpha);
    font-size: calc(12px * var(--bax-font-scale));
    padding: 7px 10px;
    background: linear-gradient(105deg, color-mix(in srgb, var(--side) 13%, transparent), color-mix(in srgb, var(--side) 4%, transparent));
    border-left: 2px solid var(--side);
  }
  .faction-specs section + section { --side: var(--bax-bravo); }
  .faction-specs h4 { color: var(--side); }
  .favorite-pair { margin: 0; }
  .favorite-pair small, .spec-count { font: calc(12px * var(--bax-font-scale)) var(--bax-mono); color: var(--bax-fg); }
  .faction-specs + .hint { margin-top: 8px; font-size: calc(11px * var(--bax-font-scale)); }
  .spec-track { height: 6px; mask-image: repeating-linear-gradient(90deg, currentColor 0 calc(5% - 1px), transparent calc(5% - 1px) 5%); }
}

@container style(--bax-panel-finish: ironbow) {
  .detail > h3 { padding-left: 21px; background: linear-gradient(110deg, transparent 20%, var(--bax-accent) 20% 36%, transparent 36% 51%, var(--bax-accent) 51% 67%, transparent 67%) left center / 17px 13px no-repeat; }
  .spec-track { height: 8px; container-type: inline-size; }
  /* 所有条共用同一量程，短条仅显示色谱的低端。 */
  .spec-track > span { background: var(--bax-spectrum) left / 100cqi 100% no-repeat; }
}

@container style(--bax-panel-finish: glass) {
  .detail { padding-top: calc(16px * var(--bax-density)); }
  .head { padding-bottom: calc(14px * var(--bax-density)); }
  .identity h2 { font: 800 clamp(1.35em, 4.4cqi, 1.93em)/1.1 var(--bax-title-font); letter-spacing: -.025em; }
  .metadata .hint { font-size: calc(12px * var(--bax-font-scale)); }
  .refresh button { padding: 8px 16px; font-size: calc(13px * var(--bax-font-scale)); }
  .stats .num { font-weight: 700; }
  .detail > h3::after { border: 0; }
  textarea + .row button.primary:disabled {
    color: var(--bax-muted);
    background: transparent;
    border-color: transparent;
    border-bottom-color: var(--bax-border);
  }
  .faction-specs section {
    border: 0;
    padding: 10px 12px;
    background: color-mix(in srgb, var(--bax-surface-2) 84%, transparent);
  }
}
@container (max-width: 760px) and style(--bax-player-layout: console) {
  .overview { gap: 0; }
  .overview .stats { grid-template-columns: repeat(5, minmax(0, 1fr)); }
  .stats div:nth-child(n) { padding-left: min(2cqi, 12px); border-left: 1px solid var(--bax-divider); }
  .stats div:nth-child(5n+1) { padding-left: 0; border-left: none; }
}
@container (max-width: 34em) and style(--bax-player-layout: console) {
  .overview .stats { grid-template-columns: repeat(auto-fit, minmax(min(100%, 6.5em), 1fr)); gap: 8px; }
  .stats div:nth-child(n) { padding: 0; border: none; }
  .stats .num:not(.big) { font-size: calc(16px * var(--bax-font-scale)); }
}

@container style(--bax-radar-layout: framed) {
  .radars {
    gap: 0;
    padding-block: calc(12px * var(--bax-density));
    border-left: 1px solid var(--bax-divider);
  }
  .radar + .radar { border-left: 1px solid var(--bax-divider); }
  .sample-warning { margin-top: 8px; }
}
@container (max-width: 760px) and style(--bax-radar-layout: framed) {
  .radars { border-left: 0; border-block: 1px solid var(--bax-divider); }
}
@container (max-width: 470px) and style(--bax-radar-layout: framed) {
  .radar + .radar { border-left: 0; margin-top: 12px; }
}
@container style(--bax-radar-layout: instrument) {
  .radars {
    position: relative;
    isolation: isolate;
    overflow: clip;
    gap: 0;
    margin-right: calc(-16px * var(--bax-density));
    border-block: 1px solid var(--bax-border);
    background: var(--bax-radar-bg);
  }
  .radars::before {
    content: "";
    position: absolute;
    z-index: -1;
    inset: auto -20% -27%;
    height: 65%;
    background: var(--bax-radar-grid);
    transform: perspective(135px) rotateX(60deg);
    mask-image: linear-gradient(transparent, currentColor 83%);
  }
  .radar + .radar { border-left: 1px solid var(--bax-divider); }
  .sample-warning { padding: 3px 12px 9px; }
}
@container (max-width: 760px) and style(--bax-radar-layout: instrument) {
  .radars { margin-left: calc(-16px * var(--bax-density)); }
}
@container (max-width: 470px) and style(--bax-radar-layout: instrument) {
  .radar + .radar { border-left: 0; border-top: 1px solid var(--bax-divider); }
}

</style>
