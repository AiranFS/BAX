import test from 'node:test';
import assert from 'node:assert/strict';
import { effectScope, nextTick, ref, toRaw } from 'vue';
import { loadTs } from './load-ts.mjs';

function navigation() {
  globalThis.location = { search: '?tab=players&player=311' };
  const path = loadTs.resolve('../src/main/navigation.ts');
  delete loadTs.cache[path];
  return loadTs(path);
}
const filters = () => loadTs('../src/main/study/filters.ts');

test('drill-down snapshots survive filter edits, pagination, replay, player and back', () => {
  const nav = navigation();
  const originalFilter = { accountId: 202, personal: true, mode: 'ranked', map: 'Lake', from: 0, to: 86400000,
    day: '1970-01-01', player: 311, relation: 'opponent', specs: [3, 4], favorite: false, hasReplay: true, note: 'line' };
  const input = structuredClone(originalFilter);
  nav.openStudyHistory(input, 132);
  assert.equal(nav.directMatch.value, false, 'scoped drill-down needs an in-range row');
  input.specs.push(9);
  nav.historyLimit.value = 600;
  nav.historyScroll.value = 888;
  nav.openReplay({ id: 132, observer: 202 });
  nav.openPlayer(450);
  nav.openStudyHistory({ queue: 'solo' });
  nav.historyQuery.value = 'Tower';
  nav.goBack(); nav.goBack(); nav.goBack();
  const restoredFilter = nav.historyFilter.value;
  assert.deepEqual(restoredFilter, originalFilter);
  assert.equal(nav.selectedMatch.value, 132);
  assert.equal(nav.historyLimit.value, 600);
  assert.equal(nav.historyScroll.value, 888);
  nav.goBack();
  assert.equal(nav.currentTab.value, 'players');
  assert.equal(nav.selectedPlayer.value, 311);
});

test('player scope combines with query and relation; clearing it leaves independent filters', () => {
  const nav = navigation();
  nav.openPlayerHistory(311, 'Elm');
  assert.equal(nav.historyPlayer.value.name, 'Elm');
  nav.openStudyHistory({ ...nav.historyFilter.value, relation: 'teammate', teammateId: 127, hasReplay: false, spec: 15 });
  nav.historyLimit.value = 400; nav.selectedMatch.value = 142;
  nav.historyQuery.value = 'Ash';
  assert.equal(nav.historyLimit.value, 100);
  assert.equal(nav.selectedMatch.value, null);
  nav.clearHistoryPlayer();
  assert.deepEqual(nav.historyFilter.value, { query: 'Ash', teammateId: 127, hasReplay: false, spec: 15 });
  assert.equal(nav.historyPlayer.value, null);
  nav.goBack();
  assert.equal(nav.historyFilter.value.relation, 'teammate');
  assert.equal(nav.historyFilter.value.player, 311);
  nav.openMatch(432);
  assert.equal(nav.directMatch.value, true, 'standalone current-match link works before indexing');
  assert.deepEqual(nav.historyFilter.value, {});
  assert.equal(nav.selectedMatch.value, 432);
});

test('calendar ranges use local inclusive dates and exclusive end across spring and fall transitions', () => {
  const { localDay, dayBoundary, rangeDays } = filters();
  const end = dayBoundary('2026-03-08', true);
  assert.equal(localDay(end - 1), '2026-03-08');
  assert.equal(localDay(end), '2026-03-09');
  assert.equal(dayBoundary('2026-11-01', true), +new Date(2026, 10, 2));
  assert.deepEqual(rangeDays(7, new Date(2026, 2, 11, 18)), { from: +new Date(2026, 2, 5), to: +new Date(2026, 2, 12) });
  assert.deepEqual(rangeDays(0, new Date()), {});
  assert.equal(dayBoundary(''), null);
});

test('empty controls clear constraints, retain explicit false and zero, online ID lookup is unfiltered only', () => {
  const { activeFilters, lookupId } = filters();
  const raw = { personal: false, accountId: null, queue: 'unknown', from: 0, tag: 'two words', note: '  ', favorite: false,
    hasNote: false, query: ' 31 ', hasReplay: true, relation: 'other', player: 111, specs: [4, 6], outcome: 'loss' };
  assert.deepEqual(activeFilters(raw), { queue: 'unknown', from: 0, tag: 'two words', favorite: false, hasNote: false,
    query: ' 31 ', hasReplay: true, relation: 'other', player: 111, specs: [4, 6], outcome: 'loss' });
  assert.equal(lookupId(raw), null);
  assert.equal(lookupId({ query: ' 31 ', favorite: false }), null);
  assert.equal(lookupId({ query: ' 31 ', player: null }), 31);
  assert.equal(lookupId({ query: '9007199254740992' }), null);
});

