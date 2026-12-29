<script setup lang="ts">
import { computed } from "vue";
import { track, type TelemetrySample } from "./lastseen-model";

const props = defineProps<{ rows: TelemetrySample[]; text: (zh: string, en: string) => string }>();
const tracks = computed(() => [
  { ...track(props.rows, ["capture_fps", "overlay_fps"], 60), unit: "FPS" },
  { ...track(props.rows, ["total_vision_ms", "gpu_cs_ms", "detect_ms", "inference_ms"], 8), unit: "ms" },
]);
const labels = computed(() => ({
  capture_fps: props.text("采集", "Capture"), overlay_fps: props.text("绘制", "Overlay"),
  total_vision_ms: props.text("视觉总耗时", "Total vision"), gpu_cs_ms: "GPU CS",
  detect_ms: props.text("检测", "Detection"), inference_ms: props.text("推理", "Inference"),
}));
const colors = ["var(--bax-accent)", "var(--bax-warn)", "var(--bax-good)", "var(--bax-foe)"];
</script>

<template>
  <h3>{{ text("性能历史", "Performance history") }} · {{ rows.length }} {{ text("个样本", "samples") }}</h3>
  <p v-if="!rows.length" class="hint">{{ text("等待首帧…", "Waiting for the first frame…") }}</p>
  <div v-for="t in tracks" v-else :key="t.unit" class="history">
    <div class="row">
      <strong>{{ t.unit }}</strong>
      <span v-for="(line, i) in t.lines" :key="line.key"><i :style="{ background: colors[i] }" />{{ labels[line.key] }} {{ line.latest?.toFixed(1) }}</span>
      <span class="hint">{{ text("参考线", "Reference") }} · {{ t.reference }} {{ t.unit }}</span>
    </div>
    <svg viewBox="0 0 600 100" preserveAspectRatio="none" role="img" :aria-label="text('从左到右由旧到新', 'Oldest to newest') + ' · ' + t.unit">
      <line x2="600" :y1="t.refY" :y2="t.refY" stroke="var(--bax-muted)" stroke-dasharray="5 4" />
      <polyline v-for="(line, i) in t.lines" :key="line.key" :points="line.points" :stroke="colors[i]"
        stroke-width="2" fill="none" vector-effect="non-scaling-stroke" />
      <circle v-for="(line, i) in t.lines" :key="'end-' + line.key" cx="598" :cy="96 - (line.latest ?? 0) / t.max * 90" r="2" :fill="colors[i]" />
    </svg>
  </div>
</template>

<style scoped>
.history { margin-top: .7rem; font-variant-numeric: tabular-nums; font-size: .9em; }
i { display: inline-block; width: .8em; height: .25em; vertical-align: middle; margin-right: .35em; }
svg { display: block; width: 100%; height: 7rem; margin-top: .3rem; background: var(--bax-surface-2); border-radius: var(--bax-radius-sm); }
</style>
