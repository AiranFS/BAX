import { tr } from "../../i18n/vue";
import type { StrengthRating } from "../../shared/bindings/StrengthRating";
import { calibratedAxes, combatAxes, preferenceAxes } from "../../shared/player-analysis";
import type { SkinId } from "../../shared/skins";
import { radarSeries, type RadarValues } from "../career/performance";
import { metricLabel, ratingLabel } from "./labels";
import type { ShareCard } from "./share";

type Options = {
  strength?: StrengthRating | null;
  radar?: RadarValues;
  elo?: number | null;
  baselines?: Record<string, number>;
  image?: HTMLImageElement;
};
type Tile = [string, string];

const palette = {
  "broken-arrow": ["#e7f8e5", "#b8bfb5", "#f4d42a", "#8fd17e"],
  default: ["#f2f6fc", "#a2abb7", "#60c7ff", "#72d7a1"],
  thermal: ["#fff2e5", "#dbcee8", "#ff922c", "#ffb643"],
  orbital: ["#12161a", "#4f575f", "#f84a14", "#12161a"],
  briefing: ["#ecf6ff", "#bcd4e9", "#a9d7ff", "#a9d7ff"],
  "signal-frame": ["#f4fff7", "#cee2d8", "#78e6a6", "#78e6a6"],
};

