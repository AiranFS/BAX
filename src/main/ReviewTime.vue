<script setup lang="ts">
import { tr } from "../i18n/vue";
import { mmss } from "../shared/format";
import { validTime } from "./review";

defineProps<{ seconds: number | null; available: boolean; missing?: string }>();
defineEmits<{ review: [seconds: number] }>();
</script>

<template>
  <button v-if="available && validTime(seconds)" class="review-time num" type="button"
    :title="tr('提前 10 秒定位并暂停')" @click.stop="$emit('review', seconds)">{{ tr("复盘 {0}", mmss(seconds * 1000)) }}</button>
  <template v-else>{{ validTime(seconds) ? mmss(seconds * 1000) : missing ?? "–" }}</template>
</template>

<style scoped>
.review-time { color: var(--bax-link); padding: 2px 3px; background: transparent; border-color: transparent; white-space: nowrap; font-size: inherit; }
.review-time:hover { text-decoration: underline; }
</style>
