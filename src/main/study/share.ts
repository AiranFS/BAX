import { tr } from "../../i18n/vue";
import { publicMap } from "./export";
import type { StudyRow } from "../../shared/bindings/StudyRow";
import type { CareerSummary } from "../../shared/bindings/CareerSummary";
import { mmss, teamNames } from "../../shared/format";
import { careerStats } from "../career/model";
import { unavailable } from "./compare";
import { localDay } from "./filters";
import { ratingLabel, studyLabels } from "./labels";

type Metric = { label: string; value: string; samples?: number };
export type ShareCard = {
  heading: string; period: string; title: string; summary: string;
  result: string; detail: string; metrics: Metric[]; footer: string;
};

function columns() {
  return [tr("摧毁"), tr("摧毁分"), tr("损失分"), tr("损失"), tr("占点"), tr("补给队友") + " (kg)"];
}

// 绘图只消费以下白名单字段。自定义场景标题可能包含玩家姓名。
export function reportCard(r: StudyRow | null): ShareCard | null {
  if (!r || unavailable(r)) return null;
  const p = r.performance;
  const values = [p?.kills, p?.destructionScore, p?.lossScore, p?.losses, p?.objectives, p?.suppliedAllies];
  return {
    heading: tr("战报"), period: r.at == null ? tr("时间未知") : localDay(r.at),
    title: publicMap(r.map) ?? tr("地图未知"),
    summary: [tr(studyLabels.mode[r.mode]), r.selfTeam && teamNames[r.selfTeam],
      tr("时长") + " " + (r.durationMs == null ? "–" : mmss(r.durationMs))].join("    /    "),
    result: tr(studyLabels.outcome[r.outcome]),
    detail: tr("ELO 变化") + "   " + ratingLabel(r.ratingDelta, true),
    metrics: columns().map((label, i) => ({ label, value: ratingLabel(values[i]) })),
    footer: tr("本人表现") + "    ·    " + (r.hasLocalLog ? tr("本机日志") : tr("仅远端战报")),
  };
}

export function careerCard(s: CareerSummary): ShareCard | null {
  const { filter, totals: t, performance: p } = s;
  if (!t.total || filter.accountId == null) return null;
  const { winRate, decided, change } = careerStats(t);
  const sums = [p.kills, p.destructionScore, p.lossScore, p.losses, p.objectives, p.suppliedAllies];
  const n = t.performanceSamples;
  const counts = [n, p.destructionScoreSamples, p.lossScoreSamples, n, n, n];
  return {
    heading: tr("排位统计"),
    period: filter.from != null && filter.to != null
      ? localDay(filter.from) + "  –  " + localDay(filter.to - 1) : tr("全部时间"),
    title: tr("{0} 场", t.total),
    summary: tr("{0} 胜 {1} 负 {2} 平", t.wins, t.losses, t.draws) + "    /    " + tr("取消 {0} · 未判定 {1}", t.cancelled, t.unknown),
    result: winRate, detail: tr("胜率") + "    /    " + tr("已判胜负 {0}", decided),
    metrics: columns().map((label, i) => ({
      label, value: ratingLabel(counts[i] ? sums[i] / counts[i] : null), samples: counts[i],
    })),
    footer: tr("净 ELO") + "   " + change + "   (" + t.rated + "/" + t.total + ")    ·    " + tr("仅远端战报 {0}", t.remoteOnly),
  };
}

// 固定导出分辨率，避免小窗口、系统缩放与皮肤影响成图。所有信息均有文字，不以颜色辨认结果。
export function drawCard(canvas: HTMLCanvasElement, card: ShareCard) {
  canvas.width = 1200;
  canvas.height = 720;
  const ctx = canvas.getContext("2d");
  if (!ctx) throw Error(tr("导出失败"));
  const ink = "#faf9f4", sand = "#ffda61", muted = "#bbc4c9";
  const write = (value: string, x: number, y: number, width: number, size: number,
    color = ink, weight = 500, align: CanvasTextAlign = "left") => {
    ctx.font = weight + " " + size + 'px "Segoe UI", "Microsoft YaHei UI", sans-serif';
    ctx.fillStyle = color;
    ctx.textAlign = align;
    ctx.fillText(value, x, y, width);
  };
  ctx.fillStyle = "#191d20";
  ctx.fillRect(0, 0, canvas.width, canvas.height);
  ctx.fillStyle = "#22282c";
  ctx.fillRect(0, 305, canvas.width, 325);
  ctx.fillStyle = "#41494c";
  ctx.fillRect(60, 104, 1080, 2);
  ctx.fillRect(60, 465, 1080, 2);
  ctx.fillStyle = sand;
  ctx.beginPath();
  ctx.moveTo(172, 36); ctx.lineTo(184, 36); ctx.lineTo(165, 77); ctx.lineTo(153, 77);
  ctx.fill();

  write("BAX", 60, 72, 88, 43, ink, 800);
  write(card.heading, 206, 69, 430, 30, ink, 600);
  write(card.period, 1140, 69, 500, 28, muted, 500, "right");
  write(card.title, 58, 202, 670, 72, ink, 700);
  write(card.summary, 60, 264, 670, 29, muted);
  write(card.result, 1140, 202, 385, 78, sand, 700, "right");
  write(card.detail, 1140, 264, 385, 28, muted, 500, "right");
  for (const [i, metric] of card.metrics.entries()) {
    const x = 60 + i % 3 * 375, y = 361 + Math.floor(i / 3) * 160;
    const samples = metric.samples == null ? "" : "   (" + metric.samples + ")";
    write(metric.label + samples, x, y, 328, 26, muted);
    write(metric.value, x, y + 68, 328, 53, ink, 600);
  }
  write(card.footer, 60, 684, 600, 25);
  const legend = card.metrics[0].samples == null ? tr("短横表示缺少数据") : tr("场均表现 · 括号内为有效场次");
  write(legend, 1140, 684, 470, 24, muted, 500, "right");
}
