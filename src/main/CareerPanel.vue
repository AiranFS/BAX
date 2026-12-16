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
import { ratingLabel } from "./study/labels";
import { careerFilter, careerStats, periods, type CareerView } from "./career/model";
import { snapshotRange } from "./career/trend";
import { useCareer } from "./career/read";
import CareerTrend from "./career/CareerTrend.vue";
import CareerBreakdown from "./career/CareerBreakdown.vue";

const snapshot = useSnapshot();
const now = useNow(60_000);
const today = computed(() => localDay(now.value));
const { summary, recent, loading, failure, recentFailure, load } = useCareer(commands);
const range = computed(() => snapshotRange(summary.value?.ratings ?? [], recent.value[0]));
const totals = computed(() => summary.value?.totals);
const stats = computed(() => totals.value && careerStats(totals.value));
const accounts = shallowRef<StudyAccount[]>([]);
const root = ref<HTMLElement>();
const breakdown = ref<InstanceType<typeof CareerBreakdown>>();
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
function rememberMethod(event: Event) {
  if (main) view.value = { ...view.value, methodOpen: (event.target as HTMLDetailsElement).open };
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

const streak = computed(() => {
  if (!summary.value?.totals.dated) return "–";
  const n = summary.value.streaks.current;
  return n > 0 ? tr("{0} 连胜", n) : n < 0 ? tr("{0} 连败", -n) : tr("已中断");
});
const metrics = computed(() => {
  if (!summary.value) return [];
  const { performance: p, totals: { performanceSamples: count } } = summary.value;
  const metric = (label: string, sum: number, games: number) =>
    ({ label, value: ratingLabel(games ? sum / games : null), games });
  return [
    metric(tr("摧毁"), p.kills, count), metric(tr("损失"), p.losses, count),
    metric(tr("占点"), p.objectives, count), metric(tr("补给队友"), p.suppliedAllies, count),
    metric(tr("摧毁分"), p.destructionScore, p.destructionScoreSamples),
    metric(tr("损失分"), p.lossScore, p.lossScoreSamples),
    metric(tr("出兵分"), p.spawnedScore, p.spawnedScoreSamples),
  ];
});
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
        <template v-if="summary?.filter.accountId != null && totals?.total">
          <StudyExport :scope="{ filter: summary.filter, total: totals.total }" :disabled="loading || !!failure" />
          <StudyExport :career="summary" :disabled="loading || !!failure" />
        </template>
      </div>
      <div class="periods" role="group" :aria-label="tr('统计周期')">
        <button v-for="days in periods" :key="days" type="button" :aria-pressed="view.days === days"
          @click="choose({ days })">{{ days ? tr("近 {0} 天", days) : tr("全部时间") }}</button>
      </div>
    </div>

    <p v-if="loading && !summary" class="hint" role="status">{{ tr("正在读取…") }}</p>
    <div v-if="failure" class="row error" role="alert">
      {{ tr("战绩读取失败") }}：{{ errorText(failure) }}
      <button type="button" @click="refresh">{{ tr("重试") }}</button>
    </div>
    <template v-if="summary && totals && stats">
      <div v-if="summary.filter.accountId == null" class="empty">
        <h2>{{ tr("尚未识别本人账号") }}</h2>
        <p>{{ tr("进入一次对局或在比赛记录中导入本机日志，BAX 会从日志识别你的账号。") }}</p>
        <button type="button" @click="openTab('history')">{{ tr("比赛记录") }}</button>
      </div>
      <template v-else>
        <div class="coverage row hint">
          <span>{{ tr("本人参赛 {0} 场，确认排位 {1} 场", summary.coverage.total, totals.total) }}</span>
          <span v-if="summary.filter.from != null && summary.filter.to != null">
            {{ tr("本地日期") }} {{ localDay(summary.filter.from) }} – {{ localDay(summary.filter.to - 1) }}
          </span>
          <span v-if="totals.dated < totals.total">{{ tr("日期未知 {0}", totals.total - totals.dated) }}</span>
        </div>
        <div v-if="!totals.total" class="empty">
          <h2>{{ tr("这段时间没有已确认的排位比赛。") }}</h2>
          <div class="row">
            <button v-if="view.days" type="button" @click="choose({ days: 0 })">{{ tr("全部时间") }}</button>
            <button type="button" @click="openStudyHistory({ ...summary.filter, mode: null })">{{ tr("查看所有模式") }}</button>
          </div>
        </div>
        <template v-else>
          <div class="overview">
            <section class="results">
              <div class="row">
                <h2>{{ tr("排位统计") }}</h2>
                <button class="link" type="button" @click="openStudyHistory(summary.filter)">{{ tr("查看比赛") }}</button>
              </div>
              <div class="record" :class="{ large: totals.total >= 1000 }">
                <strong class="wins">{{ totals.wins }} <small>{{ locale === 'en' ? 'W' : tr("胜") }}</small></strong>
                <strong class="losses">{{ totals.losses }} <small>{{ locale === 'en' ? 'L' : tr("负") }}</small></strong>
                <strong>{{ totals.draws }} <small>{{ locale === 'en' ? 'D' : tr("平") }}</small></strong>
              </div>
              <div class="hint">{{ tr("取消 {0} · 未判定 {1}", totals.cancelled, totals.unknown) }}</div>
              <dl>
                <dt>{{ tr("胜率") }} <span class="hint">({{ tr("已判胜负 {0}", stats.decided) }})</span></dt>
                <dd>{{ stats.winRate }}</dd>
                <dt>{{ tr("净 ELO") }} <span class="hint">({{ totals.rated }}/{{ totals.total }})</span></dt>
                <dd>{{ stats.change }}</dd>
                <dt>{{ tr("ELO 峰值") }}</dt><dd>{{ ratingLabel(totals.peakRating) }}</dd>
                <dt>{{ tr("当前连胜 / 连败") }}</dt><dd>{{ streak }}</dd>
                <dt>{{ tr("最长连胜 / 连败") }}</dt>
                <dd>{{ totals.dated ? summary.streaks.longestWin + " / " + summary.streaks.longestLoss : "–" }}</dd>
              </dl>
            </section>
            <CareerTrend :summary="summary" @daily="breakdown?.showDays()" />
          </div>
          <div v-if="totals.dated" class="snapshots row hint">
            <span>{{ tr("有日期且含 ELO 快照 {0} / {1} 场", range.samples, totals.dated) }}</span>
            <button v-for="point in range.points" :key="point.matchId + point.phase" type="button"
              :title="tr('查看比赛 {0}', point.matchId)" @click="openStudyHistory(summary.filter, point.matchId)">
              {{ localDay(point.at) }} {{ point.phase === "before" ? tr("赛前") : tr("赛后") }}
              <strong>{{ ratingLabel(point.value) }}</strong>
            </button>
            <span v-if="range.missingEnd">{{ tr("最近一场缺少赛后 ELO") }}</span>
          </div>
          <details class="hint method" :open="view.methodOpen" @toggle="rememberMethod">
            <summary>
              {{ tr("统计口径") }}
              <span>{{ tr("本机日志 {0}", totals.total - totals.remoteOnly) }}</span>
              <span>{{ tr("仅远端战报 {0}", totals.remoteOnly) }}</span>
              <span>{{ tr("有战报 {0}", totals.ready) }}</span>
            </summary>
            <p>{{ tr("本机日志与本人参赛的归档战报按对局 ID 合并。") }}
              {{ tr("胜率只计已判胜负的场次。ELO 净变化只计有记录的逐局增减，峰值取已知赛前和赛后分数。") }}
              {{ tr("快照仅展示有日期的首末读数。") }}
              {{ tr("缺少记录时显示 –。时间未知的比赛仅计入全部时间，连胜负和每日统计只看日期已知的比赛。") }}</p>
          </details>
          <CareerBreakdown ref="breakdown" :summary="summary" />
          <section class="performance">
            <div class="row"><h2>{{ tr("场均表现") }}</h2><span v-if="totals.performanceSamples" class="hint">{{ tr("括号内为各项有效场次") }}</span></div>
            <div v-if="totals.performanceSamples" class="metrics">
              <div v-for="metric in metrics" :key="metric.label">
                <div class="hint">{{ metric.label }}</div>
                <strong>{{ metric.value }}</strong> <span class="hint">({{ metric.games }})</span>
              </div>
            </div>
            <p v-else class="hint">{{ tr("暂无个人表现记录。") }}</p>
          </section>
          <section v-if="recent.length || recentFailure" class="recent">
            <h2>{{ tr("最近比赛") }}</h2>
            <div v-if="recentFailure" class="row error" role="alert">
              {{ tr("最近比赛读取失败") }}：{{ errorText(recentFailure) }}
              <button type="button" @click="refresh">{{ tr("重试") }}</button>
            </div>
            <button v-for="r in recent" :key="r.matchId" type="button" class="match" @click="openStudyHistory(summary.filter, r.matchId)">
              <MatchTag :kind="r.outcome" />
              <span>{{ r.map ? mapLabel(r.map) : tr("地图未知") }} <small v-if="!r.hasLocalLog" class="hint">{{ tr("远端") }}</small></span>
              <span class="hint id">ID {{ r.matchId }}</span>
              <span class="hint date">{{ r.at == null ? tr("时间未知") : when.format(r.at) }}</span>
              <span class="delta">ELO {{ ratingLabel(r.ratingDelta, true) }}</span>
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
.tools { gap: .6em 1.2em; }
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
.coverage { margin-top: .7em; gap: .5em 1.6em; }
.empty { padding-block: 2em; }
.empty h2 { margin-bottom: .7em; }
.overview { display: grid; grid-template-columns: 18em minmax(0, 1fr); gap: 1.4em; margin-block: 1em .8em; }
.results { border-right: 1px solid var(--bax-border); padding-right: 1.4em; }
.career :deep(.link) {
  padding: .22em .35em;
  margin-left: auto;
  color: var(--bax-accent-text);
  font-size: .92em;
  background: transparent;
  border-color: transparent;
}
.career :deep(.link:hover) { background: var(--bax-row-hover); border-color: var(--bax-border); }
.record { margin: .38em 0 .12em; display: flex; gap: .85em; flex-wrap: wrap; line-height: 1.25; }
.record strong { font-size: 1.68em; }
.record.large { gap: .48em; }
.record.large strong { font-size: 1.32em; }
.record small { font-size: .62em; font-weight: 500; }
.wins { color: var(--bax-good); }
.losses { color: var(--bax-bad); }
dl { display: grid; grid-template-columns: 1fr auto; align-items: baseline; gap: .28em .5em; margin: .7em 0 0; }
dt { color: var(--bax-soft); }
dd { margin: 0; text-align: right; font-weight: 600; }
.snapshots { margin-top: .85em; gap: .45em 1em; }
.snapshots button { color: var(--bax-soft); padding: .2em .5em; }
.snapshots strong { color: var(--bax-fg); margin-inline-start: .35em; font-size: 1.12em; }
.method { margin-block: .45em .7em; }
summary { cursor: pointer; padding-block: .3em; }
summary span { display: inline-block; margin-inline-start: 1em; }
summary:hover { color: var(--bax-fg); }
.method p { margin: .5em 0; max-width: 75ch; }
.performance, .recent { padding-top: 1.4em; }
.metrics { display: grid; grid-template-columns: repeat(auto-fit, minmax(7.5em, 1fr)); gap: .6em; margin-top: .7em; }
.metrics strong { font-size: 1.07em; }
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
  .overview { grid-template-columns: minmax(0, 1fr); }
  .results { border-right: 0; padding-right: 0; }
  .record { display: inline-flex; margin-right: .8em; }
  .record + .hint { display: inline-block; }
  dl { grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr) auto; }
  dt:nth-child(4n+3) { padding-left: 1em; }
  .match { grid-template-columns: 3.6em minmax(0, 1fr) auto; gap: .2em .5em; }
  .id { grid-area: 2 / 3; text-align: right; }
  .date { grid-area: 2 / 2; }
}
@container career (max-width: 29em) {
  .periods button { padding-inline: .32em; }
  dl { grid-template-columns: 1fr auto; }
  dt:nth-child(4n+3) { padding-left: 0; }
}
</style>
