import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { loadTs } from './load-ts.mjs';
import { createRequire } from 'node:module';
import vm from 'node:vm';
import ts from 'typescript';
import { compileScript, compileTemplate, parse } from '@vue/compiler-sfc';
import { createRenderer, h, nextTick, ref, shallowRef } from 'vue';

const require = createRequire(import.meta.url);
const vue = require('vue');
const i18n = loadTs('../src/i18n/vue.ts');
const reportRefresh = loadTs('../src/shared/report-refresh.ts');
const format = loadTs('../src/shared/format.ts');
const renderer = createRenderer({
  createComment: () => ({}), insert() {}, remove() {}, parentNode() {}, nextSibling() {},
});
const flush = async () => { await nextTick(); await Promise.resolve(); await nextTick(); };
function component(file, engine, extra = {}) {
  if (file === 'HistoryPanel') engine = { archivedReplay: shallowRef(null), ...engine };
  if (file === 'study/StudyExport') {
    engine = { useSnapshot: () => shallowRef(snapshotData()), ...engine };
    extra = { '../../shared/settings': { useRadarBaselines: () => shallowRef({}) },
      '../../shared/skins': loadTs('../src/shared/skins.ts'), ...extra };
  }
  const source = readFileSync(new URL(`../src/main/${file}.vue`, import.meta.url), 'utf8');
  const script = compileScript(parse(source).descriptor, { id: file }).content;
  const compiled = ts.transpileModule(script, { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } }).outputText;
  const exports = {};
  const modules = { './review': loadTs('../src/main/review.ts'), './study/filters': loadTs('../src/main/study/filters.ts'),
    './study/journal': loadTs('../src/main/study/journal.ts'), '../i18n/vue': i18n, '../shared/report-refresh': reportRefresh, '../shared/player-archive': loadTs('../src/shared/player-archive.ts'), ...extra };
  const composable = { ReportView: 'useMatchReplay', HistoryPanel: 'useHistoryReplayStatus', PlayerDetailView: 'player-fight-sync', PlayerFightArchive: 'player-fight-sync' }[file];
  if (composable) {
    const replay = {};
    const source = readFileSync(new URL(`../src/main/${composable}.ts`, import.meta.url), 'utf8');
    vm.runInNewContext(ts.transpileModule(source, {compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 }}).outputText,
      { exports: replay, require: id => id === 'vue' ? vue : id.endsWith('/i18n/vue') ? i18n : engine });
    modules[`./${composable}`] = replay;
  }
  vm.runInNewContext(compiled, { exports, require: id => id === 'vue' ? vue : id.endsWith('/engine') ? engine : id.endsWith('/format') ? format : (modules[id] ?? {}),
    location: { hash: "" }, getComputedStyle: () => ({ getPropertyValue: () => '#ffffff' }), document: { documentElement: {} },
    setTimeout, clearTimeout, window: { setTimeout, clearTimeout, matchMedia: () => ({ matches: false }) },
  });
  return { ...exports.default, render: () => null };
}
const snapshotData = () => ({ archive: { seq: 1, pending: 0, reportSeq: 0, recentReports: [], contextSeq: 0 }, current: { matchId: 456, phase: 'inGame' }, ui: {} });

test('the history toolbar opens the selected match file and ignores resolutions after switching matches', async () => {
  const selected = ref(1001);
  const requests = [], opened = [], imports = [];
  const toolbar = component('HistoryLogToolbar', {
    useSnapshot: () => shallowRef(snapshotData()), errorText: String,
    commands: {
      locateMatchFile: id => new Promise(resolve => requests.push({id, resolve})),
      revealFileLocation: path => { opened.push(path); },
      pickLogFiles: async () => [], importHistory: files => { imports.push(files); },
    },
  });
  const app = renderer.createApp({ render: () => h(toolbar, {matchId:selected.value}) });
  app.mount({});
  try {
    const state = app._instance.subTree.component.setupState;
    const first = state.reveal();
    selected.value = 1002;
    await flush();
    requests[0].resolve({kind:'gameLog', path:'old.log'}); await first;
    assert.deepEqual(opened, []);
    const second = state.reveal();
    assert.deepEqual(requests.map(r => r.id), [1001, 1002]);
    requests[1].resolve({kind:'report', path:'fight_1002.json'}); await second;
    assert.deepEqual(opened, ['fight_1002.json']);
    assert.match(state.message.text, /JSON/);
    await state.importLogs(true);
    assert.deepEqual(imports, []);
  } finally { app.unmount(); }
});

test('saving a note preserves edits made in flight and ignores completion on another player', async () => {
  const player = ref(101);
  const pending = [];
  const saved = new Map();
  const panel = component('PlayerDetailView', {
    useSnapshot: () => shallowRef(snapshotData()),
    commands: {
      setNote: (id, body) => new Promise(resolve => pending.push(() => { saved.set(id, body); resolve(); })),
      playerFights: async () => [],
      playerDetail: async id => ({ profile: {}, fetchedAt: Date.now(), note: { body: saved.get(id) ?? '' } }),
    },
  }, { '../shared/useNow': { useNow: () => ref(0) } });
  const app = renderer.createApp({ render: () => h(panel, { id: player.value }) });
  app.mount({});
  try {
    await flush();
    const state = app._instance.subTree.component.setupState;
    state.noteDraft = 'first';
    const first = state.saveNote();
    state.noteDraft = 'second';
    pending.shift()(); await first;
    assert.equal(state.noteDraft, 'second');
    assert.equal(state.noteDirty, true);
    assert.equal(state.noteMessage, null);
    const second = state.saveNote();
    player.value = 102; await flush();
    state.noteDraft = 'another player';
    pending.shift()(); await second;
    assert.equal(saved.get(101), 'second');
    assert.equal(state.noteDraft, 'another player');
    assert.equal(state.noteDirty, true);
    assert.equal(state.noteMessage, null);
    player.value = 101; await flush();
    assert.equal(state.noteDraft, 'second');
    assert.equal(state.noteDirty, false);
    player.value = 102; await flush();
    assert.equal(state.noteDraft, 'another player');
    assert.equal(state.noteDirty, true);
  } finally { app.unmount(); }
});

