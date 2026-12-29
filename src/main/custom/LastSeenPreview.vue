<script setup lang="ts">
import { invoke } from "@tauri-apps/api/core";
import { computed, onUnmounted, ref, shallowRef, watch } from "vue";
import { errorText } from "../../shared/engine";
import { MAX_EXCLUSIONS, dragRect, sample, validPreview, validRect, type Point, type PreviewFrame, type Rect, type RGB } from "./lastseen-model";

const props = defineProps<{
  text: (zh: string, en: string) => string;
  slotName: (index: number) => string;
  busy: boolean;
  running: boolean;
}>();
const rects = defineModel<Rect[]>("rects", { required: true });
const emit = defineEmits<{ pick: [index: number, color: RGB] }>();
const canvas = ref<HTMLCanvasElement>();
const frame = shallowRef<PreviewFrame>();
const waiting = ref(false);
const error = ref("");
const picked = ref("");
const mode = ref(-1);
const marks = ref(true);
const drag = ref<{ id: number; start: Point; end: Point }>();
const selection = computed(() => drag.value && dragRect(drag.value.start, drag.value.end));
const locked = computed(() => props.busy || waiting.value);
let generation = 0;

function invalidate() {
  generation++;
  frame.value = undefined;
  drag.value = undefined;
  picked.value = error.value = "";
  if (canvas.value) canvas.value.width = 0;
}
onUnmounted(invalidate);
watch(() => props.running, running => { if (!running) invalidate(); });
watch([locked, mode, rects], () => { drag.value = undefined; picked.value = ""; });

async function preview() {
  if (locked.value || !props.running) return;
  invalidate();
  const id = generation;
  waiting.value = true;
  try {
    const next = await invoke<PreviewFrame>("lastseen_control", { action: "preview" });
    if (generation !== id) return;
    const invalid = props.text("预览帧格式错误，请重试。", "Invalid preview frame. Try again.");
    if (!validPreview(next)) throw new Error(invalid);
    const image = new Image();
    image.src = next.image;
    await image.decode();
    if (generation !== id || !canvas.value) return;
    if (image.naturalWidth !== next.width || image.naturalHeight !== next.height) throw new Error(invalid);
    const target = canvas.value;
    target.width = next.width;
    target.height = next.height;
    const ctx = target.getContext("2d", { willReadFrequently: true });
    if (!ctx) throw new Error(props.text("画布初始化失败", "Canvas unavailable"));
    ctx.drawImage(image, 0, 0);
    frame.value = next;
  } catch (cause) {
    if (generation === id) error.value = errorText(cause);
  } finally {
    waiting.value = false;
  }
}

const layers = computed(() => {
  const f = frame.value;
  if (!f) return [];
  return [
    { label: props.text("检测", "Detection"), color: "#46ff95", boxes: f.detections },
    { label: props.text("小地图", "Minimap"), color: "#5ce4ff", boxes: f.minimap ? [f.minimap] : [] },
    { label: props.text("自动 BAX", "Auto BAX"), color: "#ff84e6", boxes: f.bax ? [f.bax] : [] },
    { label: props.text("内建 HUD", "Built-in HUD"), color: "#ffac44", boxes: f.hud },
    { label: props.text("采集时用户框", "User zones at capture"), color: "#fff", boxes: f.exclusions, dash: "4 4" },
    { label: props.text("用户草稿", "Draft zones"), color: "#ff5266", boxes: rects.value.filter(validRect) },
  ];
});
function position(e: PointerEvent) {
  const b = canvas.value!.getBoundingClientRect();
  const clamp = (v: number) => Math.min(1, Math.max(0, v));
  return { x: clamp((e.clientX - b.left) / b.width), y: clamp((e.clientY - b.top) / b.height) };
}
function start(e: PointerEvent) {
  if (locked.value || !frame.value || drag.value || !e.isPrimary || e.button !== 0) return;
  error.value = picked.value = "";
  const point = position(e);
  if (mode.value >= 0) {
    try {
      const ctx = canvas.value!.getContext("2d")!;
      const rgb = sample(ctx, frame.value.width, frame.value.height, point);
      emit("pick", mode.value, rgb);
      picked.value = props.slotName(mode.value) + " · RGB " + rgb.join(", ");
    } catch (cause) { error.value = errorText(cause); }
    return;
  }
  if (rects.value.length >= MAX_EXCLUSIONS) {
    error.value = props.text("最多 16 个用户框。", "Maximum 16 user zones.");
    return;
  }
  canvas.value!.setPointerCapture(e.pointerId);
  drag.value = { id: e.pointerId, start: point, end: point };
}
function finish(e: PointerEvent) {
  if (drag.value?.id !== e.pointerId) return;
  const box = dragRect(drag.value.start, position(e));
  drag.value = undefined;
  if (locked.value || rects.value.length >= MAX_EXCLUSIONS) return;
  if (validRect(box)) rects.value = [...rects.value, box];
  else error.value = props.text("请拖出有宽度和高度的区域。", "Drag a zone with positive width and height.");
}
function adjust(i: number, j: number, event: Event) {
  const copy = [...rects.value[i]] as Rect;
  copy[j] = (event.target as HTMLInputElement).valueAsNumber;
  rects.value = rects.value.map((r, index) => index === i ? copy : r);
}
</script>

