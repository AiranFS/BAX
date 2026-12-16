import { shallowRef } from "vue";
import type { commands } from "../../shared/engine";
import type { CareerSummary } from "../../shared/bindings/CareerSummary";
import type { StudyFilter } from "../../shared/bindings/StudyFilter";
import type { StudyRow } from "../../shared/bindings/StudyRow";

export function useCareer(api: Pick<typeof commands, "careerSummary" | "studyPage">) {
  const summary = shallowRef<CareerSummary | null>(null);
  const recent = shallowRef<StudyRow[]>([]);
  const loading = shallowRef(false);
  const failure = shallowRef<unknown>(null);
  const recentFailure = shallowRef<unknown>(null);
  let sequence = 0;

  async function load(filter: Partial<StudyFilter>) {
    const ticket = ++sequence;
    loading.value = true;
    failure.value = null;
    recentFailure.value = null;
    const previous = summary.value?.filter;
    // 全部时间在请求里省略边界，IPC 返回的完整筛选则用 null。
    if (!previous || previous.accountId !== filter.accountId
      || previous.from !== (filter.from ?? null) || previous.to !== (filter.to ?? null)) {
      summary.value = null;
      recent.value = [];
    }
    try {
      const result = await api.careerSummary(filter);
      if (ticket !== sequence) return;
      // 默认本人由引擎决定。近期记录也使用本次汇总的确定账号，避免换号时串页。
      let rows: StudyRow[] = [];
      if (result.filter.accountId != null && result.totals.total) {
        try {
          rows = (await api.studyPage(result.filter, 10)).rows;
        } catch (error) {
          if (ticket === sequence) recentFailure.value = error;
        }
      }
      if (ticket !== sequence) return;
      summary.value = result;
      recent.value = rows;
    } catch (error) {
      if (ticket === sequence) failure.value = error;
    } finally {
      if (ticket === sequence) loading.value = false;
    }
  }
  return { summary, recent, loading, failure, recentFailure, load };
}
