import knownMaps from "../../../crates/bax-store/src/reports/maps-en.json";
import { MessageError } from "../../i18n";
import { tr } from "../../i18n/vue";
import type { commands } from "../../shared/engine";
import type { StudyFilter } from "../../shared/bindings/StudyFilter";
import type { StudyRow } from "../../shared/bindings/StudyRow";
import { mapLabel, teamNames } from "../../shared/format";
import { localDay } from "./filters";
import { specLabel, studyLabels } from "./labels";

type Cell = string | number | null | undefined;
export type ExportScope = { filter: StudyFilter; total: number };

export function csvCell(value: Cell) {
  let text = String(value ?? "");
  // CSV 双引号不足以阻止电子表格执行公式。只处理文本，保留负数的数值类型。
  if (typeof value === "string" && /^[\s\p{Cc}\p{Cf}]*[=+\-@＝＋－＠]/u.test(text)) text = "'" + text;
  return '"' + text.replaceAll('"', '""') + '"';
}

export function localTime(at: number) {
  const date = new Date(at);
  return localDay(at) + " " + [date.getHours(), date.getMinutes(), date.getSeconds()]
    .map(n => String(n).padStart(2, "0")).join(":");
}

// 引擎在地图编号未知时可能回退日志原文。所有模式仅保留可确认的公开地图名。
const maps = new Set([...Object.keys(knownMaps), ...Object.values(knownMaps)]);
export function publicMap(name: string | null) {
  return name == null ? null : maps.has(name) ? mapLabel(name) : tr("地图名已隐藏");
}

// 只导出可复核的比赛字段。禁止展开完整行、搜索条件、API 报错、账号和手记。
function cells(r: StudyRow): Cell[] {
  const p = r.performance;
  return [
    r.matchId, r.at == null ? null : localTime(r.at), publicMap(r.map),
    tr(studyLabels.mode[r.mode]), r.selfTeam && teamNames[r.selfTeam], tr(studyLabels.outcome[r.outcome]),
    r.durationMs, tr(studyLabels.report[r.report.state]), r.hasLocalLog ? tr("本机日志") : tr("仅远端战报"),
    r.version, r.faction && tr(studyLabels.faction[r.faction]), specLabel(r.specs),
    r.ratingBefore, r.ratingAfter, r.ratingDelta, p?.kills, p?.losses, p?.objectives,
    p?.destructionScore, p?.lossScore, p?.spawnedScore, p?.suppliedAllies,
  ];
}

export async function exportCsv({ filter, total }: ExportScope, api: Pick<typeof commands, "studyExport">) {
  const rows = await api.studyExport(filter);
  if (!total || rows.length !== total ||
      (filter.personal && (filter.accountId == null || rows.some(r => r.selfId !== filter.accountId)))) {
    throw new MessageError("比赛记录已变化，请刷新后重新导出。");
  }
  const headers = [
    tr("对局 ID"), tr("本地时间"), tr("地图"), tr("模式"), tr("本方"), tr("对局结果"),
    tr("时长（毫秒）"), tr("战报"), tr("数据来源"), tr("游戏版本"), tr("阵营"), tr("专精组合"),
    tr("赛前 ELO"), tr("赛后 ELO"), tr("ELO 变化"), tr("摧毁"), tr("损失"), tr("占点"),
    tr("摧毁分"), tr("损失分"), tr("出兵分"), tr("补给队友"),
  ];
  const line = (values: Cell[]) => values.map(csvCell).join(",");
  return "\ufeff" + [line(headers), ...rows.map(r => line(cells(r)))].join("\r\n") + "\r\n";
}