test('opening a player refreshes missing or day-old data once and keeps manual refresh available', async () => {
  const player = ref(101);
  const hit = ref(null);
  const snapshot = shallowRef(snapshotData());
  const profiles = new Map([[101, Date.now()], [102, Date.now() - 86_400_000]]);
  const requested = [], archived = [], summaries = [], saved = [], pending = new Map();
  const panel = component('PlayerDetailView', {
    useSnapshot: () => snapshot, errorText: String,
    commands: {
      playerDetail: async id => profiles.has(id) ? { profile: {}, fetchedAt: profiles.get(id) } : null,
      saveBatracePlayer: async entry => { saved.push(entry.id); },
      refreshPlayer: id => new Promise(resolve => {
        requested.push(id);
        pending.set(id, () => { profiles.set(id, Date.now()); resolve(); });
      }),
      syncPlayerFights: async (id, limit) => { archived.push([id, limit]); },
      lookupStrength: async id => { summaries.push(id); },
    },
  }, { '../shared/useNow': { useNow: () => ref(0) }, '../shared/player-display': { ratingMode: () => 'both', includesStrength: mode => mode === 'both' } });
  const mount = () => {
    const app = renderer.createApp({ render: () => h(panel, { id: player.value, searchHit: hit.value }) });
    app.mount({});
    return app;
  };
  let app = mount();
  try {
    await flush();
    hit.value = { id: 101 }; await flush();
    assert.deepEqual(saved, [101]);
    assert.deepEqual(requested, [], 'fresh local and online selections reuse the cached profile');
    player.value = 102; hit.value = null; await flush();
    assert.deepEqual(requested, [102]);
    snapshot.value = { ...snapshot.value, archive: { seq: 2 } }; await flush();
    app.unmount(); app = mount(); await flush();
    assert.deepEqual(requested, [102], 'reopening joins the same pending refresh');
    pending.get(102)(); await flush();
    player.value = 103; await flush();
    assert.deepEqual(requested, [102, 103]);
    pending.get(103)(); await flush();
    player.value = 102; await flush();
    assert.deepEqual(requested, [102, 103], 'successful refresh updates the freshness window');
    const manual = app._instance.subTree.component.setupState.refresh(102);
    pending.get(102)(); await manual;
    assert.deepEqual(archived, [[102, 20]], 'the manual refresh includes reports; automatic archive freshness belongs to the archive view');
    assert.deepEqual(summaries, [102, 103, 102]);
  } finally { app.unmount(); }
});

test('large co-player lists keep every row in order, clamp after refresh and reset on player changes', async () => {
  const player = ref(101);
  const peers = Array.from({ length: 5003 }, (_, i) => ({ id: 9000 - i, name: null, games: 3 }));
  let count = peers.length;
  const panel = component('PlayerDetailView', {
    useSnapshot: () => shallowRef(snapshotData()),
    commands: { playerDetail: async () => ({ profile: {}, fetchedAt: Date.now(), coPlayers: peers.slice(0, count) }) },
  }, { '../shared/useNow': { useNow: () => ref(0) } });
  const app = renderer.createApp({ render: () => h(panel, { id: player.value }) });
  app.mount({});
  try {
    await flush();
    const state = app._instance.subTree.component.setupState;
    assert.ok(state.visibleCoPlayers?.length >= 30 && state.visibleCoPlayers.length <= 100, 'render only the first few dozen rows');
    const ids = [];
    for (let page = 1; page <= state.coPlayerPages; page++) {
      state.coPlayerPage = page;
      ids.push(...state.visibleCoPlayers.map(p => p.id));
    }
    assert.deepEqual(ids, peers.map(p => p.id));
    count = 105;
    await state.load();
    await flush();
    assert.equal(state.visibleCoPlayers.at(-1).id, peers[104].id);
    player.value = 102;
    await flush();
    assert.equal(state.visibleCoPlayers[0].id, peers[0].id);
  } finally { app.unmount(); }
});

test('profile reloads coalesce and ignore reports for other players and pending-only updates', async () => {
  const snapshot = shallowRef(snapshotData());
  let loads = 0;
  const panel = component('PlayerDetailView', { useSnapshot: () => snapshot, commands: {
    playerDetail: async () => { loads++; return { profile: {}, fetchedAt: Date.now() }; },
  } }, { '../shared/useNow': { useNow: () => ref(0) }, '../shared/player-display': { ratingMode: () => 'strength', includesStrength: mode => mode === 'strength' } });
  const app = renderer.createApp({ render: () => h(panel, { id: 101 }) });
  app.mount({});
  const archive = async (seq, revisions, resetSeq = 0) => {
    snapshot.value = { ...snapshot.value, archive: { seq, playerRevisions: revisions, resetSeq } };
    await flush();
  };
  const settle = () => new Promise(r => setTimeout(r, 400));
  try {
    await flush();
    await archive(2, {});
    await archive(3, { 202: 3 });
    await settle();
    assert.equal(loads, 1);
    await archive(4, { 101: 4 });
    await archive(5, { 101: 5 });
    await archive(6, { 101: 5, 202: 6 });
    await settle();
    assert.equal(loads, 2);
    await archive(7, {}, 7);
    await settle();
    assert.equal(loads, 3, 'an import or new catalog refreshes the profile');
  } finally { app.unmount(); }
});

test('recent reports retry independently while the archive is visible and respect the saved deadline', async () => {
  const visible = ref(true);
  const snapshot = shallowRef(snapshotData());
  let sync = { completedAt: null, retryAt: null };
  const requests = [];
  const panel = component('PlayerFightArchive', {
    useSnapshot: () => snapshot, errorText: String, commands: {
      playerFights: async () => ({ sync, fights: [], hasSyncedFights: false, lastQueriedAt: null }),
      syncPlayerFights: async (id, limit) => {
        requests.push([id, limit]);
        if (requests.length === 1) {
          sync = { completedAt: null, retryAt: Date.now() + 200 };
          throw new Error('limited');
        }
        sync = { completedAt: Date.now(), retryAt: null };
      },
    },
  });
  const app = renderer.createApp({ render: () => h(panel, { id: 101, encounters: [], pageActive: visible.value,
    fights: [], ready: false, hasSynced: false }) });
  app.mount({});
  try {
    await flush(); await flush();
    assert.deepEqual(requests, [[101, 20]]);
    visible.value = false; await flush();
    await new Promise(r => setTimeout(r, 250));
    assert.equal(requests.length, 1);
    // The initial read also honors an upcoming deadline when returning to the page.
    sync.retryAt = Date.now() + 120;
    visible.value = true; await flush();
    assert.equal(requests.length, 1);
    await new Promise(r => setTimeout(r, 180));
    assert.deepEqual(requests, [[101, 20], [101, 20]]);
    visible.value = false; await flush(); visible.value = true; await flush();
    assert.equal(requests.length, 2, 'a successful recent-history sync stays fresh');
  } finally { app.unmount(); }
});

