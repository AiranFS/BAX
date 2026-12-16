import { shallowRef, watch } from "vue";
import { tr } from "../../i18n/vue";
import type { commands } from "../../shared/engine";
import type { StudyRow } from "../../shared/bindings/StudyRow";

export type ComparisonPin = { matchId: number; accountId: number };

export function unavailable(row: StudyRow | null) {
  if (!row || row.report.state !== "ready") return tr("请选择有战报的比赛。");
  if (row.selfId == null || !row.selfTeam || row.selfTeam === "spectators") return tr("仅支持已确认本人参赛的战报。");
  return "";
}

// 两列都取引擎的本人投影；不在 UI 按名单、同场筛选或当前登录账号猜测本人。
export function useComparison(
  pin: () => ComparisonPin | null, selected: () => StudyRow | null, api: Pick<typeof commands, "studyPage">,
) {
  const pair = shallowRef<[StudyRow, StudyRow] | null>(null);
  const message = shallowRef("");
  const retry = shallowRef(false);
  const revision = shallowRef(0);
  watch([pin, selected, revision], async ([first, second], _, cleanup) => {
    pair.value = null;
    message.value = "";
    retry.value = false;
    if (!first) return;
    message.value = unavailable(second);
    if (!second || message.value) return;
    if (first.accountId !== second.selfId) {
      message.value = tr("两场比赛的本人账号不同，请换一场。");
      return;
    }
    if (first.matchId === second.matchId) {
      message.value = tr("已固定这场比赛，请在列表中选择另一场战报。");
      return;
    }
    message.value = tr("正在读取战报…");
    let current = true;
    cleanup(() => { current = false; });
    try {
      const { rows } = await api.studyPage({ personal: true, ...first }, 1, 0);
      if (!current) return;
      const base = rows[0];
      if (base?.matchId !== first.matchId || base.selfId !== first.accountId || unavailable(base)) {
        message.value = tr("原战报已不可用，请清空后重新选择。");
        return;
      }
      message.value = "";
      pair.value = [base, second];
    } catch {
      if (current) {
        message.value = tr("本地战报读取失败");
        retry.value = true;
      }
    }
  }, { immediate: true });
  return { pair, message, retry, reload: () => { revision.value++; } };
}
