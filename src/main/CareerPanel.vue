<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import { locale, tr } from "../i18n/vue";
import type { StudyAccount } from "../shared/bindings/StudyAccount";
import { commands, errorText, useSnapshot } from "../shared/engine";
import { mapLabel } from "../shared/format";
import MatchTag from "../shared/MatchTag.vue";
import { useNow } from "../shared/useNow";
import { careerPageSize, careerView as view, currentTab, openPlayer, openStudyHistory, openTab } from "./navigation";
import StudyExport from "./study/StudyExport.vue";
import { localDay } from "./study/filters";
import { journalChanged } from "./study/journal";
import { eloLabel } from "./study/labels";
import { careerFilter, periods, type CareerView } from "./career/model";
import { snapshotRange } from "./career/trend";
import { useCareer } from "./career/read";
import { useRewind } from "./career/rewind";
import { includesStrength, ratingMode } from "../shared/player-display";
import { usePlayerValues } from "../shared/usePlayerValues";
import PerformanceOverview from "./career/PerformanceOverview.vue";
import EloHistory from "./career/EloHistory.vue";
import CareerBreakdown from "./career/CareerBreakdown.vue";

const snapshot = useSnapshot();
const now = useNow(60_000);
const today = computed(() => localDay(now.value));
const { summary, recent, loading, failure, recentFailure, load } = useCareer(commands);
const range = computed(() => snapshotRange(summary.value?.ratings ?? [], recent.value[0]));
const totals = computed(() => summary.value?.totals);
const { cursor, points, point, past, loading: rewinding, failed: rewindFailed } = useRewind(summary, commands.careerSummary);
const analysis = computed(() => past.value ?? summary.value);
const account = computed(() => summary.value?.filter.accountId);
const strengths = usePlayerValues(() => includesStrength(ratingMode(snapshot.value, "profile")) && account.value != null
  ? [account.value] : [], commands.strengthRatings);
const strength = computed(() => account.value == null ? null : strengths.value[account.value]);
const elo = computed(() => range.value.missingEnd ? null : summary.value?.ratings.at(-1)?.after ?? null);
const opening = computed(() => range.value.points[0]?.phase === "before" ? range.value.points[0].value : null);
const accounts = shallowRef<StudyAccount[]>([]);
const root = ref<HTMLElement>();
let main: HTMLElement | null = null;

async function refresh() {
  if (document.hidden || currentTab.value !== "career") return;
  await load(careerFilter(view.value.accountId, view.value.days));
  if (!main || loading.value || !summary.value || failure.value) return;
  accounts.value = summary.value.facets.accounts;
  // 记录引擎解析出的实际本人，便于离开后按原账号返回。
  view.value = { ...view.value, accountId: summary.value.filter.accountId };
  await nextTick();
  if (main) main.scrollTop = view.value.scroll;
}
function choose(change: Partial<Pick<CareerView, "accountId" | "days">>) {
  view.value = { ...view.value, ...change, limit: careerPageSize, scroll: 0 };
  void refresh();
}
function remember() {
  if (main && summary.value && currentTab.value === "career") {
    view.value = { ...view.value, scroll: main.scrollTop };
  }
}
onMounted(() => {
  main = root.value?.closest("main") ?? null;
  if (main) main.scrollTop = 0;
  main?.addEventListener("scroll", remember);
  document.addEventListener("visibilitychange", refresh);
  void refresh();
});
onBeforeUnmount(() => {
  document.removeEventListener("visibilitychange", refresh);
  main?.removeEventListener("scroll", remember);
  if (main) main.scrollTop = 0;
  main = null;
});
watch([today, () => snapshot.value?.archive.seq, () => snapshot.value?.selfId,
  () => snapshot.value?.current?.matchId, () => snapshot.value?.current?.phase, () => journalChanged.value], refresh);

const when = computed(() => new Intl.DateTimeFormat(locale.value, {
  year: "numeric", month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit", hour12: false,
}));
</script>