// 固定画布，预览和文件共用同一张图。只读取白名单字段，不接触完整战报或账号。
export function drawCard(canvas: HTMLCanvasElement, card: ShareCard, skin: SkinId, options: Options = {}) {
  canvas.width = 1200;
  canvas.height = 720;
  const ctx = canvas.getContext("2d");
  if (!ctx) throw Error(tr("导出失败"));
  const { match, scope, record, result, heading, metrics, trend } = card;
  const { strength, image } = options;
  const [ink, muted, accent, positive] = palette[skin];
  const changeColor = (card.delta ?? 0) < 0 ? "#fc896f" : positive;
  const delta = card.delta === 0 ? "±0" : ratingLabel(card.delta, true);
  const elo = ratingLabel(match || options.elo === undefined ? card.after : options.elo);
  const grade = strength?.grade.replace("-", "−") ?? "–";
  const score = ratingLabel(strength?.score);
  const points = strength ? tr("{0} 分", score) : "–";
  const rating = tr("当前评级");
  const style = strength?.style;
  const rated = style ? rating + "   /   " + { frontline: tr("前线型"), mixed: tr("综合型"), support: tr("支援型") }[style] : rating;
  const outcome = match ? tr("本场结果") : tr("排位胜率");
  const values: Tile[] = [
    [match ? tr("本场摧毁分") : tr("场均摧毁分"), metrics[1].value],
    [match ? tr("本场损失分") : tr("场均损失分"), metrics[2].value],
    [tr("价值比"), card.ratio],
    [match ? tr("本场占点") : tr("场均占点"), metrics[4].value],
  ];
  const font = skin === "orbital" ? "Archivo Variable" : "Inter Variable";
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
  const photo = (base: string, height = 720) => {
    box(0, 0, 1200, 720, base);
    if (!image) return;
    const scale = Math.max(1200 / image.width, height / image.height);
    const w = 1200 / scale, h = height / scale;
    ctx.drawImage(image, (image.width - w) / 2, (image.height - h) / 2, w, h, 0, 0, 1200, height);
  };
  const brand = (x: number, y: number, split = true) => {
    for (const u of [x + 12, x + 25]) line(u, y - 25, u - 8, y, accent, 7);
    text(x + 39, y, "BAX", 100, 36, ink, 900);
    if (split) text(x + 155, y - 4, heading, 245, 25, ink, 700);
    text(1200 - x, y - 4, split ? scope : heading + "   /   " + scope, split ? 675 : 850, 23, ink, 550, "right");
  };
  const tiles = (x: number, y: number, step: number, size: number, items = values, color = muted) => {
    items.forEach(([label, value], i) => {
      const u = x + i * step, width = Math.min(step - 28, 1150 - u);
      text(u, y, label, width, 23, color);
      text(u, y + size + 10, value, width, size, ink, 700);
    });
  };
  const radar = (x: number, y: number, units: boolean) => {
    const axes = calibratedAxes(units ? preferenceAxes : combatAxes, options.baselines ?? {});
    const data = units ? options.radar?.preferences : options.radar?.combat;
    const grid = "#ffffff36";
    const point = (i: number, r: number): [number, number] => {
      const angle = i * 2 * Math.PI / axes.length;
      return [x + r * Math.sin(angle), y - r * Math.cos(angle)];
    };
    const radii = radarSeries(axes, data ?? []).current.map(v => v == null ? null : v * 151);
    for (let ring = 1; ring <= 5; ring++) {
      axes.forEach((_, i) => line(...point(i, ring * 30.2), ...point(i + 1, ring * 30.2), grid, 1.5));
    }
    if (radii.every(r => r != null)) {
      ctx.beginPath();
      radii.forEach((r, i) => ctx.lineTo(...point(i, r)));
      ctx.closePath();
      ctx.fillStyle = fade(accent + "60", accent + "12", y - 151, y + 151);
      ctx.fill();
      ctx.strokeStyle = accent;
      ctx.lineWidth = 3;
      ctx.stroke();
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

  switch (skin) {
    case "broken-arrow": {
      box(0, 0, 1200, 720, fade("#2a2c25", "#111310"));
      box(0, 0, 1200, 10, accent);
      box(0, 95, 1200, 1, "#89907e66");
      brand(49, 66);
      for (let x = 626; x <= 1146; x += 20) line(x, 97, x - 125, 555, "#cbd3920c", 1);
      text(56, 163, rating, 485);
      text(42, 360, grade, 280, 213, accent, 900);
      text(350, 273, score, 224, 60, ink, 720);
      text(352, 316, tr("综合评分"), 230);
      for (let i = 0; i < 14; i++) {
        const x = 358 + i * 13;
        line(x, 337, x - 7, 357, i < Math.round((strength?.score ?? 0) * .14) ? accent : "#45483c", 7);
      }
      text(56, 436, "ELO  /  " + delta, 265, 23, changeColor);
      text(52, 506, elo, 265, 61, ink, 760);
      text(344, 436, outcome, 245);
      text(341, 506, result, 245, 61, ink, 760);
      radar(887, 321, false);
      box(55, 555, 1090, 2, ink + "55");
      tiles(56, 607, 291, 48);
      box(55, 696, 1090, 2, accent + "44");
      box(55, 696, 136, 2, accent);
      break;
    }
    case "default": {
      box(0, 0, 1200, 720, "#0d1117");
      brand(55, 74, false);
      text(54, 159, match ? tr("本场 ELO 变化") : "ELO", 580, 27, accent, 680);
      text(45, 283, match ? delta : elo, match ? 580 : 386, 125, match ? changeColor : ink, 700);
      if (!match) text(450, 277, delta, 205, 44, changeColor, 650);
      box(682, 111, 461, 177, "#161f2a", 21);
      text(715, 232, grade, 155, 91, accent, 740);
      text(893, 178, rated, 228);
      text(892, 239, points, 228, 43, ink, 650);
      box(54, 320, 1091, 257, "#161b22", 19);
      text(86, 376, outcome, 285);
      text(84, 453, result, 285, 66, ink, 650);
      text(87, 511, record, 285);
      line(397, 348, 397, 549, "#30363d");
      if (match) {
        text(439, 375, tr("赛前 ELO"), 215);
        text(437, 465, ratingLabel(card.before), 215, 59, ink, 620);
        line(674, 442, 838, 442, accent, 4);
        for (const y of [426, 458]) line(821, y, 840, 442, accent, 4);
        text(895, 375, tr("赛后 ELO"), 215);
        text(893, 465, elo, 215, 59, accent, 670);
      } else {
        text(438, 373, tr("ELO 走势"), 240);
        text(1087, 374, card.period, 380, 22, muted, 500, "right");
        for (let y = 407; y <= 530; y += 41) line(441, y, 1086, y, ink + "20");
        if (trend.length < 2) text(765, 477, tr("暂无数据"), 320, 23, muted, 500, "center");
        else {
          const min = Math.min(...trend), range = Math.max(...trend) - min;
          ctx.beginPath();
          trend.forEach((v, i) => ctx.lineTo(444 + i * 638 / (trend.length - 1), 521 - (range ? (v - min) / range : .5) * 119));
          ctx.strokeStyle = accent;
          ctx.lineWidth = 5;
          ctx.stroke();
          ctx.lineTo(1082, 543);
          ctx.lineTo(444, 543);
          ctx.fillStyle = fade(accent + "50", accent + "00", 402, 543);
          ctx.fill();
        }
      }
      tiles(56, 628, 290, 41);
      break;
    }
    case "thermal": {
      const spectrum = ["#411488", "#7216ae", "#bf0796", "#f41468", "#ff4855", "#ff6d24", "#ffa620", "#ffcf35", "#fff36a", "#ffffbc"];
      photo("#0b0711", 534);
      box(0, 0, 1200, 534, fade("#0b0711e6", "#0b071108"));
      box(0, 241, 1200, 296, fade("#0b071105", "#0b0711", 241, 537));
      brand(49, 70);
      text(55, 151, outcome, 565, 23, ink);
      text(44, 328, result, 565, match ? 151 : 196, "#fffac4", 700);
      text(54, 400, record, 565, 32, ink, 680);
      box(671, 159, 324, 213, "#19091a87");
      for (const x of [664, 1002]) for (const y of [153, 376]) {
        line(x, y, x + (x === 664 ? 42 : -42), y, "#ffecbb", 3);
        line(x, y, x, y + (y === 153 ? 24 : -24), "#ffecbb", 3);
      }
      text(833, 287, grade, 300, 126, ink, 820, "center");
      text(833, 340, rating + "   " + score, 300, 27, ink, 635, "center");
      for (let j = 0; j < 30; j++) box(1111, 125 + j * 10, 33, 8, spectrum[9 - Math.floor(j / 3)]);
      text(55, 501, "ELO", 65);
      text(124, 503, elo, 147, 39, ink, 740);
      text(280, 503, delta, 250, 32, changeColor, 680);
      spectrum.forEach((c, j) => box(54 + 109.2 * j, 544, 110, 6, c));
      tiles(55, 605, 292, 50);
      break;
    }
    case "orbital": {
      const paper = "#eceeee";
      box(0, 0, 1200, 720, paper);
      box(838, 0, 362, 720, "#191d22");
      ["#295dc2", "#008d87", "#d8382e", accent].forEach((c, i) => box(0, 647 + 18.3 * i, 838, 19, c));
      text(44, 80, "BAX", 160, 63, ink, 880);
      text(779, 73, heading + "   /   " + scope, 556, 24, ink, 660, "right");
      line(48, 110, 784, 110, ink);
      ctx.save();
      ctx.translate(408, 335);
      ctx.rotate(-21 * Math.PI / 180);
      ctx.scale(.96, .89);
      for (let i = 0; i < 5; i++) {
        ctx.beginPath();
        ctx.ellipse(0, 0, 365 + i * 6, 127 + i * 10, 0, 0, Math.PI * 2);
        ctx.strokeStyle = i === 4 ? accent : "#889094a0";
        ctx.lineWidth = i === 4 ? 3 : 1.4;
        ctx.stroke();
      }
      dot(337, -84, 21, accent);
      dot(-369, 38, 9, ink);
      ctx.restore();
      text(49, 163, rating, 325, 24, ink, 700);
      text(414, 435, grade, 490, 284, ink, 930, "center");
      text(51, 604, points, 290, 51, ink, 830);
      text(780, 602, "ELO  " + elo + "    " + delta, 412, 36, ink, 790, "right");
      text(881, 77, outcome, 270, 24, "#b5bcc4", 580);
      text(877, 159, result, 277, 68, "#ff8552", 795);
      text(881, 207, record, 270, 23, paper, 550);
      values.forEach(([label, value], j) => {
        const y = 255 + 104 * j;
        line(880, y, 1152, y, paper + "55");
        text(878, y + 63, label, 132, 23, "#c1c9ce");
        text(1152, y + 64, value, 132, 37, paper, 680, "right");
      });
      break;
    }
    case "briefing": {
      const peach = "#f98c5a";
      photo("#060a19");
      box(0, 0, 1200, 720, fade("#060a1952", "#060a19fa"));
      for (let x = 0; x < 1200; x += 50) line(x, 0, x, 720, accent + "19", 1);
      for (let y = 0; y < 720; y += 50) line(0, y, 1200, y, accent + "14", 1);
      brand(49, 73);
      line(49, 101, 1150, 101, accent + "88");
      dot(323, 381, 183, "#060a1980");
      ctx.beginPath();
      ctx.arc(323, 381, 232, 0, 2 * Math.PI);
      ctx.setLineDash([2, 10.14]);
      ctx.strokeStyle = accent + "80";
      ctx.stroke();
      ctx.setLineDash([]);
      for (const i of [-1, 1]) for (const j of [-1, 1]) {
        line(323 + i * 155, 381 + j * 155, 323 + i * 175, 381 + j * 175, peach, 3);
      }
      radar(323, 381, true);
      text(323, 674, match ? tr("本场单位偏好") : tr("单位偏好"), 500, 25, accent, 560, "center");
      line(604, 140, 604, 675, accent + "66");
      text(657, 172, rated, 485, 23, accent, 600);
      text(650, 294, grade, 217, 118, ink, 780);
      text(881, 286, points, 260, 47, peach, 640);
      line(659, 336, 1146, 336, accent + "80");
      tiles(657, 394, 279, 46, [["ELO  " + delta, elo], [outcome, result]], accent);
      line(659, 492, 1146, 492, accent + "80");
      tiles(657, 550, 274, 46, [values[0], values[2]], accent);
      text(658, 665, record, 480);
      break;
    }
    case "signal-frame": {
      photo("#111817");
      box(0, 0, 1200, 435, fade("#0c171499", "#0c171405", 0, 435));
      box(0, 268, 1200, 452, fade("#0a151100", "#0a1511f2", 268, 720));
      for (const x of [36, 1164]) for (const y of [36, 684]) {
        line(x, y, x + (x === 36 ? 44 : -44), y, accent, 5);
        line(x, y, x, y + (y === 36 ? 44 : -44), accent, 5);
      }
      brand(75, 100, false);
      box(75, 348, 145, 54, "#0e1814d4", 2);
      dot(100, 375, 6, accent);
      text(120, 385, "ELO", 90, 27, ink, 760);
      text(67, 524, elo, 385, 133, ink, 760);
      text(469, 519, delta, 221, 55, changeColor, 650);
      text(1116, 404, grade + "   " + points, 395, 39, accent, 725, "right");
      text(1115, 462, result + "   /   " + outcome, 395, 32, ink, 645, "right");
      text(1115, 516, record, 395, 23, ink, 500, "right");
      box(72, 558, 1056, 102, "#101915cc", 7);
      values.forEach(([label, value], i) => {
        const x = 98 + i * 263;
        text(x, 598, label, 220);
        text(x, 639, value, 220, 36, ink, 690);
        if (i) line(x - 24, 580, x - 24, 641, accent + "5c", 1);
      });
      break;
    }
  }
}
