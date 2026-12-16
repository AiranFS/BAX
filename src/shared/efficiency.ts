import { shallowRef } from "vue";
import type { Snapshot } from "./bindings/Snapshot";

/** 每个 WebView 各有一份。只有主窗口登记可见性，悬浮窗始终实时。 */
export function createSnapshotFeed() {
  const snapshot = shallowRef<Snapshot | null>(null);
  const lightweight = shallowRef(false);
  const paused = shallowRef(false);
  let latest: Snapshot | null = null;
  let main: Document | null = null;

  function refresh() {
    const setting = latest?.ui["ui.efficiency"];
    lightweight.value = !!main && !!setting && typeof setting === "object"
      && !Array.isArray(setting) && setting.enabled === true;
    paused.value = lightweight.value && !!main?.hidden;
    const shown = snapshot.value;
    // 首帧与新提醒直达；后台只保留一份最新快照，恢复无需再发 IPC。
    if (!paused.value || !shown || (latest?.alert?.seq ?? 0) > (shown.alert?.seq ?? 0)) {
      snapshot.value = latest;
    }
  }

  function accept(next: Snapshot) {
    // 主动读取可能晚于事件返回；和缓冲区比较，避免恢复时倒退。
    if (latest && next.revision < latest.revision) return;
    latest = next;
    refresh();
  }

  function stop() {
    main?.removeEventListener("visibilitychange", refresh);
    main = null;
    refresh();
  }

  function watchMain(page: Document) {
    if (page === main) return;
    main?.removeEventListener("visibilitychange", refresh);
    main = page;
    main.addEventListener("visibilitychange", refresh);
    refresh();
  }
  return { snapshot, lightweight, paused, accept, watchMain, stop };
}

export const snapshotFeed = createSnapshotFeed();
