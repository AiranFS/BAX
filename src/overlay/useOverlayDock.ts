import { computed, onMounted, onUnmounted, ref, shallowRef, watch, type Ref } from "vue";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { commands } from "../shared/engine";
import type { DockStage, GameViewport, OverlayDock } from "../shared/overlay-layout";

/** Geometry only. A focus change (e.g. to settings) should not move the overlay. */
export function useOverlayDock(stage: Readonly<Ref<DockStage | null>>, reset: () => void) {
  const viewport = shallowRef<GameViewport | null>(null);
  const dpr = ref(window.devicePixelRatio || 1);
  const dock = computed<OverlayDock | null>(() => stage.value && viewport.value
    ? { stage: stage.value, viewport: viewport.value } : null);
  watch(() => !!stage.value, (active, _, cleanup) => {
    if (!active) { viewport.value = null; return; }
    let stopped = false;
    let timer: number;
    const refresh = async () => {
      const view = await commands.getOverlayViewport().catch(() => null);
      if (stopped) return;
      const old = viewport.value;
      // A previous game's bounds are stale once we leave the game for the desktop.
      if (!view && stage.value === "menu") viewport.value = null;
      if (view && (view.x !== old?.x || view.y !== old.y || view.width !== old.width || view.height !== old.height)) {
        viewport.value = view;
      }
      dpr.value = window.devicePixelRatio || 1;
      timer = window.setTimeout(refresh, 1000);
    };
    void refresh();
    cleanup(() => { stopped = true; clearTimeout(timer); });
  }, { immediate: true });

  const resize = () => { dpr.value = window.devicePixelRatio || 1; };
  let stop: Promise<() => void> | undefined;
  onMounted(() => {
    window.addEventListener("resize", resize);
    stop = getCurrentWebviewWindow().listen("bax://overlay-docks-reset", reset);
  });
  onUnmounted(() => {
    window.removeEventListener("resize", resize);
    void stop?.then(fn => fn());
  });
  return { dock, dpr };
}