function historyNavigation(query = '', selectedMatch = ref(null)) {
  const directMatch = ref(false);
  return {
    selectedMatch, selectMatch(id, direct) { selectedMatch.value = id; directMatch.value = direct; },
    historyComparison: shallowRef(null), historyFilter: shallowRef({ query }), historyPlayer: ref(null), historyQuery: ref(query),
    historyLimit: ref(100), historyPageSize: 100, historyExpanded: ref(false), historyScroll: ref(0), directMatch,
  };
}
function studyPage(rows, total = rows.length) {
  return { rows, total, totals: { total }, filter: {}, facets: {} };
}

test('history opens missing numeric IDs explicitly and keeps text and known matches local', async () => {
  for (const [term, local, expected] of [['Cypress',[],[]], ['0',[],[]], ['9007199254740992',[],[]], ['51',[{matchId:51,report:{state:'ready'}}],[]], [' 52 ',[],[52]]]) {
    const selectedMatch = ref(null), calls = [];
    const history = component('HistoryPanel', {useSnapshot:()=>shallowRef(snapshotData()),errorText:String,commands:{
      studyPage:async()=>studyPage(local), lookupMatchReport:async id=>{calls.push(id);}
    }},{'./navigation':historyNavigation(term, selectedMatch)});
    const app=renderer.createApp(history); app.mount({});
    try {
      await flush(); const state=app._instance.setupState;
      assert.deepEqual(calls,[]); await state.lookup(); await state.load();
      assert.deepEqual(calls,expected); if(expected.length) assert.equal(selectedMatch.value,52);
    } finally {app.unmount();}
  }
});

test('history changes invalidate delayed lookup and paging, even when a previous result resolves last', async () => {
  const nav = historyNavigation('124');
  const snapshot = shallowRef(snapshotData());
  let open, older;
  const history = component('HistoryPanel', { useSnapshot: () => snapshot, errorText: String, commands: {
    studyPage: async filter => {
      if (filter.query === '124') return studyPage([]);
      if (filter.mode === 'ranked') await new Promise(r => { older = r; });
      return studyPage([{ matchId: filter.mode === 'ranked' ? 11 : 22, report: { state: 'ready' } }], 321);
    },
    lookupMatchReport: () => new Promise(r => { open = r; }),
  } }, { './navigation': nav });
  const app = renderer.createApp(history); app.mount({});
  try {
    await flush();
    const state = app._instance.setupState;
    const pending = state.lookup();
    nav.historyFilter.value = { mode: 'ranked' };
    await nextTick();
    const first = state.load();
    nav.historyFilter.value = { mode: 'custom' };
    await nextTick();
    await state.load();
    older(); open(); await first; await pending;
    assert.equal(state.selectedRow.matchId, 22);
    assert.equal(state.rows.length, 1);
    assert.equal(state.page.totals.total, 321);
    assert.equal(state.exhausted, false);
  } finally { app.unmount(); }
});

// Compile the actual parent templates. Only mount the requested export child: the
// history list directives and career charts need a real browser and are unrelated here.
for (const [parent, target] of [['HistoryPanel', 'scope'], ['CareerPanel', 'scope'], ['CareerPanel', 'career']]) {
  test(parent + ' keeps the open ' + target + ' export on a 1 → 0 → 1 refresh', async () => {
    const source = readFileSync(new URL('../src/main/' + parent + '.vue', import.meta.url), 'utf8');
    const { descriptor } = parse(source);
    const { bindings } = compileScript(descriptor, { id: parent });
    const { code } = compileTemplate({ id: parent, filename: parent + '.vue', source: descriptor.template.content,
      compilerOptions: { bindingMetadata: bindings } });
    const exports = {};
    vm.runInNewContext(ts.transpileModule(code, { compilerOptions: {
      module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022,
    } }).outputText, { exports, require: () => vue });
    const child = component('study/StudyExport', { commands: {} }, { '../../i18n/vue': i18n });
    const total = ref(1), filter = { personal: true, accountId: 777 };
    const getExport = node => {
      if (node?.type === child && node.props[target]) return node;
      if (Array.isArray(node?.children)) {
        for (const item of node.children) {
          const found = getExport(item);
          if (found) return found;
        }
      }
    };
    const app = renderer.createApp({ render() {
      const totals = { total: total.value };
      const fields = { tr: i18n.tr, StudyExport: child, page: { filter, ...totals, totals },
        summary: { filter, totals }, totals, view: { accountId: 777 }, accounts: [], periods: [],
        criteria: [], rows: [], historyFilter: filter, StudyFilters: {}, StudySummary: {}, HistoryLogToolbar: {} };
      return getExport(exports.render(fields, [], {}, fields)) ?? null;
    } });
    app.mount({});
    try {
      const state = app._instance.subTree.component.setupState;
      state.dialog = { open: true, close() { this.open = false; } };
      total.value = 0; await flush();
      assert.equal(state.dialog.open, true, 'same filter must not dismiss the dialog');
      assert.equal(state.total, 0);
      total.value = 1; await flush();
      assert.equal(state.total, 1);
      assert.equal(state.dialog.open, true);
    } finally { app.unmount(); }
  });
}

test('unchanged background refreshes preserve the export dialog and in-flight save; new scopes invalidate it', async () => {
  const scope = shallowRef({ filter: { personal: true, accountId: 777, mode: 'ranked' }, total: 1 });
  const disabled = ref(false);
  const pending = [], saved = [];
  const exporter = component('study/StudyExport', { commands: {
    studyExport: () => new Promise(resolve => pending.push(resolve)),
  } }, {
    '../../i18n': loadTs('../src/i18n/index.ts'), '../../i18n/vue': i18n, './export': loadTs('../src/main/study/export.ts'),
    './save': { saveLocal: async (kind, text) => { saved.push({ kind, text }); return 'saved'; } },
  });
  const app = renderer.createApp({ render: () => h(exporter, { scope: scope.value, disabled: disabled.value }) });
  app.mount({});
  const row = loadTs('../src/dev/study.ts').createStudyDemo(new URLSearchParams(), () => false)
    .page({ matchId: 8999557 }).rows[0];
  try {
    const state = app._instance.subTree.component.setupState;
    state.dialog = { open: false, showModal() { this.open = true; }, close() { this.open = false; } };
    await state.show();
    const first = state.save();
    disabled.value = true; await flush();
    scope.value = structuredClone(scope.value);
    disabled.value = false; await flush();
    assert.equal(state.dialog.open, true);
    pending.shift()([{ ...row, selfId: 777 }]); await first;
    assert.equal(state.result, 'saved');
    assert.equal(saved.length, 1);
    const outdated = state.save();
    scope.value = { ...scope.value, total: 0 }; await flush();
    assert.equal(state.dialog.open, true);
    pending.shift()([{ ...row, selfId: 777 }]); await outdated;
    assert.equal(saved.length, 1, 'do not download an obsolete CSV after the last match disappears');
    scope.value = { ...scope.value, total: 1 }; await flush();
    const stale = state.save();
    scope.value = { ...scope.value, filter: { ...scope.value.filter, accountId: 888 } }; await flush();
    assert.equal(state.dialog.open, false);
    pending.shift()([{ ...row, selfId: 777 }]); await stale;
    assert.equal(saved.length, 1);
    await state.show();
    scope.value = { ...scope.value, filter: { ...scope.value.filter, map: 'Lake' } }; await flush();
    assert.equal(state.dialog.open, false);
  } finally { app.unmount(); }
});

