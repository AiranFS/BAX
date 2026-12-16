import { computed, reactive, ref, shallowRef, watch } from "vue";
import type { MatchJournal } from "../../shared/bindings/MatchJournal";

type JournalApi = Pick<typeof import("../../shared/engine").commands, "matchJournal" | "saveMatchJournal">;
export const journalChanged = shallowRef<{ id: number } | null>(null);
const conflictMessage = "比赛笔记已更新，请重新读取后再保存";
function fields(j: MatchJournal) {
  return { note: j.note, tags: j.tags.join(", "), queue: j.queue };
}

/** 备注是显式保存的草稿；收藏和书签只向最近读出的完整版本打补丁。 */
function createEditor(id: number, api: JournalApi) {
  const current = shallowRef<MatchJournal | null>(null);
  const draft = reactive({ note: "", tags: "", queue: "unknown" as MatchJournal["queue"] });
  const busy = ref(false), error = ref(""), conflict = ref(false), review = ref(false);
  const dirty = computed(() => {
    if (!current.value) return false;
    const base = fields(current.value);
    return draft.note !== base.note || draft.queue !== base.queue || draft.tags !== base.tags;
  });

  function discard() {
    if (current.value) Object.assign(draft, fields(current.value));
    review.value = false;
  }

  async function run(task: () => Promise<void>) {
    if (busy.value) return false;
    busy.value = true;
    error.value = "";
    try {
      await task();
      conflict.value = false;
      return true;
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e);
      if (error.value.includes(conflictMessage)) conflict.value = true;
      return false;
    } finally {
      busy.value = false;
      releaseIfIdle(id);
    }
  }

  function refresh() {
    return run(async () => {
      const latest = await api.matchJournal(id);
      const previous = current.value && fields(current.value);
      // 冲突后显式重读。仅沿用用户真正改过的字段，供复核后再次保存。
      const next = fields(latest);
      if (previous) {
        if (draft.note !== previous.note) next.note = draft.note;
        if (draft.tags !== previous.tags) next.tags = draft.tags;
        if (draft.queue !== previous.queue) next.queue = draft.queue;
      }
      current.value = latest;
      Object.assign(draft, next);
      review.value = dirty.value;
    });
  }

  async function savePatch(patch: Partial<MatchJournal>, commitDraft = false) {
    const base = current.value;
    if (!base || conflict.value) return false;
    return run(async () => {
      current.value = await api.saveMatchJournal(id, { ...base, ...patch });
      if (commitDraft) discard();
      journalChanged.value = { id };
    });
  }

  function save() {
    const tags = current.value && draft.tags === fields(current.value).tags
      ? current.value.tags
      : [...new Set(draft.tags.split(/[,，]/).map(t => t.trim()).filter(Boolean))];
    return savePatch({ note: draft.note, queue: draft.queue, tags }, true);
  }
  const toggleFavorite = () => savePatch({ favorite: !current.value?.favorite });
  const saveBookmarks = (bookmarks: MatchJournal["bookmarks"]) =>
    savePatch({ bookmarks: bookmarks.map(b => ({ ...b })) });

  return reactive({ id, current, draft, dirty, busy, error, conflict, review,
    refresh, discard, save, toggleFavorite, saveBookmarks });
}

type Editor = ReturnType<typeof createEditor>;
// 同一场的多个消费者共享 CAS 版本。离开后只保留未提交草稿或仍在进行的写入。
const sessions = new Map<number, { editor: Editor; users: number }>();
function releaseIfIdle(id: number) {
  const entry = sessions.get(id);
  if (entry?.users === 0 && !entry.editor.dirty && !entry.editor.busy) sessions.delete(id);
}

export function useJournal(id: () => number, api: JournalApi) {
  const selected = shallowRef<Editor>();
  watch(id, (key, _, cleanup) => {
    let session = sessions.get(key);
    if (!session) {
      session = { editor: createEditor(key, api), users: 0 };
      sessions.set(key, session);
      void session.editor.refresh();
    }
    selected.value = session.editor;
    session.users++;
    cleanup(() => {
      session.users--;
      releaseIfIdle(key);
    });
  }, { immediate: true, flush: "sync" });
  return computed(() => selected.value!);
}