<template>
  <section ref="root" class="card career num" :aria-label="tr('我的战绩')" :aria-busy="loading">
    <div v-if="summary?.filter.accountId != null || view.accountId != null" class="row tools">
      <div class="account row">
        <select :value="view.accountId" :aria-label="tr('本人账号')"
          @change="choose({ accountId: Number(($event.target as HTMLSelectElement).value) })">
          <option v-if="view.accountId != null && !accounts.some(a => a.id === view.accountId)" :value="view.accountId">ID {{ view.accountId }}</option>
          <option v-for="a in accounts" :key="a.id" :value="a.id">ID {{ a.id }}{{ a.name ? " · " + a.name : "" }}</option>
        </select>
        <button v-if="view.accountId != null" class="profile" type="button" @click="openPlayer(view.accountId)">{{ tr("我的档案") }}</button>
      </div>
      <div class="periods" role="group" :aria-label="tr('统计周期')">
        <button v-for="days in periods" :key="days" type="button" :aria-pressed="view.days === days"
          @click="choose({ days })">{{ days ? tr("近 {0} 天", days) : tr("全部时间") }}</button>
      </div>
      <div v-if="summary?.filter.accountId != null && totals" class="exports">
        <StudyExport :scope="{ filter: summary.filter, total: totals.total }" :disabled="loading || !!failure" />
        <StudyExport :career="summary" :disabled="loading || !!failure" />
      </div>
    </div>

    <p v-if="loading && !summary" class="hint" role="status">{{ tr("正在读取…") }}</p>
    <div v-if="failure" class="row error" role="alert">
      {{ tr("战绩读取失败") }}：{{ errorText(failure) }}
      <button type="button" @click="refresh">{{ tr("重试") }}</button>
    </div>
    <template v-if="summary && totals && analysis">
      <div v-if="summary.filter.accountId == null" class="empty">
        <h2>{{ tr("尚未识别本人账号") }}</h2>
        <p>{{ tr("进入一次对局或在比赛记录中导入本机日志，BAX 会从日志识别你的账号。") }}</p>
        <button type="button" @click="openTab('history')">{{ tr("比赛记录") }}</button>
      </div>
      <template v-else>
        <div v-if="!totals.total" class="empty">
          <h2>{{ tr("这段时间没有已确认的排位比赛。") }}</h2>
          <div class="row">
            <button v-if="view.days" type="button" @click="choose({ days: 0 })">{{ tr("全部时间") }}</button>
            <button type="button" @click="openStudyHistory({ ...summary.filter, mode: null })">{{ tr("查看所有模式") }}</button>
          </div>
        </div>
        <template v-else>
          <PerformanceOverview :player-id="account" :strength="strength" :career="summary" :recent="recent"
            :analysis="analysis" :elo="elo" :before="opening" :delta="totals.ratingDelta">
            <template v-if="point" #rewind>
              <span class="as-of" role="status">
                {{ rewindFailed ? tr("回看读取失败") : when.format(point.at) + " " + (point.phase === "after" ? tr("赛后") : tr("赛前")) }}
                {{ rewinding ? "…" : past ? " · " + tr("{0} 场", past.totals.total) : "" }}
              </span>
              <button class="live" type="button" @click="cursor = null">{{ tr("回到当前") }}</button>
            </template>
            <template #scope>
              <span v-if="!point">{{ tr("{0} 场排位", totals.total) }}</span>
              <button type="button" class="plain" :aria-expanded="!!view.methodOpen"
                @click="view = { ...view, methodOpen: !view.methodOpen }">{{ tr("统计口径") }} {{ view.methodOpen ? "▴" : "▾" }}</button>
              <button type="button" class="link" :disabled="rewinding || rewindFailed || !analysis.totals.total" @click="openStudyHistory(analysis.filter)">{{ tr("查看比赛") }}</button>
            </template>
            <template #method>
              <div v-if="view.methodOpen" class="method hint">
                <div class="row">
                  <strong>{{ tr("本人参赛 {0} 场，确认排位 {1} 场", analysis.coverage.total, analysis.totals.total) }}</strong>
                  <span v-if="analysis.filter.from != null && analysis.filter.to != null">
                    {{ localDay(analysis.filter.from) }} – {{ localDay(analysis.filter.to - 1) }}</span>
                  <span v-if="analysis.totals.dated < analysis.totals.total">{{ tr("日期未知 {0}", analysis.totals.total - analysis.totals.dated) }}</span>
                  <span>{{ tr("本机日志 {0}", analysis.totals.total - analysis.totals.remoteOnly) }}</span>
                  <span>{{ tr("仅远端战报 {0}", analysis.totals.remoteOnly) }}</span>
                  <span>{{ tr("有战报 {0}", analysis.totals.ready) }}</span>
                </div>
                <p>{{ tr("本机日志与本人参赛的归档战报按对局 ID 合并。") }}
                  {{ tr("胜率只计已判胜负的场次。ELO 净变化只计有记录的逐局增减，峰值取已知赛前和赛后分数。") }}
                  {{ tr("缺少记录时显示 –。时间未知的比赛仅计入全部时间，连胜负和每日统计只看日期已知的比赛。") }}</p>
                <p>{{ tr("场均数据与所选对局中其他玩家的场均值比较，每人计一次。损失数和损失分越低越好，同分不计入超过人数。雷达悬停提示以本机归档为参照。") }}</p>
                <p>{{ tr("价值比只计同时有摧毁分和损失分的比赛，用累计摧毁分除以累计损失分。") }}</p>
                <p>{{ tr("评级取账号当前值。击毁和生存仅计时长至少 15 分钟的比赛，效率按每分钟出兵分计算。") }}
                  {{ tr("单位偏好取各兵种出兵价值占比的场均值。") }}</p>
                <div class="row">
                  <span>{{ tr("取消 {0} · 未判定 {1}", analysis.totals.cancelled, analysis.totals.unknown) }}</span>
                  <span>{{ tr("净 ELO") }} {{ analysis.totals.rated }} / {{ analysis.totals.total }}</span>
                  <span>{{ tr("最长连胜 / 连败") }} {{ analysis.streaks.longestWin }} / {{ analysis.streaks.longestLoss }}</span>
                </div>
                <div class="row">
                  <strong>{{ tr("有效场次") }}</strong>
                  <span>{{ tr("场均表现") }} {{ analysis.totals.performanceSamples }}</span>
                  <span>{{ tr("价值比") }} {{ analysis.performance.valueRatioSamples }}</span>
                  <span>{{ tr("击毁") }} {{ analysis.radar.destructionGames }}</span>
                  <span>{{ tr("生存") }} {{ analysis.radar.lossGames }}</span>
                  <span>{{ tr("效率") }} {{ analysis.radar.efficiencyGames }}</span>
                  <span>{{ tr("单位偏好") }} {{ analysis.radar.preferenceGames }}</span>
                </div>
              </div>
            </template>
          </PerformanceOverview>
          <CareerBreakdown :summary="summary">
            <EloHistory v-model="cursor" :summary="summary" :points="points" />
            <div v-if="totals.dated" class="snapshots row hint">
              <button v-for="point in range.points" :key="point.matchId + point.phase" type="button"
                :title="tr('查看比赛 {0}', point.matchId)" @click="openStudyHistory(summary.filter, point.matchId)">
                {{ localDay(point.at) }} {{ point.phase === "before" ? tr("赛前") : tr("赛后") }}
                <strong>{{ eloLabel(point.value) }}</strong>
              </button>
              <span v-if="range.missingEnd">{{ tr("最近一场缺少赛后 ELO") }}</span>
              <span class="peak">{{ tr("ELO 峰值") }} <strong>{{ eloLabel(totals.peakRating) }}</strong></span>
            </div>
          </CareerBreakdown>
          <section v-if="recent.length || recentFailure" class="recent">
            <h2>{{ tr("最近比赛") }}</h2>
            <div v-if="recentFailure" class="row error" role="alert">
              {{ tr("最近比赛读取失败") }}：{{ errorText(recentFailure) }}
              <button type="button" @click="refresh">{{ tr("重试") }}</button>
            </div>
            <button v-for="r in recent.slice(0, 6)" :key="r.matchId" type="button" class="match" @click="openStudyHistory(summary.filter, r.matchId)">
              <MatchTag :kind="r.outcome" />
              <span>{{ r.map ? mapLabel(r.map) : tr("地图未知") }} <small v-if="!r.hasLocalLog" class="hint">{{ tr("远端") }}</small></span>
              <span class="hint id">ID {{ r.matchId }}</span>
              <span class="hint date">{{ r.at == null ? tr("时间未知") : when.format(r.at) }}</span>
              <span class="delta">ELO {{ eloLabel(r.ratingDelta, true) }}</span>
            </button>
          </section>
        </template>
      </template>
    </template>
  </section>