test('default account changes clear export scope, comparison and old perspective before replacement rows arrive', async () => {
  const nav = historyNavigation();
  nav.historyFilter.value = { personal: true };
  const snapshot = shallowRef({ ...snapshotData(), selfId: 17 });
  let finish;
  const history = component('HistoryPanel', { useSnapshot: () => snapshot, commands: {
    studyPage: async () => {
      const selfId = snapshot.value.selfId;
      if (selfId === 18) await new Promise(resolve => { finish = resolve; });
      return { ...studyPage([{ matchId: 55, selfId, report: { state: 'ready' } }]),
        filter: { personal: true, accountId: selfId } };
    },
  } }, { './navigation': nav });
  const app = renderer.createApp(history); app.mount({});
  try {
    await flush();
    const state = app._instance.setupState;
    nav.historyComparison.value = { accountId: 17, matchId: 55 };
    assert.equal(state.reportRow.selfId, 17);
    snapshot.value = { ...snapshot.value, selfId: 18 };
    await flush();
    assert.equal(state.page, null);
    assert.equal(state.reportRow, null);
    assert.equal(nav.historyComparison.value, null);
    finish(); await flush();
    assert.equal(state.reportRow.selfId, 18);
  } finally { app.unmount(); }
});

test('history back restores the previous page count, including after a shorter filter', async () => {
  const nav = historyNavigation();
  const rows = Array.from({length: 207}, (_, i) => ({ matchId: i + 1, report: { state: 'ready' } }));
  const history = component('HistoryPanel', { useSnapshot: () => shallowRef(snapshotData()), errorText: String, commands: {
    studyPage: async (filter, limit, offset) => studyPage(rows.slice(offset, offset + limit), rows.length),
  } }, { './navigation': nav });
  const app = renderer.createApp(history); app.mount({});
  try {
    const state = app._instance.setupState;
    await flush();
    nav.historyLimit.value = 200;
    nav.historyFilter.value = { outcome: 'draw' };
    nav.selectedMatch.value = 143;
    await nextTick(); await state.load();
    assert.equal(state.selectedRow.matchId, 143);
    assert.equal(state.rows.length, 200);
    nav.selectedMatch.value = 4;
    nav.historyLimit.value = 100;
    await flush();
    assert.equal(state.rows.length, 100);
    assert.equal(state.selectedRow.matchId, 4);
  } finally { app.unmount(); }
});

test('saving timeline height or receiving a profile snapshot does not reload match history', async () => {
  const snapshot = shallowRef(snapshotData());
  let loads = 0;
  const history = component('HistoryPanel', { useSnapshot: () => snapshot, commands: {
    studyPage: async () => { loads++; return studyPage([{ matchId: 123, report: { state: 'ready' } }]); },
  } }, { './navigation': historyNavigation() });
  const app = renderer.createApp(history);
  app.mount({});
  try {
    await flush();
    assert.equal(loads, 1);
    snapshot.value = { ...structuredClone(snapshot.value), ui: { 'ui.sortie': { height: 920 } } };
    await flush();
    snapshot.value = structuredClone(snapshot.value);
    await flush();
    assert.equal(loads, 1);
    snapshot.value = { ...snapshot.value, archive: { seq: 2, pending: 0 } };
    await flush();
    assert.equal(loads, 2);
    snapshot.value = { ...snapshot.value, current: { matchId: 456, phase: 'ended' } };
    await flush();
    assert.equal(loads, 3);
  } finally { app.unmount(); }
});

test('study row or explicit player determines the report and observer even with stale report team and map', async () => {
  const calls = [], perspective = ref(undefined);
  const row = { matchId: 771, selfId: 313, selfTeam: 'bravo', map: 'Lake', report: { state: 'ready' } };
  const report = component('ReportView', { useSnapshot: () => shallowRef({ ...snapshotData(), selfId: 994 }),
    archivedReplay: shallowRef(null), errorText: String, commands: {
      matchReport: async () => ({ selfId: 914, selfTeam: 'alpha', map: 'Other', analysis: { winner: 'bravo',
        players: [{ id: 313, team: 'bravo', units: [] }, { id: 321, team: 'alpha', units: [] }] } }),
      matchDestructions: async () => null, hasMatchReplay: async () => false,
    } }, { './navigation': { openReplay: target => calls.push(target) },
      './report-chart': { useReportPalette: () => ({ palette: ref({}), customEnabled: ref(false) }) },
      '../shared/usePlayerValues': { usePlayerValues: () => ref({}) },
      '../shared/usePlayerRatings': { usePlayerRatings: () => ref({}) } });
  const app = renderer.createApp({ render: () => h(report, { id: 771, row, perspectiveId: perspective.value }) });
  app.mount({});
  try {
    await flush();
    const state = app._instance.subTree.component.setupState;
    assert.equal(state.result, '胜');
    state.reviewEvent(44);
    assert.equal(calls.length, 0, 'missing replay does not navigate');
    state.playReplay();
    perspective.value = 321;
    await flush();
    assert.equal(state.result, '负');
    state.playReplay();
    assert.deepEqual(calls.map(t => [t.id, t.selfId, t.observer, t.team, t.map]),
      [[771, 313, 313, 'bravo', 'Lake'], [771, 313, 321, 'alpha', 'Lake']]);
    state.replayAvailable = true;
    state.reviewEvent(null);
    state.reviewEvent(27);
    state.playReplay(27);
    assert.deepEqual(calls.map(t => [t.observer, t.atSeconds]),
      [[313, undefined], [321, undefined], [321, 17], [321, 27]]);
  } finally { app.unmount(); }
});

