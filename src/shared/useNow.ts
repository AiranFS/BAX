import { ref, watch, type Ref } from "vue";
import { snapshotFeed } from "./efficiency";

/** 每隔一段时间更新的当前时间（UTC 毫秒）；轻量模式下主窗口恢复时立即校时。 */
export function useNow(intervalMs = 500): Ref<number> {
  const now = ref(Date.now());
  watch(snapshotFeed.paused, (paused, _, onCleanup) => {
    if (paused) return;
    now.value = Date.now();
    const timer = window.setInterval(() => { now.value = Date.now(); }, intervalMs);
    onCleanup(() => window.clearInterval(timer));
  }, { immediate: true, flush: "sync" });
  return now;
}
