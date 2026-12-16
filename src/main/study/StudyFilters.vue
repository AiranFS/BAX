<script setup lang="ts">
import { computed, ref, shallowRef, watch } from "vue";
import { tr } from "../../i18n/vue";
import { mapLabel } from "../../shared/format";
import { commands, errorText } from "../../shared/engine";
import type { StudyFilter } from "../../shared/bindings/StudyFilter";
import type { StudyFacets } from "../../shared/bindings/StudyFacets";
import { activeFilters, dayBoundary, emptyFilter, localDay, rangeDays } from "./filters";
import { specLabel, studyLabels } from "./labels";

const props = defineProps<{ filter: Partial<StudyFilter>; facets?: StudyFacets }>();
const emit = defineEmits<{ apply: [filter: Partial<StudyFilter>] }>();
const dialog = ref<HTMLDialogElement>();
const draft = ref<Partial<StudyFilter>>({});
const facets = shallowRef<StudyFacets>();
const failure = ref("");
const account = computed({
  get: () => draft.value.accountId ?? (draft.value.personal ? "self" : "all"),
  set(value: number | string) {
    draft.value.personal = value !== "all";
    draft.value.accountId = typeof value === "number" ? value : null;
  },
});

// 不同账号的地图、标签等选项各自独立。仅在切换范围后预取选项，保持当前列表不变。
watch(account, async (_, __, cleanup) => {
  if (!dialog.value?.open) return;
  let current = true;
  cleanup(() => { current = false; });
  failure.value = "";
  const { personal, accountId } = draft.value;
  if (props.facets && !!props.filter.personal === !!personal && props.filter.accountId == accountId) {
    facets.value = props.facets;
    return;
  }
  try {
    const next = await commands.studyPage({ personal, accountId }, 0, 0);
    if (current) facets.value = next.facets;
  } catch (e) {
    if (current) failure.value = errorText(e);
  }
});

function options<T extends string | number | number[]>(values: T[] = [], chosen?: T | null) {
  return chosen != null && !values.some(v => String(v) === String(chosen)) ? [chosen, ...values] : values;
}
const specs = computed(() => options([...new Set(facets.value?.specs.flat())], draft.value.spec));
const pairs = computed(() => options(facets.value?.specs, draft.value.specs));
const from = computed({
  get: () => draft.value.from == null ? "" : localDay(draft.value.from),
  set: (day: string) => { draft.value.from = dayBoundary(day); },
});
const to = computed({
  get: () => draft.value.to == null ? "" : localDay(draft.value.to - 1),
  set: (day: string) => { draft.value.to = dayBoundary(day, true); },
});
function recent(days: number) {
  Object.assign(draft.value, { day: null, from: null, to: null }, rangeDays(days));
}
function show() {
  failure.value = "";
  draft.value = { ...emptyFilter(), ...activeFilters(props.filter) };
  facets.value = props.facets;
  dialog.value?.showModal();
}
function apply() {
  emit("apply", activeFilters(draft.value));
  dialog.value?.close();
}
defineExpose({ show });
</script>

