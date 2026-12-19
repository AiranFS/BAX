import { computed } from "vue";
import { locale, tr, specializationName } from "../../i18n/vue";
import { mapLabel } from "../../shared/format";
import type { StudyFilter } from "../../shared/bindings/StudyFilter";
import { specializations } from "../../../crates/bax-core/src/unit-catalog/1.5.0.1.json";
import { localDay } from "./filters";

const values = computed(() => new Intl.NumberFormat(locale.value, { maximumFractionDigits: 2 }));
const changes = computed(() => new Intl.NumberFormat(locale.value, { maximumFractionDigits: 2, signDisplay: "exceptZero" }));
export function ratingLabel(value: number | null | undefined, delta = false) {
  if (value == null) return "–";
  return (delta ? changes : values).value.format(value);
}

export function eloLabel(value: number | null | undefined, delta = false) {
  return ratingLabel(value == null ? null : Math.round(value) || 0, delta);
}

export function metricLabel(value: number | null, decimals = 0) {
  return value == null ? "–" : value.toLocaleString(locale.value, { maximumFractionDigits: decimals });
}

/** 列表用整数；战绩首屏与分享多留一位。仅全胜/全负显示 100%/0%。 */
export function winRateLabel(rate: number | null, detailed = false) {
  if (rate == null) return "–";
  const rounded = detailed ? Math.round(rate * 1000) / 10 : Math.round(rate * 100);
  if (rounded === 0 && rate > 0) return detailed ? "<0.1%" : "<1%";
  if (rounded === 100 && rate < 1) return detailed ? ">99.9%" : ">99%";
  return rounded + "%";
}

export function specLabel(ids: number[]) {
  const names: Record<number, (string | number)[]> = specializations;
  return ids.map(id => specializationName(String(names[id]?.[1] ?? tr("专精 #{0}", id)))).join(" + ");
}

export const studyLabels = {
  mode: { ranked: "排位", custom: "自定义", pve: "PvE", unknown: "模式未确认" },
  outcome: { win: "胜利", loss: "失败", draw: "平局", cancelled: "准备阶段取消", unknown: "胜负未判定" },
  faction: { us: "美军", ru: "俄军", mixed: "混编" },
  queue: { solo: "单排", party: "组排", unknown: "未识别" },
  relation: { teammate: "同队", opponent: "对手", other: "其他关系" },
  report: { ready: "有战报", missing: "缺战报（不含取消）", pending: "等战报", gaveUp: "已停止获取", none: "未请求", cancelled: "准备阶段取消" },
} as const;

/** 搜索词和同场玩家有独立的可清除入口；这里列出其余条件的实际取值。 */
export function describeFilters(f: Partial<StudyFilter>): string[] {
  const parts: string[] = [];
  if (f.accountId) parts.push(tr("本人 ID {0}", f.accountId));
  else if (f.personal) parts.push(tr("本人参赛"));
  if (f.day) parts.push(f.day);
  if (f.from != null || f.to != null) parts.push((f.from != null ? localDay(f.from) : "…") + " – " + (f.to != null ? localDay(f.to - 1) : "…"));
  if (f.mode) parts.push(tr(studyLabels.mode[f.mode]));
  if (f.outcome) parts.push(tr(studyLabels.outcome[f.outcome]));
  if (f.map) parts.push(mapLabel(f.map));
  if (f.version) parts.push(f.version);
  if (f.faction) parts.push(tr(studyLabels.faction[f.faction]));
  if (f.specs) parts.push(specLabel(f.specs));
  if (f.spec != null) parts.push(specLabel([f.spec]));
  if (f.relation) parts.push(tr(studyLabels.relation[f.relation]));
  if (f.teammateId) parts.push(tr("队友 ID {0}", f.teammateId));
  if (f.queue) parts.push(tr(studyLabels.queue[f.queue]));
  if (f.report) parts.push(tr(studyLabels.report[f.report]));
  if (f.hasReplay != null) parts.push(f.hasReplay ? tr("有回放") : tr("无回放"));
  if (f.favorite != null) parts.push(f.favorite ? tr("已收藏") : tr("未收藏"));
  if (f.hasNote != null) parts.push(f.hasNote ? tr("有备注") : tr("无备注"));
  if (f.note?.trim()) parts.push(tr("备注含「{0}」", f.note));
  if (f.tag) parts.push("#" + f.tag);
  return parts;
}
