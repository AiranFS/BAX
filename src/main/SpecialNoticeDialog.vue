<script setup lang="ts">
import { isTauri } from "@tauri-apps/api/core";
import { computed, nextTick, onMounted, onUnmounted, ref, shallowRef, watch } from "vue";
import { displayLabel, locale, tr } from "../i18n/vue";
import { commands, errorText, useAppStatus, type SpecialNotice } from "../shared/engine";

const status = useAppStatus();
const dialog = ref<HTMLDialogElement>();
const shown = shallowRef<SpecialNotice>();
const failure = ref("");
const marking = ref(false);
const letter = computed(() => shown.value?.kind === "release" && shown.value.id === "release-1.0.0");
const linkError = ref(false);
async function openLink(event: MouseEvent) {
  if (!isTauri()) return;
  event.preventDefault();
  linkError.value = false;
  const notice = shown.value;
  try { await commands.openNoticeLink((event.currentTarget as HTMLAnchorElement).href); }
  catch { if (notice === shown.value) linkError.value = true; }
}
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
  linkError.value = false;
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
  <dialog ref="dialog" class="special-notice" :class="{ 'release-letter': letter }" aria-labelledby="special-title" @cancel.prevent="dismiss"
    @pointerdown="pressedBackdrop = onBackdrop($event)" @click.self="backdropClick">
    <template v-if="shown">
      <header>
        <small>{{ tr("BAX 公告") }}</small>
        <button class="notice-close" type="button" :aria-label="tr('关闭公告')" :title="tr('关闭公告')" :disabled="marking" @click="dismiss">×</button>
      </header>
      <h2 id="special-title">{{ shown.kind === 'release' ? displayLabel(shown.title) : tr("新增封禁提醒") }}</h2>
      <article v-if="letter && shown.kind === 'release'" class="letter" tabindex="0">
        <p>{{ displayLabel(shown.text) }}</p>
        <p>{{ tr("谢谢大家陪我把 BAX 做到 1.0。你们反馈的 Bug、提出的建议，让 BAX 一点点变得更好。平时在群里的交流和鼓励，也给了我很大的动力。") }}</p>
        <p>{{ tr("从这个版本起，BAX 将结束高频更新，进入") }}<strong>{{ tr("长期维护阶段") }}</strong>{{ tr("。今后我会优先修复 Bug、适配游戏新版本、提升稳定性，也会继续开发一些重要功能。") }}</p>
        <p>{{ tr("如果 BAX 帮到了你，欢迎在 ") }}<a href="https://github.com/JohnJinHM/BAX" target="_blank" rel="noopener noreferrer" @click="openLink">GitHub</a>{{ tr(" 上给项目点个 ⭐ Star！") }}</p>
        <p>{{ tr("如果你也想参与 BAX 的开发和维护，欢迎加入！修复一个 Bug、改进用着不顺手的地方，或是把新想法做出来，都是对项目的支持。") }}</p>
        <p>{{ tr("再次感谢大家，祝各位游戏愉快！") }}</p>
      </article>
      <p v-else-if="shown.kind === 'release'">{{ displayLabel(shown.text) }}</p>
      <template v-else>
        <p>{{ tr("以下玩家新出现在 BATrace 公开封禁榜。") }}</p>
        <ul>
          <li v-for="[id, name] in shown.players" :key="id"><bdi>{{ name }}</bdi> <code>#{{ id }}</code></li>
        </ul>
        <p class="hint">{{ tr("本机检查时间：{0}", new Date(shown.checkedAt * 1000).toLocaleString(locale)) }}</p>
      </template>
      <p v-if="failure" role="alert">{{ tr("保存公告已读状态失败。") }}</p>
      <p v-if="linkError" role="alert">{{ tr("打开链接失败，请稍后重试。") }}</p>
      <footer>
        <span v-if="letter" class="signature">{{ tr("作者") }}　<a href="https://space.bilibili.com/241071743" target="_blank" rel="noopener noreferrer" @click="openLink">星洛Starfall</a>　·　{{ tr("QQ 群") }}　748706815</span>
        <button class="primary" type="button" autofocus :disabled="marking" @click="dismiss">{{ tr("知道了") }}</button>
      </footer>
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
.special-notice.release-letter { width:min(570px,calc(100vw - 40px)); max-height:calc(100vh - 48px); padding:22px 28px 20px; overflow:hidden; }
.special-notice.release-letter[open] { display:flex;flex-direction:column; }
.special-notice.release-letter header small {font-size:.86rem;letter-spacing:.09em;font-weight:600;}
.special-notice.release-letter h2 { font-size:1.57rem; margin:10px 0 14px; letter-spacing:0; line-height:1.42; }
.special-notice.release-letter h2::before {display:none}
.release-letter .letter { min-height:0; overflow:auto; overscroll-behavior:contain; }
.release-letter .letter p { margin:0 0 .78em; line-height:1.75; text-wrap:pretty; }
.release-letter .letter p:last-child { margin-bottom:0; }
.release-letter .letter strong {font-weight:700; color:var(--bax-fg)}
.release-letter a { color:var(--bax-value,var(--bax-accent));font-weight:600;text-underline-offset:3px; }
.release-letter a:hover { text-decoration-thickness:2px; }
.special-notice.release-letter footer { padding-top:16px; margin-top:18px; align-items:center; justify-content:space-between; gap:10px; border-top:1px solid var(--bax-border); }
.release-letter footer .signature { color:var(--bax-soft); font-size:.93rem; }
.release-letter footer button { min-width:6em; flex-shrink:0; }
@media(max-height:550px){.special-notice.release-letter{padding:15px 24px;max-height:calc(100vh - 24px)}.special-notice.release-letter h2{margin:5px 0 10px;font-size:1.35rem}.special-notice.release-letter footer{margin-top:12px;padding-top:12px}}
</style>