<template>
  <dialog ref="dialog" :aria-label="tr('筛选比赛')">
    <form @submit.prevent="apply">
      <header class="row">
        <strong>{{ tr("筛选比赛") }}</strong>
        <span class="hint">{{ tr("胜负、阵营、专精和同场关系均按本人视角。") }}</span>
      </header>
      <div class="scroll">
        <section>
          <div class="row">
            <h3>{{ tr("范围与日期") }}</h3>
            <button v-for="days in [7, 30, 90]" :key="days" type="button" @click="recent(days)">{{ tr("近 {0} 天", days) }}</button>
            <button type="button" @click="recent(0)">{{ tr("全部时间") }}</button>
          </div>
          <div class="grid">
            <label class="wide">{{ tr("统计范围") }}
              <select v-model="account" name="account">
                <option value="all">{{ tr("全部日志与本人远端战报") }}</option>
                <option value="self">{{ tr("本人参赛（默认账号）") }}</option>
                <option v-for="a in facets?.accounts" :key="a.id" :value="a.id">{{ a.name ? a.name + " · " : "" }}ID {{ a.id }}</option>
              </select>
            </label>
            <label>{{ tr("开始日期") }}<input v-model="from" name="from" type="date" :max="to" /></label>
            <label>{{ tr("结束日期") }}<input v-model="to" name="to" type="date" :min="from" /></label>
            <label v-if="draft.day">{{ tr("下钻日期") }}<input v-model="draft.day" name="day" type="date" /></label>
            <label class="wide">{{ tr("查询对局") }}
              <input v-model="draft.query" type="search" :placeholder="tr('地图、玩家名、玩家或对局 ID')" />
            </label>
            <label>{{ tr("模式") }}
              <select v-model="draft.mode" name="mode"><option :value="null">{{ tr("不限") }}</option>
                <option v-for="(name, key) in studyLabels.mode" :key="key" :value="key">{{ tr(name) }}</option>
              </select>
            </label>
            <label>{{ tr("对局结果") }}
              <select v-model="draft.outcome" name="outcome"><option :value="null">{{ tr("不限") }}</option>
                <option v-for="(name, key) in studyLabels.outcome" :key="key" :value="key">{{ tr(name) }}</option>
              </select>
            </label>
          </div>
        </section>
        <section>
          <h3>{{ tr("战场与编队") }}</h3>
          <div class="grid">
            <label>{{ tr("地图") }}
              <select v-model="draft.map" name="map"><option :value="null">{{ tr("不限") }}</option>
                <option v-for="map in options(facets?.maps, draft.map)" :key="map" :value="map">{{ mapLabel(map) }}</option>
              </select>
            </label>
            <label>{{ tr("游戏版本") }}
              <select v-model="draft.version" name="version"><option :value="null">{{ tr("不限") }}</option>
                <option v-for="v in options(facets?.versions, draft.version)" :key="v" :value="v">{{ v }}</option>
              </select>
            </label>
            <label>{{ tr("阵营") }}
              <select v-model="draft.faction" name="faction"><option :value="null">{{ tr("不限") }}</option>
                <option v-for="(name, key) in studyLabels.faction" :key="key" :value="key">{{ tr(name) }}</option>
              </select>
            </label>
            <label>{{ tr("含专精") }}
              <select v-model="draft.spec" name="spec"><option :value="null">{{ tr("不限") }}</option>
                <option v-for="id in specs" :key="id" :value="id">{{ specLabel([id]) }}</option>
              </select>
            </label>
            <label class="wide">{{ tr("专精组合") }}
              <select v-model="draft.specs" name="specs"><option :value="null">{{ tr("不限") }}</option>
                <option v-for="ids in pairs" :key="ids.join()" :value="ids">{{ specLabel(ids) }}</option>
              </select>
            </label>
            <label>{{ tr("组队方式") }}
              <select v-model="draft.queue" name="queue"><option :value="null">{{ tr("不限") }}</option>
                <option v-for="(name, key) in studyLabels.queue" :key="key" :value="key">{{ tr(name) }}</option>
              </select>
            </label>
            <label>{{ tr("队友 ID") }}<input v-model.number="draft.teammateId" name="teammateId" type="number" min="1" :max="Number.MAX_SAFE_INTEGER" :placeholder="tr('不限')" /></label>
            <label>{{ tr("同场玩家 ID") }}<input v-model.number="draft.player" name="player" type="number" min="1" :max="Number.MAX_SAFE_INTEGER" :placeholder="tr('不限')" /></label>
            <label>{{ tr("与本人关系") }}
              <select v-model="draft.relation" name="relation"><option :value="null">{{ tr("不限") }}</option>
                <option v-for="(name, key) in studyLabels.relation" :key="key" :value="key">{{ tr(name) }}</option>
              </select>
            </label>
            <label>{{ tr("战报") }}
              <select v-model="draft.report" name="report"><option :value="null">{{ tr("不限") }}</option>
                <option v-for="(name, key) in studyLabels.report" :key="key" :value="key">{{ tr(name) }}</option>
              </select>
            </label>
            <label>{{ tr("本机回放") }}
              <select v-model="draft.hasReplay" name="hasReplay"><option :value="null">{{ tr("不限") }}</option>
                <option :value="true">{{ tr("有回放") }}</option><option :value="false">{{ tr("无回放") }}</option>
              </select>
            </label>
          </div>
        </section>
        <section>
          <h3>{{ tr("收藏与备注") }}</h3>
          <div class="grid">
            <label>{{ tr("收藏状态") }}
              <select v-model="draft.favorite" name="favorite"><option :value="null">{{ tr("不限") }}</option>
                <option :value="true">{{ tr("已收藏") }}</option><option :value="false">{{ tr("未收藏") }}</option>
              </select>
            </label>
            <label>{{ tr("标签") }}
              <select v-model="draft.tag" name="tag"><option :value="null">{{ tr("不限") }}</option>
                <option v-for="tag in options(facets?.tags, draft.tag)" :key="tag" :value="tag">{{ tag }}</option>
              </select>
            </label>
            <label>{{ tr("备注状态") }}
              <select v-model="draft.hasNote" name="hasNote"><option :value="null">{{ tr("不限") }}</option>
                <option :value="true">{{ tr("有备注") }}</option><option :value="false">{{ tr("无备注") }}</option>
              </select>
            </label>
            <label>{{ tr("备注含有") }}<input v-model="draft.note" name="note" type="search" :placeholder="tr('关键词')" /></label>
          </div>
        </section>
      </div>
      <footer class="row">
        <button type="button" @click="draft = emptyFilter()">{{ tr("重置筛选") }}</button>
        <span v-if="failure" class="error" role="alert">{{ failure }}</span>
        <button type="button" @click="dialog?.close()">{{ tr("取消修改") }}</button>
        <button class="primary">{{ tr("应用筛选") }}</button>
      </footer>
    </form>
  </dialog>
