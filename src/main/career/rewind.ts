import { computed, ref, shallowRef, watch, type Ref } from "vue";
import type { commands } from "../../shared/engine";
import type { CareerSummary } from "../../shared/bindings/CareerSummary";
import { eloSeries } from "./performance";

/** 拖动只更新分析区。保留完整区间，供虚线、走势图和导出使用。 */
export function useRewind(summary: Ref<CareerSummary | null>, read: typeof commands.careerSummary) {
  const cursor = ref<number | null>(null);
  const points = computed(() => eloSeries(summary.value?.ratings ?? []));
  const point = computed(() => cursor.value == null || cursor.value >= points.value.length - 1
    ? null : points.value[cursor.value] ?? null);
  const past = shallowRef<CareerSummary | null>(null);
  const failed = ref(false);
  const loading = ref(false);
  let running: Promise<CareerSummary> | undefined;
  // 同一范围的归档刷新可能插入更早的比赛，按比赛和赛前/赛后定位，避免沿用旧下标。
  watch(summary, (current, previous) => {
    if (cursor.value == null) return;
    const a = previous?.filter, b = current?.filter;
    if (!previous || !a || !b || a.accountId !== b.accountId || a.from !== b.from || a.to !== b.to) {
      cursor.value = null;
      return;
    }
    const old = eloSeries(previous.ratings)[cursor.value];
    const index = points.value.findIndex(p => p.matchId === old?.matchId && p.phase === old.phase);
    cursor.value = index >= 0 && index < points.value.length - 1 ? index : null;
  }, { flush: "sync" });
  watch([summary, point], async ([current, stop], _, cleanup) => {
    failed.value = false;
    loading.value = !!stop;
    if (!stop || !current) {
      past.value = null;
      return;
    }
    let valid = true;
    cleanup(() => { valid = false; });
    // 排队时只保留最新位置，避免拖过上百个点就发起上百次并行查询。
    if (running) await running.catch(() => {});
    if (!valid) return;
    try {
      const filter = { ...current.filter, to: stop.at + (stop.phase === "after" ? 1 : 0) };
      const result = await (running = read(filter));
      if (valid) {
        if (result.filter.accountId !== filter.accountId) throw Error("account changed");
        past.value = result;
      }
    } catch {
      if (valid) {
        past.value = null;
        failed.value = true;
      }
    } finally {
      running = undefined;
      if (valid) loading.value = false;
    }
  });
  return { cursor, points, point, past, loading, failed };
}