test('bookmark conflict keeps the captured draft, merges on explicit retry and exports only saved notes', async () => {
  const files = [];
  let journal = { revision: 1, favorite: false, note: 'first', queue: 'unknown', tags: [], bookmarks: [] };
  const panel = component('ReplayNotes', { commands: {
    matchJournal: async () => journal,
    saveMatchJournal: async (_, patch) => {
      if (patch.revision !== journal.revision) throw Error('比赛笔记已更新，请重新读取后再保存');
      return journal = { ...patch, revision: 3 };
    },
  } }, { './study/save': { saveLocal: async (...args) => { files.push(args); return 'saved'; } } });
  const app = renderer.createApp(panel, { id: 729, available: true, capture: () => 27 });
  app.mount({});
  try {
    await flush();
    const state = app._instance.setupState;
    state.mark();
    state.draft.note = 'my bookmark';
    journal = { ...journal, revision: 2, note: 'latest', bookmarks: [{ atSeconds: 10, note: 'earlier' }] };
    await state.save();
    assert.equal(state.editor.conflict, true);
    assert.equal(state.draft.note, 'my bookmark');
    await state.editor.refresh();
    await state.save();
    assert.equal(journal.note, 'latest');
    assert.deepEqual(Array.from(journal.bookmarks, b => [b.atSeconds, b.note]), [[10, 'earlier'], [27, 'my bookmark']]);
    assert.equal(files.length, 0);
    state.editor.draft.note = 'unsaved';
    await state.download();
    assert.equal(files[0][0], 'notes');
    assert.match(files[0][1], /latest[\s\S]*0:10.*earlier[\s\S]*0:27.*my bookmark/);
    assert.doesNotMatch(files[0][1], /unsaved/);
    state.editor.discard();
  } finally { app.unmount(); }
});

test('late manual report requests cannot overwrite the next report or disable its retry', async () => {
  const id = ref(352);
  let rejectOld;
  const report = component('ReportView', {
    useSnapshot: () => shallowRef(snapshotData()), archivedReplay: shallowRef(null), errorText: String, commands: {
      matchReport: async () => null, matchDestructions: async () => null, hasMatchReplay: async () => false,
      fetchReport: () => new Promise((_, reject) => { rejectOld = reject; }),
    } }, { './report-chart': { useReportPalette: () => ({ palette: ref({}), customEnabled: ref(false) }) },
      '../shared/usePlayerValues': { usePlayerValues: () => ref({}) },
      '../shared/usePlayerRatings': { usePlayerRatings: () => ref({}) } });
  const app = renderer.createApp({ render: () => h(report, { id: id.value }) });
  app.mount({});
  try {
    await flush();
    const state = app._instance.subTree.component.setupState;
    const old = state.requestNow();
    id.value = 353;
    await flush();
    assert.equal(state.requesting, false);
    rejectOld('old failure'); await old;
    assert.equal(state.failure, null);
  } finally { app.unmount(); }
});

test('scoped selection outside the loaded list keeps query and hides actions until account confirmation', async () => {
  const nav = historyNavigation('', ref(777));
  const original = { personal: true, accountId: 12, mode: 'ranked', query: 'Brook', favorite: true };
  nav.historyFilter.value = original;
  const target = { matchId: 777, report: { state: 'ready' }, selfTeam: 'alpha', selfId: 12 };
  const rows = Array.from({ length: 100 }, (_, i) => ({ ...target, matchId: i + 1 }));
  let release;
  const history = component('HistoryPanel', { useSnapshot: () => shallowRef(snapshotData()), errorText: String, commands: {
    studyPage: async (filter, limit) => {
      if (filter.matchId != null) {
        assert.deepEqual({ ...filter }, { ...original, matchId: 777 });
        assert.equal(limit, 1);
        return new Promise(resolve => { release = value => resolve(studyPage(value ? [target] : [])); });
      }
      return { filter, rows, total: 622 };
    },
  } }, { './navigation': nav });
  const app = renderer.createApp(history); app.mount({});
  try {
    await flush();
    const state = app._instance.setupState;
    assert.equal(state.reportId, null);
    release(true); await flush();
    assert.equal(state.reportRow.selfId, 12);
    assert.equal(state.reportId, 777);
    await state.load(); await flush();
    assert.equal(state.reportId, 777, 'refresh keeps the already confirmed report mounted');
    release(false); await flush();
    assert.equal(state.reportId, 1, 'missing exact row falls back to a matching game');
    nav.selectMatch(777);
    await flush();
    assert.equal(state.reportId, null);
    nav.selectMatch(2);
    release(true); await flush();
    assert.equal(state.reportRow.matchId, 2);
  } finally { app.unmount(); }
});

test('removing a scoped favorite clears its report; standalone lookup can still open an out-of-scope id', async () => {
  const nav = historyNavigation('', ref(777));
  nav.historyFilter.value = { personal: true, accountId: 12, favorite: true };
  let rows = [{ matchId: 777, report: { state: 'ready' }, selfId: 12 }];
  const history = component('HistoryPanel', { useSnapshot: () => shallowRef(snapshotData()), errorText: String, commands: {
    studyPage: async () => studyPage(rows),
  } }, { './navigation': nav });
  const app = renderer.createApp(history); app.mount({});
  try {
    const state = app._instance.setupState;
    await flush();
    assert.equal(state.reportId, 777);
    rows = [];
    await state.load(); await flush();
    assert.equal(nav.selectedMatch.value, null);
    assert.equal(state.reportId, null);
    nav.historyFilter.value = {};
    nav.selectMatch(888, true);
    await flush();
    assert.equal(state.reportId, 888);
    assert.equal(state.reportRow, null);
  } finally { app.unmount(); }
});

test('switching account with the same requested ID invalidates the delayed previous scope', async () => {
  const nav = historyNavigation('', ref(777));
  nav.historyFilter.value = { personal: true, accountId: 12, query: '777' };
  const replies = new Map();
  const history = component('HistoryPanel', { useSnapshot: () => shallowRef(snapshotData()), errorText: String, commands: {
    studyPage: async filter => {
      if (filter.matchId != null) return new Promise(resolve => replies.set(filter.accountId,
        () => resolve(studyPage([{ matchId: 777, selfId: filter.accountId, report: { state: 'ready' } }]))));
      return { filter, rows: Array.from({ length: 100 }, (_,i) => ({ matchId: i+1, report: { state: 'ready' } })), total: 602 };
    },
  } }, { './navigation': nav });
  const app = renderer.createApp(history); app.mount({});
  try {
    const state = app._instance.setupState;
    await flush();
    nav.historyFilter.value = { ...nav.historyFilter.value, accountId: 13 };
    await flush();
    replies.get(12)(); await flush();
    assert.equal(state.reportId, null);
    replies.get(13)(); await flush();
    assert.equal(state.reportRow.selfId, 13);
    assert.equal(state.reportId, 777);
  } finally { app.unmount(); }
});

