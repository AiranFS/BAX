<script setup lang="ts">
import { nextTick, onMounted, ref, watch } from "vue";
import { hotkeyText } from "../../i18n/feedback";
import { tr } from "../../i18n/vue";
import { commands, useAppStatus, useSnapshot } from "../../shared/engine";
import { saveSetting, useSetting } from "../../shared/settings";
import { currentTab } from "../navigation";
import GuideLogs from "./GuideLogs.vue";
import { shouldOpenGuide } from "./preferences";

const snapshot = useSnapshot();
const status = useAppStatus();
const onboarding = useSetting(snapshot, "ui.onboarding");
const keys = useSetting(snapshot, "ui.hotkeys");
const overlay = useSetting(snapshot, "ui.overlay");
const dialog = ref<HTMLDialogElement>();
const shown = ref(false);
const saving = ref(false);
const failure = ref(false);

async function open(mode: "auto" | "manual") {
  const initial = snapshot.value;
  if (!initial || !await shouldOpenGuide(initial, mode, () => commands.matchHistory(1))) return;
  if (shown.value || (mode === "auto" && (currentTab.value !== "match" || snapshot.value?.current || snapshot.value?.replay))) return;
  shown.value = true;
  failure.value = false;
  await nextTick();
  dialog.value?.showModal();
}
defineExpose({ open });
onMounted(() => {
  if (snapshot.value) void open("auto");
  else watch(snapshot, () => open("auto"), { once: true });
});

async function dismiss() {
  if (saving.value) return;
  if (!onboarding.value.dismissed && !failure.value) {
    saving.value = true;
    try { await saveSetting(onboarding.value, "ui.onboarding", { dismissed: true }); }
    catch { failure.value = true; return; }
    finally { saving.value = false; }
  }
  dialog.value?.close();
  shown.value = false;
}
</script>

<template>
  <dialog v-if="shown" ref="dialog" aria-labelledby="guide-title" @cancel.prevent="dismiss">
    <header class="row">
      <h2 id="guide-title">BAX · {{ tr("使用引导") }}</h2>
      <button autofocus :disabled="saving" @click="dismiss">{{ tr("跳过") }}</button>
    </header>
    <div class="body">
      <h3>{{ tr("游戏日志") }}</h3>
      <p>{{ tr("确认游戏日志目录后，BAX 会自动跟踪新对局。也可以选择旧日志，导入比赛记录。") }}</p>
      <GuideLogs />
      <h3>{{ tr("快捷键") }}</h3>
      <dl>
        <dt>{{ tr("显示 / 隐藏悬浮窗") }}</dt><dd>{{ keys.toggleOverlay || tr("停用") }}</dd>
        <dt>{{ tr("锁定 / 解锁悬浮窗") }}</dt><dd>{{ keys.toggleLock || tr("停用") }}</dd>
      </dl>
      <p v-for="error in status?.hotkeyErrors" :key="error.action" class="error">{{ hotkeyText(error) }}</p>
      <h3>{{ tr("悬浮窗预览 · 示例数据") }}</h3>
      <div class="preview num" :style="{
        width: overlay.width + 'px', fontSize: overlay.scale + 'em',
        '--opacity': overlay.opacity, '--fade': overlay.fadePosition * 100 + '%', '--edge': overlay.fadeEndOpacity,
      }">
        <span>{{ tr("我方") }} <b>1850</b></span><strong>12:34</strong><span>{{ tr("敌方") }} <b>1820</b></span>
      </div>
    </div>
    <footer class="row">
      <span v-if="failure" class="error" role="alert">{{ tr("保存失败，下次启动时可能再次显示引导。") }}</span>
      <span v-else class="hint">{{ tr("可在「设置」中再次打开使用引导。") }}</span>
      <button class="primary" :disabled="saving" @click="dismiss">{{ tr("完成") }}</button>
    </footer>
  </dialog>
</template>

<style scoped>
dialog {
  width: min(38rem, 90vw); padding: 0; background: var(--bax-surface); color: var(--bax-fg);
  border: 1px solid var(--bax-border); border-radius: var(--bax-radius); box-shadow: 0 12px 48px #0005;
}
dialog[open] { display: grid; grid-template-rows: auto minmax(0, 1fr) auto; max-height: 90vh; }
dialog::backdrop { background: #0008; }
header, footer { padding: 12px 20px; justify-content: space-between; }
header { border-bottom: 1px solid var(--bax-border); }
footer { border-top: 1px solid var(--bax-border); }
footer span { flex: 1; }
.body { padding: 16px 20px; overflow: auto; }
h2, h3:first-child, dl { margin: 0; }
p { margin: 6px 0; }
dl { display: grid; grid-template-columns: 1fr auto; gap: 4px 16px; }
dd { margin: 0; font-family: var(--bax-mono); }
.preview {
  display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 8px;
  max-width: 100%; padding: 10px 14px; box-sizing: border-box; border: var(--bax-overlay-border);
  background: linear-gradient(to right, rgb(var(--bax-bg-rgb) / calc(var(--opacity) * var(--edge))), rgb(var(--bax-bg-rgb) / var(--opacity)) var(--fade));
}
.preview b, .preview strong { color: var(--bax-overlay-value); }
.preview strong { font-size: 1.2em; }
</style>
