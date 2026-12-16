import type { MatchRating } from "../../shared/bindings/MatchRating";
import type { StudyRow } from "../../shared/bindings/StudyRow";

// 只标注实际可定位的首末读数。快照可能断档，区间净变化始终来自逐局收益。
export function snapshotRange(ratings: MatchRating[], latest?: Pick<StudyRow, "matchId" | "at">) {
  const recorded = ratings.filter(r => r.at != null && (r.before != null || r.after != null));
  const first = recorded[0], last = recorded.at(-1);
  const points = [];
  if (first && last) {
    points.push({ matchId: first.matchId, at: first.at!, phase: first.before != null ? "before" : "after",
      value: first.before ?? first.after });
    if (first !== last || (last.before != null && last.after != null)) {
      points.push({ matchId: last.matchId, at: last.at!, phase: last.after != null ? "after" : "before",
        value: last.after ?? last.before });
    }
  }
  const missingEnd = latest?.at != null && (last?.matchId !== latest.matchId || last.after == null);
  return { points, samples: recorded.length, missingEnd };
}

/** 零轴距下边缘的百分比。涨跌共用比例，两端留出数值标签的位置。 */
export function dailyAxis(values: (number | null)[]) {
  const numbers = values.filter(n => n != null);
  const up = Math.max(0, ...numbers), down = -Math.min(0, ...numbers);
  const scale = (up && down ? 66 : 80) / (up + down || 1);
  const zero = up && down ? 17 + down * scale : down ? 100 : up ? 0 : 50;
  return { zero, height: (value: number | null) => Math.abs(value ?? 0) * scale };
}