test('same-match row refresh keeps the report mounted and its selection; a new match resets it', async () => {
  const snapshot = shallowRef(snapshotData());
  const row = ref({ matchId: 123, report: { state: 'ready' } });
  let loads = 0;
  let finishReveal;
  let finishAvailability;
  let failDownload = true;
  let downloads = 0;
  let localReads = 0;
  let localReplay = null;
  const revealedPaths = [];
  let finishOlderLoad;
  const archivedReplay = shallowRef(null);
  let listLoads = 0;
  let finishList;
  const report = component('ReportView', { useSnapshot: () => snapshot, archivedReplay, errorText: String, commands: {
    matchReport: async id => {
      loads++;
      if (loads === 2) await new Promise(resolve => { finishOlderLoad = resolve; });
      return { analysis: { matchId: id } };
    },
    matchDestructions: async id => {
      listLoads++;
      if (listLoads === 3) await new Promise(resolve => { finishList = resolve; });
      return {matchId:id, players:[], deathCount:2, updatedUnitValues:listLoads === 5};
    },
    hasMatchReplay: id => id === 123 ? new Promise(resolve => { finishAvailability = resolve; }) : Promise.resolve(false),
    downloadReplayFile: async id => {
      downloads++;
      if (failDownload) throw '下载失败';
      archivedReplay.value = { matchId: id };
    },
    matchReplay: async id => {
      localReads++;
      if (id === 123) await new Promise(resolve => { finishReveal = resolve; });
      return localReplay;
    },
    revealFileLocation: async path => { revealedPaths.push(path); },
  } }, { './report-chart': { useReportPalette: () => ({ palette: ref({}), customEnabled: ref(false) }) },
    '../shared/usePlayerValues': { usePlayerValues: () => ref({}) },
    '../shared/usePlayerRatings': { usePlayerRatings: () => ref({}) } });
  const app = renderer.createApp({ render: () => h(report, { id: row.value?.matchId ?? 123, row: row.value }) });
  app.mount({});
  try {
    await flush();
    const state = app._instance.subTree.component.setupState;
    const initialView = state.view;
    row.value = null;
    await flush();
    row.value = { matchId: 123, report: { state: 'ready' } };
    await flush();
    assert.equal(loads, 1, 'temporarily absent list metadata must not restart the same report');
    assert.equal(state.destructions.deathCount, 2);
    assert.equal(localReads, 0);
    assert.equal(state.replay, null);
    state.selectedRange = [60, 600];
    state.expanded = 999;
    row.value = structuredClone({ matchId: 123, report: { state: 'ready' } });
    await flush();
    assert.equal(loads, 1);
    assert.equal(state.view, initialView);
    assert.deepEqual(state.selectedRange, [60, 600]);
    assert.equal(state.expanded, 999);
    for (let seq = 2; seq <= 21; seq++) {
      snapshot.value = { ...snapshot.value, archive: { seq, contextSeq: 0, reportSeq: seq - 1, recentReports: [999] } };
      await flush();
    }
    assert.equal(loads, 1, 'unrelated reports leave the selected match alone');
    assert.equal(listLoads, 1);
    snapshot.value = { ...snapshot.value, archive: { seq: 22, contextSeq: 0, reportSeq: 20, recentReports: [999] } };
    await flush();
    assert.equal(loads, 1, 'a queue retry leaves the report alone');
    snapshot.value = { ...snapshot.value, archive: { seq: 24, contextSeq: 0, reportSeq: 22, recentReports: [123, 999] } };
    await flush();
    assert.equal(loads, 2);
    assert.deepEqual(state.selectedRange, [60, 600]);
    archivedReplay.value = { matchId: 123 };
    await flush();
    finishAvailability(false);
    await flush();
    assert.equal(state.replayAvailable, true, 'an archived file takes precedence over an older probe');
    assert.equal(loads, 3);
    assert.deepEqual(state.selectedRange, [60, 600]);
    const viewWithReplay = state.view;
    finishOlderLoad();
    await flush();
    assert.equal(state.view, viewWithReplay);
    const reveal = state.revealReplay();
    row.value = { matchId: 124, report: { state: 'ready' } };
    await flush();
    finishReveal();
    await reveal;
    archivedReplay.value = { matchId: 123 };
    await flush();
    assert.equal(state.replay, null);
    assert.equal(state.replayAvailable, false, 'another match has its own file status');
    finishList(); await flush();
    assert.equal(listLoads, 4);
    assert.equal(state.destructions.matchId, 124);
    assert.equal(loads, 4);
    assert.equal(state.selectedRange, null);
    assert.equal(state.expanded, null);
    assert.equal(state.view.analysis.matchId, 124);
    await state.loadDestructions(); await flush();
    assert.equal(loads, 5, 'newly archived unit prices refresh the report');
    assert.equal(listLoads, 5, 'refreshing prices does not fetch metadata again');
    snapshot.value = { ...snapshot.value, archive: { ...snapshot.value.archive, contextSeq: 1 } };
    await flush();
    assert.equal(loads, 6, 'catalog change refreshes local analysis');
    assert.equal(listLoads, 5, 'catalog change does not reload destruction metadata');
    await state.revealReplay();
    assert.equal(state.replayError, '本机未找到本场回放。');
    assert.deepEqual(revealedPaths, []);
    await state.downloadReplay();
    assert.equal(state.replayAvailable, false);
    assert.equal(state.replayBusy, '');
    assert.equal(state.replayError, '下载失败');
    failDownload = false;
    await Promise.all([state.downloadReplay(), state.downloadReplay()]);
    assert.equal(downloads, 2, 'one failed download and one successful retry');
    assert.equal(state.replayAvailable, true);
    assert.equal(state.replayError, '');
    localReplay = { matchId: 124, players: [], path: '124.replay.zip' };
    await state.revealReplay();
    assert.deepEqual(revealedPaths, ['124.replay.zip']);
  } finally { app.unmount(); }
});