const journal = () => loadTs('../src/main/study/journal.ts');
const record = { revision: 2, favorite: false, tags: ['old'], note: 'review', queue: 'unknown',
  bookmarks: [{ atSeconds: 41, note: 'event' }] };
function edit(id, api) {
  const scope = effectScope();
  const editor = scope.run(() => journal().useJournal(() => id.value, api));
  return { scope, editor };
}

test('switching matches isolates drafts and late reads, including navigation during a save', async () => {
  let late, finish;
  const id = ref(41);
  const saved = [];
  const api = {
    matchJournal: n => n === 41 ? new Promise(r => { late = r; }) : Promise.resolve({ ...record, note: 'second' }),
    saveMatchJournal: (n, value) => new Promise(resolve => { finish = () => {
      saved.push([n, value.note]); resolve({ ...value, revision: 3 });
    }; }),
  };
  const { scope, editor } = edit(id, api);
  try {
    id.value = 42; await nextTick();
    editor.value.draft.note = 'pending second';
    late(record); await nextTick();
    assert.equal(editor.value.draft.note, 'pending second');
    id.value = 43; await nextTick();
    assert.equal(editor.value.draft.note, 'second');
    id.value = 42; await nextTick();
    assert.equal(editor.value.draft.note, 'pending second');
    const request = editor.value.save();
    id.value = 43; await nextTick();
    editor.value.draft.note = 'third';
    finish(); await request;
    assert.deepEqual(saved, [[42, 'pending second']]);
    assert.equal(editor.value.draft.note, 'third');
    editor.value.discard();
  } finally { scope.stop(); }
});

test('favorite and bookmark edits preserve unsaved notes; save writes the latest revision and fresh tags', async () => {
  let stored = structuredClone(record);
  const changes = [];
  const { scope, editor } = edit(ref(51), {
    matchJournal: async () => stored,
    saveMatchJournal: async (n, value) => {
      changes.push([n, value.revision]);
      stored = { ...value, revision: value.revision + 1 };
      return stored;
    },
  });
  try {
    await nextTick(); await nextTick();
    const e = editor.value;
    e.draft.note = 'draft';
    e.draft.tags = ' tag one, tag two，tag one ';
    e.draft.queue = 'party';
    await e.toggleFavorite();
    assert.equal(stored.note, 'review');
    assert.equal(stored.favorite, true);
    assert.deepEqual(stored.bookmarks, record.bookmarks);
    await e.saveBookmarks([{ atSeconds: 63, note: 'next' }]);
    assert.equal(stored.note, 'review');
    assert.equal(e.dirty, true);
    await e.save();
    assert.equal(e.dirty, false);
    assert.deepEqual(changes, [[51, 2], [51, 3], [51, 4]]);
    assert.deepEqual(toRaw(stored), { ...record, note: 'draft', tags: ['tag one', 'tag two'], queue: 'party',
      favorite: true, bookmarks: [{ atSeconds: 63, note: 'next' }], revision: 5 });
    assert.equal(journal().journalChanged.value.id, 51);
  } finally { scope.stop(); }
});

test('CAS failure retains the draft; explicit reload merges untouched fields without overwriting bookmarks', async () => {
  let stored = structuredClone(record);
  const { scope, editor } = edit(ref(61), {
    matchJournal: async () => stored,
    saveMatchJournal: async (_, value) => {
      if (value.revision !== stored.revision) throw '比赛笔记已更新，请重新读取后再保存';
      return stored = { ...value, revision: value.revision + 1 };
    },
  });
  try {
    await nextTick(); await nextTick();
    const e = editor.value;
    e.draft.note = 'mine';
    stored = { ...record, revision: 3, note: 'theirs', queue: 'solo', bookmarks: [{ atSeconds: 1, note: 'new' }] };
    await e.save();
    assert.equal(e.conflict, true);
    assert.equal(e.draft.note, 'mine');
    assert.equal(e.current.revision, 2);
    await e.refresh();
    assert.equal(e.draft.note, 'mine');
    assert.equal(e.draft.queue, 'solo');
    assert.equal(e.current.note, 'theirs');
    assert.equal(e.review, true);
    await e.save();
    assert.equal(stored.note, 'mine');
    assert.deepEqual(stored.bookmarks, [{ atSeconds: 1, note: 'new' }]);
    assert.equal(stored.queue, 'solo');
  } finally { scope.stop(); }
});

