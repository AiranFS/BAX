import { computed, ref, shallowRef, watch } from "vue";
import { locale, tr } from "../i18n/vue";
import { commands, useSnapshot, type RadarDistributions } from "./engine";
import { referenceValue, type RadarAxis } from "./player-analysis";
import { distributionCache, radarDetail, surpassedPercent } from "./radar-tip";

const readSamples = distributionCache(commands.radarDistributions);

type RadarSource = {
  axes: RadarAxis[];
  values: (number | null)[];
  games: number;
  destructionGames?: number;
  lossGames?: number;
  efficiencyGames?: number;
  passive?: boolean;
  team?: boolean;
  current?: (number | null)[];
};

const format = (v:number) => v.toLocaleString(locale.value,{maximumFractionDigits:1});
export function axisValue({ key, unit }: RadarAxis, value: number | null, compact = false) {
  if (value == null) return "–";
  if (compact && locale.value === "en" && key === "objectives") return format(value);
  if (compact && key === "efficiency") return format(value)+tr("/分钟");
  return format(value)+(unit === "%" ? "" : " ")+unit;
}
const combatHints: Record<string,string> = {
  get destructionPer45() { return tr("只取至少 15 分钟的排位。每场用官方击毁分（摧毁敌方单位的价值）除以实际分钟数，再乘以 45，各场取等权平均。"); },
  get objectives() { return tr("每场战报记录的占点次数。"); },
  get lossPer45() { return tr("只取至少 15 分钟的排位。每场用官方损失分除以实际分钟数，再乘以 45，各场取等权平均。损失越少，点越靠外。"); },
  get efficiency() { return tr("每场的官方累计出兵分（含回收架次）除以整场分钟数，再对有效对局取平均。"); },
};

/** 档案与战绩共享说明、分位数和首次悬停时才读取的分布缓存。 */
export function useRadarTips(source: () => RadarSource) {
  const snapshot = useSnapshot();
  const tipOpen = ref(false);
  const samples = shallowRef<RadarDistributions>();
  const revision = computed(() => {
    const a = snapshot.value?.archive;
    return [a?.reportSeq, a?.contextSeq, a?.resetSeq].join(":");
  });
  watch([tipOpen, revision], async ([open, rev], _, cleanup) => {
    if (!open || source().passive || source().team) return;
    let current = true;
    cleanup(() => { current = false; });
    try {
      const next = await readSamples(rev);
      if (current) samples.value = next;
    } catch {
      if (current) samples.value = undefined;
    }
  });
  const tips = computed(() => {
    const props = source();
    return props.axes.map((axis, i) => {
      const rule = combatHints[axis.key] ?? tr("仅统计出兵价值可核对的排位对局。每场用{0}的累计出兵价值（含回收架次）除以八类作战单位的出兵价值总和，再取场均。", axis.label);
      const reference = referenceValue(axis).toLocaleString(locale.value, { maximumFractionDigits: 3 });
      const withUnit = (n: string) => n + " " + axis.unit;
      const count = axis.key === "destructionPer45" ? props.destructionGames : axis.key === "lossPer45" ? props.lossGames
        : axis.key === "efficiency" ? props.efficiencyGames : props.games;
      const sample = count == null ? "" : props.team ? tr("有效样本 {0} 人场。", count) : tr("有效对局 {0} 场。", count);
      const value = props.games ? props.values[i] : null;
      const percent = surpassedPercent(samples.value?.[axis.key]?.values, value, axis.lowerIsBetter);
      const detail = radarDetail(percent, axisValue(axis, value), withUnit(reference), withUnit(format(axis.low)),
        withUnit(format(axis.base)), rule + (sample ? " " + sample : ""));
      const current = props.current ? tr("当前区间") + " " + axisValue(axis, props.current[i]) + "\n" : "";
      return { key: axis.key, title: axis.label, detail: current + detail };
    });
  });
  return { tips, tipOpen };
}
