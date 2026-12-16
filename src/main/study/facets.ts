import { shallowRef, watch, type Ref } from "vue";
import type { commands } from "../../shared/engine";
import type { StudyFacets } from "../../shared/bindings/StudyFacets";

// 列表第一页可能晚于筛选框到达。弹窗只复用同范围的选项，切换账号立即丢弃旧请求。
export function useStudyFacets(
  visible: Ref<boolean>, account: Ref<number | string>,
  pageScope: () => number | string, source: () => StudyFacets | undefined,
  api: Pick<typeof commands, "studyPage">,
) {
  const facets = shallowRef<StudyFacets>();
  const failure = shallowRef<unknown>(null);
  const loading = shallowRef(false);
  watch([visible, account, pageScope, source], async ([open, id, scope, initial], _, cleanup) => {
    facets.value = open && id === scope ? initial : undefined;
    loading.value = open && !facets.value;
    failure.value = null;
    if (!loading.value) return;
    let current = true;
    cleanup(() => { current = false; });
    try {
      const query = { personal: id !== "all", accountId: typeof id === "number" ? id : null };
      const next = await api.studyPage(query, 0, 0);
      if (current) facets.value = next.facets;
    } catch (error) {
      if (current) failure.value = error;
    } finally {
      if (current) loading.value = false;
    }
  }, { immediate: true });
  return { facets, failure, loading };
}