test('failed favorite save keeps persisted state and exposes a retryable error', async () => {
  let fail = true;
  const { scope, editor } = edit(ref(71), {
    matchJournal: async () => record,
    saveMatchJournal: async (_, value) => {
      if (fail) throw Error('disk full');
      return { ...value, revision: 3 };
    },
  });
  try {
    await nextTick(); await nextTick();
    await editor.value.toggleFavorite();
    assert.equal(editor.value.current.favorite, false);
    assert.match(editor.value.error, /disk full/);
    fail = false;
    await editor.value.toggleFavorite();
    assert.equal(editor.value.current.favorite, true);
    assert.equal(editor.value.error, '');
  } finally { scope.stop(); }
});

test('editing only the note preserves stored tag punctuation and untouched bookmark seconds', async () => {
  const original = { ...record, tags: ['A,B', 'C，D'] };
  let saved;
  const { scope, editor } = edit(ref(81), {
    matchJournal: async () => original,
    saveMatchJournal: async (_, value) => saved = { ...value, revision: 3 },
  });
  try {
    await nextTick(); await nextTick();
    editor.value.draft.note = 'revised';
    await editor.value.save();
    assert.deepEqual(saved.tags, ['A,B', 'C，D']);
    assert.deepEqual(saved.bookmarks, [{ atSeconds: 41, note: 'event' }]);
  } finally { scope.stop(); }
});

test('visible criteria distinguish account, version, date, false flags, relationship and specific pairs', () => {
  const { describeFilters } = loadTs('../src/main/study/labels.ts');
  const { setLocale } = loadTs('../src/i18n/index.ts');
  setLocale('en');
  try {
    const words = describeFilters({ personal: true, accountId: 202, day: '2026-12-02', version: '1.2.2', relation: 'opponent',
      player: 311, specs: [3, 4], favorite: false, hasReplay: false, queue: 'party' }).join(' ');
    assert.match(words, /2026-12-02/);
    assert.match(words, /202\b/);
    assert.match(words, /1\.2\.2/);
    assert.match(words, /USMC/);
    assert.match(words, /Armored Brigade/);
    assert.match(words, /opponent/i);
    assert.match(words, /replay/i);
    assert.match(words, /favorite/i);
    assert.doesNotMatch(words, /\p{Script=Han}/u);
  } finally { setLocale('zh-CN'); }
});

test('preview pages preserve full totals, own remote rows, local-only metadata and hand-edited journals', () => {
  const { createStudyDemo } = loadTs('../src/dev/study.ts');
  const data = createStudyDemo(new URLSearchParams(), () => false);
  const first = data.page({}, 1, 0);
  assert.equal(first.rows.length, 1);
  assert.equal(first.total, 13);
  assert.equal(first.totals.remoteOnly, 1);
  assert.equal(data.page({ query: '101', matchId: 8999557 }).total, 1);
  assert.equal(data.page({ query: 'never', matchId: 8999557 }).total, 0);
  const row = data.page({ personal: true, query: '8999557' }).rows[0];
  assert.equal(row.selfId, 202);
  assert.equal(row.selfTeam, 'bravo');
  assert.equal(row.at, loadTs('../src/dev/fixture.ts').fixtureReport(8999557).analysis.startTime);
  assert.equal(row.hasLocalLog, false);
  assert.equal(row.version, null);
  const group = { player: 101, relation: 'opponent', personal: true, mode: 'ranked', queue: 'party', tag: 'new',
    hasReplay: false, hasNote: true, favorite: true, note: 'save' };
  assert.equal(data.page(group).total, 0);
  const edited = data.save(row.matchId, { ...row.journal, queue: 'party', note: 'Save me', favorite: true, tags: ['new'] });
  assert.equal(data.page(group).total, 1);
  assert.equal(data.page({ ...group, relation: 'teammate' }).total, 0);
  assert.deepEqual(data.read(row.matchId), edited);
  assert.throws(() => data.save(row.matchId, row.journal), /比赛笔记已更新/);
  assert.equal(createStudyDemo(new URLSearchParams('emptyStudy'), () => false).page({}).total, 0);
});

test('rating labels preserve true zero and missing values, format signed deltas without floating-point tails', () => {
  const { ratingLabel, eloLabel } = loadTs('../src/main/study/labels.ts');
  assert.equal(eloLabel(2008.7), '2,009');
  assert.equal(eloLabel(-3.126, true), '-3');
  assert.equal(eloLabel(null), '–');
  assert.equal(ratingLabel(null, true), '–');
  assert.equal(ratingLabel(0, true), '0');
  assert.equal(ratingLabel(-0.001, true), '0');
  assert.equal(ratingLabel(20.702300000000378, true), '+20.7');
  assert.equal(ratingLabel(-3.126, true), '-3.13');
  assert.equal(ratingLabel(2008.125), '2,008.13');
});
