import { tr } from "../../i18n/vue";
import { calibratedAxes, combatAxes, preferenceAxes } from "../../shared/player-analysis";
import { radarSeries, type RadarValues } from "../career/performance";
import { metricLabel, ratingLabel } from "./labels";
import type { ShareCard } from "./share";

type Options = {
  radar?: RadarValues;
  baselines?: Record<string, number>;
};

const ink = "#e7f8e5", muted = "#b8bfb5", accent = "#f4d42a";

// 固定画布，预览和文件共用同一张图。
export function drawCard(canvas: HTMLCanvasElement, card: ShareCard, options: Options = {}) {
  canvas.width = 1200;
  canvas.height = 720;
  const ctx = canvas.getContext("2d");
  if (!ctx) throw Error(tr("导出失败"));
  const { match, scope, record, result, heading, trend } = card;
  const changeColor = (card.delta ?? 0) < 0 ? "#fc896f" : "#8fd17e";
  const delta = card.delta === 0 ? "±0" : ratingLabel(card.delta, true);
  const font = "Inter Variable";
  const text = (x: number, y: number, s: string, width: number, size = 23, color = muted,
    weight = 500, align: CanvasTextAlign = "left") => {
    ctx.font = weight + " " + size + 'px "' + font + '", "Segoe UI", "Microsoft YaHei UI", sans-serif';
    ctx.textAlign = align;
    ctx.fillStyle = color;
    ctx.fillText(s, x, y, width);
  };
  const box = (x: number, y: number, w: number, h: number, color: string | CanvasGradient, r = 0) => {
    ctx.fillStyle = color;
    ctx.beginPath();
    ctx.roundRect(x, y, w, h, r);
    ctx.fill();
  };
  const line = (x: number, y: number, u: number, v: number, color: string, w = 2) => {
    ctx.beginPath();
    ctx.moveTo(x, y);
    ctx.lineTo(u, v);
    ctx.lineWidth = w;
    ctx.strokeStyle = color;
    ctx.stroke();
  };
  const dot = (x: number, y: number, r: number, color: string) => {
    ctx.beginPath();
    ctx.arc(x, y, r, 0, 2 * Math.PI);
    ctx.fillStyle = color;
    ctx.fill();
  };
  const fade = (a: string, b: string, top = 0, bottom = 0) => {
    const fill = ctx.createLinearGradient(0, top, bottom ? 0 : 1200, bottom);
    fill.addColorStop(0, a);
    fill.addColorStop(1, b);
    return fill;
  };
  const radar = (x: number, y: number, units: boolean) => {
    const axes = calibratedAxes(units ? preferenceAxes : combatAxes, options.baselines ?? {});
    const data = units ? options.radar?.preferences : options.radar?.combat;
    const grid = "#ffffff36";
    const point = (i: number, r: number): [number, number] => {
      const angle = i * 2 * Math.PI / axes.length;
      return [x + r * Math.sin(angle), y - r * Math.cos(angle)];
    };
    const series = radarSeries(axes, data ?? []);
    const radii = series.current.map(v => v == null ? null : v * 151);
    for (let ring = 1; ring <= 5; ring++) {
      axes.forEach((_, i) => line(...point(i, ring * 30.2), ...point(i + 1, ring * 30.2), grid, 1.5));
    }
    ctx.setLineDash([7, 5]);
    series.reference.forEach((v, i) => {
      if (v != null) line(...point(i, v * 151), ...point(i + 1, v * 151), "#c7e5fb", 2);
    });
    ctx.setLineDash([]);
    if (radii.every(r => r != null)) {
      ctx.beginPath();
      radii.forEach((r, i) => ctx.lineTo(...point(i, r)));
      ctx.closePath();
      ctx.fillStyle = fade(accent + "60", accent + "12", y - 151, y + 151);
      ctx.fill();
      ctx.strokeStyle = accent;
      ctx.lineWidth = 3;
      ctx.stroke();
    } else {
      radii.forEach((v, i) => {
        const next = radii[(i + 1) % radii.length];
        if (v != null && next != null) line(...point(i, v), ...point(i + 1, next), accent, 3);
      });
    }
    axes.forEach((axis, i) => {
      line(x, y, ...point(i, 151), grid, 1.5);
      const r = radii[i], v = data?.[i];
      if (r != null) dot(...point(i, r), 4, accent);
      const value = v == null ? "–" : units ? metricLabel(v, 1) + "%" : metricLabel(v, i === 1 ? 1 : 0);
      const [u, b] = point(i, 171);
      if (i === 0 || i === axes.length / 2) {
        text(u, b + (i ? 24 : -8), axis.label + "  " + value, 260, 21, ink, 650, "center");
      } else {
        const align = u < x ? "right" : "left";
        text(u, b - 3, axis.label, 92, 19, muted, 550, align);
        text(u, b + 22, value, 92, 21, ink, 700, align);
      }
    });
    if (radii.every(r => r == null)) text(x, y + 8, tr("暂无数据"), 240, 23, ink, 600, "center");
  };

  box(0, 0, 1200, 720, fade("#2a2c25", "#111310"));
  box(0, 0, 1200, 9, accent);
  for (const x of [57, 70]) line(x, 34, x - 8, 59, accent, 7);
  text(85, 60, "BAX", 100, 36, ink, 900);
  text(204, 56, heading, 245, 25, ink, 700);
  text(1152, 56, match ? card.period + "   /   " + scope : scope, 675, 23, ink, 550, "right");
  line(48, 82, 1152, 82, ink + "44");
  for (let x = 169; x <= 1152; x += 22) line(x, 84, x - 121, 530, "#cbd39209", 1);
  line(600, 110, 600, 508, ink + "26");
  text(48, 123, tr("作战效能"), 145, 24, accent, 700);
  text(648, 123, tr("单位偏好"), 145, 24, accent, 700);
  radar(310, 318, false);
  radar(890, 318, true);

  line(48, 532, 1152, 532, ink + "55");
  text(48, 574, match ? tr("本场结果") : tr("排位胜率"), 196);
  text(46, 638, result, 194, 53, ink, 750);
  text(48, 675, record, 412, 21);
  text(280, 574, tr("价值比"), 170);
  text(278, 638, card.ratio, 170, 53, ink, 750);
  line(474, 558, 474, 670, ink + "33");
  text(510, 574, match ? tr("本场 ELO 变化") : tr("ELO 走势"), 310, 23, ink, 600);
  text(1152, 574, delta, 158, 29, changeColor, 700, "right");
  if (match || trend.length >= 2) {
    text(510, 646, ratingLabel(card.before), 130, 39, ink, 650);
    text(1152, 646, ratingLabel(card.after), 130, 39, accent, 700, "right");
    if (match) {
      line(663, 631, 992, 631, accent, 3);
      for (const y of [618, 644]) line(977, y, 992, 631, accent, 3);
    } else {
      const min = Math.min(...trend), range = Math.max(...trend) - min;
      for (const y of [594, 631, 668]) line(660, y, 1000, y, ink + "25", 1);
      ctx.beginPath();
      trend.forEach((v, i) => ctx.lineTo(660 + i * 340 / (trend.length - 1), 668 - (range ? (v - min) / range : .5) * 74));
      ctx.strokeStyle = accent;
      ctx.lineWidth = 3;
      ctx.stroke();
      ctx.lineTo(1000, 670);
      ctx.lineTo(660, 670);
      ctx.fillStyle = fade(accent + "55", accent + "00", 594, 670);
      ctx.fill();
    }
  } else {
    text(510, 646, trend.length ? ratingLabel(card.after) : tr("暂无数据"), 580, 35, ink);
  }
  if (card.winRate != null) {
    box(48, 696, 1104, 5, ink + "33");
    if (card.winRate > 0) box(48, 696, 1104 * card.winRate, 5, accent);
  }
}
