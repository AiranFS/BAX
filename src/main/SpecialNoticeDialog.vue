<script setup lang="ts">
import { nextTick, onMounted, onUnmounted, ref, shallowRef, watch } from "vue";
import { displayLabel, locale, tr } from "../i18n/vue";
import { commands, errorText, useAppStatus, type SpecialNotice } from "../shared/engine";

const status = useAppStatus();
const dialog = ref<HTMLDialogElement>();
const shown = shallowRef<SpecialNotice>();
const failure = ref("");
const marking = ref(false);
let marked = "";
async function mark() {
  const id = shown.value?.id;
  if (!id || marking.value || marked === id) return;
  marking.value = true;
  try { await commands.noticePresented(id); marked = id; failure.value = ""; }
  catch (e) { failure.value = errorText(e); }
  finally { marking.value = false; }
}
async function present() {
  const next = status.value?.notice;
  if (!next || next.id === marked || shown.value || document.hidden || !dialog.value) return;
  shown.value = next;
  failure.value = "";
  await nextTick();
  if (!dialog.value || document.hidden || status.value?.notice?.id !== next.id) { shown.value = undefined; return; }
  dialog.value.showModal();
  void mark();
}
async function dismiss() {
  if (marking.value) return;
  if (failure.value) await mark();
  dialog.value?.close();
  shown.value = undefined;
  if (!failure.value) void present();
}
let pressedBackdrop = false;
function onBackdrop(event: MouseEvent) {
  if (event.target !== dialog.value || !dialog.value) return false;
  const { left, right, top, bottom } = dialog.value.getBoundingClientRect();
  return event.clientX < left || event.clientX >= right || event.clientY < top || event.clientY >= bottom;
}
function backdropClick(event: MouseEvent) {
  if (pressedBackdrop && onBackdrop(event)) void dismiss();
  pressedBackdrop = false;
}
watch(() => status.value?.notice, present);
onMounted(() => { void present(); document.addEventListener("visibilitychange", present); });
onUnmounted(() => document.removeEventListener("visibilitychange", present));
</script>

<template>
  <dialog ref="dialog" class="special-notice" aria-labelledby="special-title" @cancel.prevent="dismiss"
    @pointerdown="pressedBackdrop = onBackdrop($event)" @click.self="backdropClick">
    <template v-if="shown">
      <header>
        <small>{{ tr("BAX 公告") }}</small>
        <button class="notice-close" type="button" :aria-label="tr('关闭公告')" :title="tr('关闭公告')" :disabled="marking" @click="dismiss">×</button>
      </header>
      <h2 id="special-title">{{ shown.kind === 'release' ? displayLabel(shown.title) : tr("新增封禁提醒") }}</h2>
      <p v-if="shown.kind === 'release'">{{ displayLabel(shown.text) }}</p>
      <template v-else>
        <p>{{ tr("以下玩家新出现在 BATrace 公开封禁榜。") }}</p>
        <ul>
          <li v-for="[id, name] in shown.players" :key="id"><bdi>{{ name }}</bdi> <code>#{{ id }}</code></li>
        </ul>
        <p class="hint">{{ tr("本机检查时间：{0}", new Date(shown.checkedAt * 1000).toLocaleString(locale)) }}</p>
      </template>
      <p v-if="failure" role="alert">{{ tr("保存公告已读状态失败。") }}</p>
      <footer><button class="primary" type="button" autofocus :disabled="marking" @click="dismiss">{{ tr("知道了") }}</button></footer>
    </template>
  </dialog>
</template>

<style scoped>
.special-notice { box-sizing:border-box; width:min(29rem, calc(100vw - 32px)); max-height:80vh; overflow:auto; padding:22px; background:var(--bax-surface); color:var(--bax-fg); border:1px solid var(--bax-border); border-top:3px solid var(--bax-accent); border-radius:var(--bax-radius-sm); box-shadow:0 12px 48px #0005; }
dialog::backdrop { background:#0007; }
header { display:flex; align-items:center; justify-content:space-between; }
.notice-close { display:grid; place-items:center; width:1.5em; height:1.5em; margin:-8px -8px -8px 0; padding:0; border:0; background:transparent; color:var(--bax-muted); font-size:calc(22px * var(--bax-font-scale)); line-height:1; }
.notice-close:hover { background:var(--bax-surface-2); color:var(--bax-fg); }
small, code, .hint { color:var(--bax-muted); }
h2 { margin:8px 0; }
p, ul { line-height:1.55; overflow-wrap:anywhere; }
ul { max-height:32vh; overflow:auto; padding-inline-start:1.35em; }
footer { display:flex; justify-content:flex-end; margin-top:18px; }
</style>