</template>

<style scoped>
.career { container: career / inline-size; overflow-wrap: anywhere; }
.career :deep(:focus-visible) { outline: 2px solid var(--bax-accent-text); outline-offset: 1px; }
h2 { margin: 0; }
.tools { gap: .6em .85em; }
.account { flex-wrap: nowrap; min-width: 0; max-width: 100%; }
.account button { white-space: nowrap; }
select {
  padding: 5px 8px;
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-sm);
  background: var(--bax-surface-2);
  max-width: 20em;
  min-width: 0;
  text-overflow: ellipsis;
  font-weight: 600;
}
option { background: var(--bax-option-bg); }
select:hover { border-color: var(--bax-accent); }
.periods { margin-inline-start: auto; display: flex; flex-wrap: wrap; gap: 2px; }
.periods button { padding-inline: .72em; color: var(--bax-soft); background: transparent; border-color: transparent; }
.periods [aria-pressed=true] { color: var(--bax-fg); background: var(--bax-selected-bg); font-weight: 600; border-color: var(--bax-border); }
.empty { padding-block: 2em; }
.empty h2 { margin-bottom: .7em; }
.exports { display: flex; gap: .5em; }
.exports :deep(.export-action:not(.csv)) {
  background: var(--bax-accent);
  border-color: var(--bax-accent);
  color: var(--bax-on-accent);
  padding-inline: 1em;
  font-weight: 650;
}
.plain { color: var(--bax-soft); background: transparent; border: 0; font: inherit; padding: .2em .25em; }
.plain:hover { color: var(--bax-fg); }
.as-of { color: var(--bax-fg); }
.live { border: 0; padding: .15em .4em; font-size: 1em; color: var(--bax-accent-text); background: var(--bax-selected-bg); }
.peak { margin-left: auto; }
.career :deep(.link) {
  padding: .22em .35em;
  margin-left: auto;
  color: var(--bax-accent-text);
  font-size: .92em;
  background: transparent;
  border-color: transparent;
}
.career :deep(.link:hover) { background: var(--bax-row-hover); border-color: var(--bax-border); }
.snapshots { margin-top: .85em; gap: .45em 1em; }
.snapshots button { color: var(--bax-soft); padding: .2em .5em; }
.snapshots strong { color: var(--bax-fg); margin-inline-start: .35em; font-size: 1.12em; }
.method { background: var(--bax-surface-2); padding: .85em 1em; margin: -.2em 0 1em; line-height: 1.6; color: var(--bax-soft); }
.method strong { color: var(--bax-fg); }
.method .row { gap: .2em 1.2em; }
.method p { margin: .45em 0; }
.recent { padding-top: 1.4em; }
.recent h2 { margin-bottom: .6em; }
.match {
  display: grid;
  grid-template-columns: 3.6em minmax(0, 1fr) 10em 14em 8em;
  gap: .5em;
  width: 100%;
  align-items: center;
  text-align: left;
  border: 0;
  border-top: 1px solid var(--bax-divider);
  border-radius: 0;
  background: transparent;
  padding: .52em .4em;
}
.match:hover, .match:focus-visible { background: var(--bax-row-hover); border-color: var(--bax-divider); }
.delta { text-align: right; }
@container career (max-width: 50em) {
  .periods { margin-left: 0; }
  .match { grid-template-columns: 3.6em minmax(0, 1fr) auto; gap: .2em .5em; }
  .id { grid-area: 2 / 3; text-align: right; }
  .date { grid-area: 2 / 2; }
}
@container career (max-width: 29em) {
  .periods button { padding-inline: .32em; }
}
</style>