test('replay page opens the embedded file ID and ignores stale reads and downloads', async () => {
  const selectedReplay = shallowRef({ id: 10, observer: 123 });
  const reads = [], downloads = [], picks = [];
  const pending = calls => new Promise((resolve, reject) => calls.push({resolve, reject}));
  const panel = component('ReplayPanel', {
    useSnapshot: () => shallowRef({ selfId: 456 }), errorText: String,
    commands: {
      replayScene: id => { assert.equal(id, selectedReplay.value.id); return pending(reads); },
      replayLabelColors: async () => null,
      downloadReplay: id => { assert.equal(id, selectedReplay.value.id); return pending(downloads); },
      importReplay: (...args) => { assert.equal(args.length, 0); return pending(picks); },
    },
  }, {
    './navigation': { currentTab: ref('replay'), selectedReplay, openReplay: target => { selectedReplay.value = target; } },
    './report-chart': { useReportPalette: () => ({ palette: ref({}), customEnabled: ref(false) }) },
    '../shared/settings': { useSetting: () => ref({ source: 'game', code: '' }) },
  });
  const app = renderer.createApp(panel);
  app.mount({});
  try {
    const state = app._instance.setupState;
    assert.equal(state.observer, 123);
    selectedReplay.value = { id: 20 };
    reads[1].resolve(null); reads[0].resolve({ match: 10 });
    await flush();
    assert.equal(state.scene, null);
    const stale = state.openFile('download');
    selectedReplay.value = { id: 30 };
    reads[2].resolve(null); downloads[0].resolve({ match: 20 }); await stale;
    assert.equal(state.scene, null);
    const play = state.openFile('download');
    downloads[1].resolve({ match: 30 }); await play;
    assert.equal(state.scene.match, 30);
    const cancel = state.openFile('file'); picks[0].resolve(null); await cancel;
    const invalid = state.openFile('file'); picks[1].reject('invalid ZIP'); await invalid;
    assert.equal(state.error, 'invalid ZIP');
    assert.equal(state.scene.match, 30);
    const imported = state.openFile('file'); picks[2].resolve({ match: 40 }); await imported;
    assert.equal(state.error, '');
    assert.equal(selectedReplay.value.id, 40);
    assert.equal(state.scene.match, 40);
    assert.equal(state.observer, 456);
    assert.equal(reads.length, 3, 'a newly imported scene is already decoded');
  } finally { app.unmount(); }
});

test('replay uses the selected color source and discards stale game settings', async () => {
  const selectedReplay = shallowRef({ id: 10 });
  const code = 'Zv8A3NzcUP+WALaSYuD/AEu9rjsC/11dugBK/1neiwCt';
  const replayColors = loadTs('../src/replay/label-colors.ts');
  const palette = replayColors.parseReplayLabelCode(code);
  const settings = ref({ source: 'game', code: '' });
  const reads = [];
  const teams = { alpha: '#123456', bravo: '#ABCDEF' };
  const panel = component('ReplayPanel', {
    useSnapshot: () => shallowRef({ selfId: 10 }), errorText: String,
    commands: {
      replayScene: async id => ({ match: id, players: [] }),
      replayLabelColors: () => new Promise(resolve => reads.push(resolve)),
    },
  }, {
    './navigation': { currentTab: ref('replay'), selectedReplay },
    './report-chart': { colors: ref(teams), useReportPalette: () => ({ palette: ref({}), customEnabled: ref(false) }) },
    '../shared/report-player-colors': loadTs('../src/shared/report-player-colors.ts'),
    '../replay/label-colors': replayColors,
    '../shared/settings': { useSetting: () => settings },
  });
  const app = renderer.createApp(panel);
  app.mount({});
  try {
    await flush();
    const state = app._instance.setupState;
    assert.equal(state.mapPalette.playerColors, undefined);
    reads[0](palette);
    await flush();
    assert.equal(state.mapPalette.playerColors, palette);
    assert.deepEqual({ ...state.mapPalette.teams }, teams);

    selectedReplay.value = { id: 11 };
    await flush();
    assert.equal(state.mapPalette.playerColors, undefined);
    settings.value = { source: 'import', code };
    await flush();
    reads[1]({ ...palette, self: '#000000' });
    await flush();
    assert.deepEqual(state.mapPalette.playerColors, palette);
    settings.value = { source: 'import', code: 'invalid' };
    assert.equal(state.mapPalette.playerColors, undefined);
    settings.value = { source: 'bax', code };
    assert.equal(state.mapPalette.playerColors, undefined);
  } finally { app.unmount(); }
});

test('an invalid replay color import leaves the saved source and code intact', async () => {
  const code = 'Zv8A3NzcUP+WALaSYuD/AEu9rjsC/11dugBK/1neiwCt';
  const settings = ref({ source: 'game', code: '' });
  const saves = [];
  const panel = component('ReplayColorSettings', {
    useSnapshot: () => shallowRef(snapshotData()), errorText: String,
  }, {
    '../replay/label-colors': loadTs('../src/replay/label-colors.ts'),
    '../shared/settings': {
      useSetting: () => settings,
      saveSetting: async (current, key, patch) => {
        assert.equal(key, 'ui.replayLabelColors');
        saves.push(patch);
        settings.value = { ...current, ...patch };
      },
    },
  });
  const app = renderer.createApp(panel);
  app.mount({});
  try {
    const state = app._instance.setupState;
    await state.selectSource({ target: { value: 'import' } });
    state.code = 'invalid';
    state.importColors();
    assert.equal(saves.length, 0);
    assert.equal(settings.value.source, 'game');
    assert.match(state.failure, /11/);
    state.code = ` ${code} `;
    state.importColors();
    await flush();
    assert.deepEqual({ ...settings.value }, { source: 'import', code });
    assert.equal(state.failure, '');
  } finally { app.unmount(); }
});

test('history refresh keeps all requested pages when it overtakes an outstanding load', async () => {
  const snapshot = shallowRef(snapshotData());
  const archivedReplay = shallowRef(null);
  const selectedMatch = ref(null);
  const source = Array.from({ length: 650 }, (_, matchId) => ({ matchId, report: { state: 'ready' } }));
  let hold = false;
  let release;
  const history = component('HistoryPanel', { useSnapshot: () => snapshot, archivedReplay, commands: {
    studyPage: async (filter, limit, offset) => {
      assert.ok(limit <= 500);
      if (filter.matchId != null) return studyPage(source.filter(row => row.matchId === filter.matchId));
      const page = source.slice(offset, offset + limit);
      if (hold) { hold = false; await new Promise(resolve => { release = resolve; }); }
      return studyPage(page, source.length);
    },
  } }, { './navigation': historyNavigation('', selectedMatch) });
  const app = renderer.createApp(history);
  app.mount({});
  try {
    await flush();
    const state = app._instance.setupState;
    assert.equal(state.reportText(source[0]), '有战报');
    archivedReplay.value = { matchId: source[0].matchId };
    assert.equal(state.reportText(source[0]), '有回放');
    assert.equal(state.reportText(source[1]), '有战报');
    assert.equal(state.reportText({ ...source[0], report: { state: 'cancelled' } }), '取消');
    for (let i = 1; i < 5; ++i) await state.load(true);
    selectedMatch.value = 550;
    hold = true;
    const more = state.load(true);
    source.unshift({ matchId: 999, report: { state: 'ready' } });
    snapshot.value = { ...snapshot.value, archive: { seq: 2 } };
    await flush();
    release(); await more;
    assert.equal(state.rows.length, 600);
    assert.equal(state.rows[0].matchId, 999);
    assert.equal(state.selectedRow.matchId, 550);
    await state.load(true);
    assert.equal(state.rows.length, 651);
    assert.equal(state.exhausted, true);
  } finally { app.unmount(); }
});