</template>

<style scoped>
dialog {
  width: min(64em, 94vw); padding: 0; max-height: 94vh;
  border: 1px solid var(--bax-border); border-radius: var(--bax-radius);
  background: var(--bax-surface); color: var(--bax-fg);
}
dialog::backdrop { background: #080c12bf; }
form { display: flex; flex-direction: column; max-height: 92vh; }
header, footer { padding: .8em 1.25em; }
header { border-bottom: 1px solid var(--bax-border); }
footer { border-top: 1px solid var(--bax-border); }
footer button:first-child, h3 { margin: 0 auto 0 0; }
.scroll { scroll-padding-block: .75em; overflow-y: auto; overscroll-behavior: contain; padding: 0 1.25em 1em; }
section { margin-top: .8em; }
section + section { border-top: 1px solid var(--bax-divider); padding-top: .8em; }
section button { font-size: .9em; padding: .18em .6em; }
h3 { color: var(--bax-fg); }
.grid { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: .55em .85em; margin-top: .5em; }
label { display: grid; gap: .15em; min-width: 0; color: var(--bax-muted); font-size: calc(12px * var(--bax-font-scale)); }
.wide { grid-column: span 2; }
select, input {
  width: 100%; min-width: 0; padding: .25em .45em; height: 2.25em;
  font-size: calc(14px * var(--bax-font-scale)); color: var(--bax-fg);
  background-color: var(--bax-surface-2); border: 1px solid var(--bax-border); border-radius: var(--bax-radius-sm);
}
input::placeholder { color: var(--bax-muted); }
select:focus-visible, input:focus-visible { outline: 2px solid var(--bax-accent); outline-offset: 1px; }
@container workspace (max-width: 44em) {
  .grid { grid-template-columns: repeat(2, minmax(0, 1fr)); }
}
</style>