<template>
  <section class="preview">
    <div class="row">
      <h3>{{ text("单帧预览与校色", "Frame preview and color sampling") }}</h3>
      <button type="button" :disabled="locked || !running" @click="preview">{{ text("获取预览", "Get preview") }}</button>
      <span v-if="frame" class="hint">#{{ frame.frame }} · {{ frame.width }} × {{ frame.height }}</span>
    </div>
    <p role="status" :class="waiting ? 'ok' : 'hint'">
      {{ !running ? text("对局中启用最后目击后可预览。", "Enable Last seen during a match to preview.")
        : waiting ? text("等待画面，请自行切回游戏（最多 15 秒）…", "Switch back to the game now. Waiting up to 15 seconds…")
        : text("请求预览后请在 15 秒内自行切回游戏。预览使用已生效的设置。", "Switch back to the game within 15 seconds of requesting a preview. The frame uses applied settings.") }}
    </p>
    <div v-if="frame" class="row">
      <label>{{ text("操作", "Action") }}
        <select v-model="mode">
          <option :value="-1">{{ text("拖动框选排除区", "Drag to exclude") }}</option>
          <option v-for="n in 11" :key="n" :value="n-1">{{ text("原帧取色", "Sample RGB") }} · {{ slotName(n-1) }}</option>
        </select>
      </label>
      <label><input v-model="marks" type="checkbox" />{{ text("显示标注", "Show annotations") }}</label>
      <span class="hint">{{ text("点选取色槽后点击原图，以 3×3 中值覆盖草稿。", "Choose a slot and click the frame to apply its 3×3 median to the draft.") }}</span>
    </div>
    <div v-show="frame" class="stage">
      <canvas ref="canvas" @pointerdown="start" @pointermove="drag?.id === $event.pointerId && (drag.end = position($event))"
        @pointerup="finish" @lostpointercapture="drag = undefined" @pointercancel="drag = undefined" />
      <svg viewBox="0 0 1 1" preserveAspectRatio="none" aria-hidden="true">
        <g v-show="marks">
          <g v-for="layer in layers" :key="layer.label" :stroke="layer.color" :stroke-dasharray="layer.dash">
            <rect v-for="(r, i) in layer.boxes" :key="i" :x="r[0]" :y="r[1]" :width="r[2]-r[0]" :height="r[3]-r[1]" />
          </g>
        </g>
        <rect v-if="selection" :x="selection[0]" :y="selection[1]" :width="selection[2]-selection[0]" :height="selection[3]-selection[1]" stroke="white" fill="#fff3" />
      </svg>
    </div>
    <div v-if="marks && frame" class="row hint legend">
      <span v-for="layer in layers" :key="layer.label"><i :style="{ borderColor: layer.color, borderStyle: layer.dash ? 'dashed' : 'solid' }" />{{ layer.label }} · {{ layer.boxes.length }}</span>
    </div>
    <p v-if="error" role="alert" class="error">{{ error }}</p>
    <p v-if="picked" role="status" class="ok">{{ picked }}</p>
    <div class="row">
      <h3>{{ text("用户排除区", "User exclusions") }} · {{ rects.length }} / {{ MAX_EXCLUSIONS }}</h3>
      <button type="button" :disabled="!rects.length" @click="rects = []">{{ text("清空用户框", "Clear user zones") }}</button>
    </div>
    <p class="hint">{{ text("左上角为原点，坐标范围 0–1。自动 BAX 与内建 HUD 独立生效。", "Coordinates run from 0 to 1 from the top left. Auto BAX and built-in HUD zones apply separately.") }}</p>
    <div v-for="(r, i) in rects" :key="i" class="zone">
      <span>#{{ i+1 }}</span>
      <label v-for="(axis, j) in ['x1','y1','x2','y2']" :key="axis">{{ axis }}
        <input type="number" required min="0" max="1" step="any" :value="Number.isFinite(r[j]) ? r[j] : ''" :aria-invalid="!validRect(r)" @input="adjust(i,j,$event)" />
      </label>
      <button type="button" @click="rects = rects.filter((_, k) => k !== i)">{{ text("删除", "Delete") }}</button>
      <span v-if="!validRect(r)" role="alert" class="error">0 ≤ x1 &lt; x2 ≤ 1 · 0 ≤ y1 &lt; y2 ≤ 1</span>
    </div>
  </section>
</template>

<style scoped>
.preview { margin-top: 1rem; padding-top: 1rem; border-top: 1px solid var(--bax-border); }
h3 { margin: .5rem 0; }
.stage { position: relative; margin-top: .7rem; }
canvas { display: block; width: 100%; cursor: crosshair; touch-action: none; }
svg { position: absolute; inset: 0; width: 100%; height: 100%; pointer-events: none; fill: none; }
rect { vector-effect: non-scaling-stroke; stroke-width: 2; }
.legend { background: #10141b; color: #eee; padding: .5em; }
i { display: inline-block; width: .8em; height: .6em; margin-right: .4em; border-width: 2px; }
.zone { display: grid; grid-template-columns: auto repeat(4,minmax(0,1fr)) auto; gap: .5rem; align-items: center; margin-top: .5rem; }
.zone .error { grid-column: 1/-1; }
.zone input, select { color: var(--bax-fg); background: var(--bax-surface-2); padding: 5px; border: 1px solid var(--bax-border); border-radius: var(--bax-radius-sm); }
.zone input { width: 100%; box-sizing: border-box; }
.zone input[aria-invalid=true] { border-color: var(--bax-bad); }
</style>