test('auto calibration shows progress, pending save, repeated results and failures at the action', async () => {
  let done;
  const panel = component('RadarBaselineSettings', {
    useSnapshot: () => shallowRef(snapshotData()), errorText: String,
    commands: { radarDistributions: () => new Promise((resolve, reject) => { done = { resolve, reject }; }) },
  }, { '../shared/player-analysis': loadTs('../src/shared/player-analysis.ts'),
    '../shared/settings': { useRadarBaselines: () => ref({}) } });
  const app = renderer.createApp(panel);
  app.mount({});
  try {
    const state = app._instance.setupState;
    const data = { recon: { values: [1, 5, 9] } };
    const first = state.autoCalibrate();
    assert.match(state.message, /正在.*校准/);
    done.resolve(data); await first;
    assert.match(state.message, /1.*12.*保存基准/);
    assert.equal(state.changed, true);
    const again = state.autoCalibrate();
    done.resolve(data); await again;
    assert.match(state.message, /未变化.*保存基准/);
    const failed = state.autoCalibrate();
    done.reject('busy'); await failed;
    assert.match(state.message, /busy/);
    assert.equal(state.failed, true);
    const empty = state.autoCalibrate();
    done.resolve({}); await empty;
    assert.match(state.message, /样本/);
    assert.equal(state.failed, false);
  } finally { app.unmount(); }
});

test('player batches read only newly visible or invalidated IDs, including missing stats', async () => {
  const snapshot = shallowRef({ archive: { seq: 1, resetSeq: 0, playerRevisions: {} } });
  const ids = ref([2,1,1]), career = ref(0), calls = [];
  let hold;
  const exports = {};
  const source = readFileSync(new URL('../src/shared/usePlayerValues.ts', import.meta.url), 'utf8');
  vm.runInNewContext(ts.transpileModule(source, { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } }).outputText,
    { exports, require: id => id === 'vue' ? vue : id === './engine' ? { useSnapshot: () => snapshot } : loadTs('../src/shared/player-archive.ts') });
  const scope = vue.effectScope();
  const values = scope.run(() => exports.usePlayerValues(() => ids.value, async batch => {
    calls.push([...batch]);
    const n = calls.length;
    if (hold) await hold;
    return Object.fromEntries(batch.filter(id => id !== 2).map(id => [id, n]));
  }, () => career.value));
  try {
    await flush();
    snapshot.value = { archive: { seq: 2, resetSeq: 0, playerRevisions: { 3: 2 } } };
    await flush();
    assert.deepEqual(calls, [[1,2]]);
    ids.value = [1,2,3]; await flush();
    snapshot.value = { archive: { seq: 3, resetSeq: 0, playerRevisions: { 1: 3, 3: 2 } } };
    await flush();
    assert.deepEqual(calls, [[1,2],[3],[1]]);
    assert.deepEqual({ ...values.value }, { 1: 3, 3: 2 });
    ids.value = [1,2]; await flush();
    assert.deepEqual({ ...values.value }, { 1: 3 });
    career.value++; await flush();
    snapshot.value = { archive: { seq: 4, resetSeq: 4, playerRevisions: {} } };
    await flush();
    assert.deepEqual(calls.slice(3), [[1,2],[1,2]]);

    let release;
    hold = new Promise(resolve => { release = resolve; });
    ids.value = [1, 3, 4, 5]; await flush();
    hold = null;
    ids.value = [1, 3, 4]; await flush();
    snapshot.value = { archive: { seq: 5, resetSeq: 4, playerRevisions: { 3: 5 } } };
    await flush();
    release(); await flush();
    assert.deepEqual(calls.slice(5), [[3,4,5],[3]]);
    assert.deepEqual({ ...values.value }, { 1: 5, 3: 7, 4: 6 }, 'late batch only fills the still-current player');
  } finally { scope.stop(); }
});

test('report focus follows the match, keeps sharing personal, and discards stale account baselines', async () => {
  const row = ref({matchId: 771, selfId: 1, report: {state:'ready'}});
  const pending = [];
  const report = component('ReportView', {
    useSnapshot: () => shallowRef(snapshotData()), archivedReplay: shallowRef(null), errorText: String, commands: {
      matchReport: async matchId => ({matchId, mode: matchId === 771 ? 'ranked' : 'custom', analysis: {
        matchId, winner:'alpha', durationSecs:1800, players:[1,2].map(id => ({
          id, team:id === 1 ? 'alpha' : 'bravo', oldRating:1500, newRating:1520, units:[], sorties:1,
          composition:[{class:'tank',count:1,value:400},{class:'other',count:1,value:600}],
          destructionScore:1000*id, lossesScore:0, spawnedScore:6000, deployedValue:3000, objectives:null,
        })),
      }}),
      careerSummary: filter => new Promise(resolve => pending.push({filter,resolve})),
      matchDestructions: async () => null, hasMatchReplay: async () => false,
    },
  }, {
    './career/model': loadTs('../src/main/career/model.ts'),
    './report/performance': loadTs('../src/main/report/performance.ts'),
    './report-chart': { useReportPalette: () => ({ palette: ref({}), customEnabled: ref(false) }) },
    '../shared/usePlayerValues': { usePlayerValues: () => ref({}) },
    '../shared/usePlayerRatings': { usePlayerRatings: () => ref({}) },
  });
  const app = renderer.createApp({ render: () => h(report, { id:row.value.matchId, row:row.value }) });
  app.mount({});
  try {
    await flush();
    const state = app._instance.subTree.component.setupState;
    assert.equal(state.focusPlayer.id,1);
    assert.equal(state.performance.delta,20);
    assert.deepEqual([...state.performance.radar.combat],[1500,null,0,200]);
    assert.equal(state.performance.radar.preferences[3],100);
    state.focusId = 2;
    assert.equal(state.performance.tone,'loss');
    assert.equal(state.personalRadar.combat[0],1500);
    row.value = {...row.value, matchId:772};
    await flush();
    assert.equal(state.focusPlayer.id,1);
    assert.equal(state.performance.elo,null);
    assert.equal(state.performance.delta,null);
    row.value = {...row.value, selfId:2};
    await flush();
    assert.equal(state.focusPlayer.id,2);
    assert.equal(pending.at(-1).filter.accountId,2);
    assert.equal(pending.at(-1).filter.mode,'ranked');
    for (const {filter,resolve} of pending.reverse()) resolve({filter,radar:{games:1,combat:[filter.accountId]}});
    await flush();
    assert.equal(state.baseline.combat[0],2);
    state.focusId = 1;
    assert.equal(state.baseline,null);
  } finally { app.unmount(); }
});
