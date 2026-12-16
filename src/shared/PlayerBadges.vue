<script setup lang="ts">
import { tr } from "../i18n/vue";
import { computed } from "vue";
import HoverTip from "./HoverTip.vue";
import { badgeNames as names, badgeSymbol, displaySettings, visibleBadges, type BadgeRow, type DisplayPage } from "./player-display";
import { useSnapshot } from "./engine";

const snapshot = useSnapshot();
const props = defineProps<{ page: DisplayPage; inCard?: boolean; observedWarnings?: string | null; row: BadgeRow }>();
const badges = computed(() => visibleBadges(props.row, displaySettings(snapshot.value), props.page, props));

const tips = computed(() => badges.value.map(b => ({
  key:b.symbol, title:badgeSymbol(b.symbol)+" · "+b.name, detail:b.detail,
})));
</script>
<template>
  <div v-if="inCard && badges.length" class="card-labels">
    <details v-for="b in badges" :key="b.symbol">
      <summary><span class="badge" :data-symbol="b.symbol">{{ badgeSymbol(b.symbol) }}</span> {{ names[b.symbol] }}</summary>
      <p>{{ b.detail }}</p>
    </details>
  </div>
  <HoverTip v-else-if="!inCard" v-slot="{ trigger }" :items="tips" :footer="tr('标记仅供参考，请结合实际对局判断。')">
    <span v-for="b in badges" :key="b.symbol" class="badge" :class="{ previous: b.previous }" :data-symbol="b.symbol"
      :aria-label="b.name" v-bind="trigger(b.symbol)">{{ badgeSymbol(b.symbol) }}</span>
  </HoverTip>
</template>
<style scoped>
.badge { display:inline-grid; place-items:center; flex:none; min-width:1.45em; min-height:1.45em; padding-inline:.15em; white-space:nowrap; border:1px solid currentColor; border-radius:3px; font-size:.86em; line-height:1; color:var(--bax-badge); background:var(--bax-surface); cursor:help; }
.badge[data-symbol="作"] { color: #2b2005; background: #edc462; border-color: #ffdf8a; font-weight: 700; }
.badge[data-symbol="挂"] { color:var(--bax-danger); }
.badge[data-symbol="车"] { color:var(--bax-info); }
.badge.previous { border-style:dashed; background:transparent; }
.card-labels { display:flex; flex-wrap:wrap; gap:4px 12px; margin-top:6px; }
.card-labels summary { cursor:pointer; }
.card-labels details[open] { width:100%; }
.card-labels p { white-space:pre-line; overflow-wrap:anywhere; color:var(--bax-muted); margin:4px 0; }
</style>
