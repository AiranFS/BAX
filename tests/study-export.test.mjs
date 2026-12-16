import test from 'node:test';
import assert from 'node:assert/strict';
import { effectScope, nextTick, shallowRef } from 'vue';
import { loadTs } from './load-ts.mjs';

const exportsApi = () => loadTs('../src/main/study/export.ts');
const compare = () => loadTs('../src/main/study/compare.ts');
const share = () => loadTs('../src/main/study/share.ts');
const { createStudyDemo } = loadTs('../src/dev/study.ts');
const demo = createStudyDemo(new URLSearchParams(), () => false);
const remote = demo.page({ matchId: 8999557 }).rows[0];
const row = { ...remote, selfId: 707123, map: '里加机场', selfTeam: 'bravo', outcome: 'win', ratingDelta: -2,
  performance: { ...remote.performance, kills: 0, destructionScore: null, lossScore: 0 },
  journal: { favorite: true, queue: 'party', note: 'Secret', tags: ['Sensitive'], bookmarks: [{ atSeconds: 45, note: 'Private' }] } };
const page = { filter: { personal: true, accountId: row.selfId, player: 885566, tag: 'Sensitive', hasReplay: false },
  rows: [row], total: 121 };

test('CSV uses every result of the resolved query, including archive-only rows and the match number for local lookup', async () => {
  const { exportCsv } = exportsApi();
  const all = Array.from({ length: 121 }, (_, i) => ({ ...row, matchId: 8999557 + i }));
  const csv = await exportCsv(page, { studyExport: async f => {
    assert.deepEqual(f, { personal: true, accountId: 707123, player: 885566, tag: 'Sensitive', hasReplay: false });
    return all;
  } });
  const lines = csv.trimEnd().split('\r\n');
  const exportedCount = lines.length - 1;
  assert.equal(exportedCount,121);
  assert.equal(csv[0], '\ufeff');
  assert.match(lines[1], /8999557/);
  assert.match(lines.at(-1), /8999677/);
  assert.match(lines[1], /里加机场/);
  assert.match(lines[1], /仅远端战报/);
  assert.match(lines[1], /"-2"/);
  assert.doesNotMatch(csv, /Secret|Sensitive|Private|707123|885566|组排|Starling/);
});

test('CSV escapes commas, quotes and newlines, guards formula prefixes after whitespace and keeps real zero', () => {
  const { csvCell } = exportsApi();
  assert.equal(csvCell('港口, "午后"\r\n⭐'), '"港口, ""午后""\r\n⭐"');
  for (const text of ['=1+1', ' +cmd', '\t-7', '\n@x', '\u00a0＝SUM(A:A)', '\ufeff+1']) {
    assert.equal(csvCell(text), '"' + "'" + text + '"');
  }
  assert.equal(csvCell(0), '"0"');
  assert.equal(csvCell(null), '""');
  assert.equal(csvCell(-5.5), '"-5.5"');
});

test('CSV omits custom scenario titles and private report diagnostics', async () => {
  const { exportCsv } = exportsApi();
  const item = { ...row, map: 'Private 707123', mode: 'custom', report: { state: 'gaveUp', lastError: 'Secret' } };
  const csv = await exportCsv({ ...page, total: 1 }, { studyExport: async () => [item] });
  assert.doesNotMatch(csv, /Private|707123|Secret/);
  assert.match(csv, /已停止获取/);
});

test('CSV aborts an outdated result count or a personal export from another account', async () => {
  const { exportCsv } = exportsApi();
  await assert.rejects(exportCsv(page, { studyExport: async () => [row] }));
  await assert.rejects(exportCsv({ ...page, total: 1 }, { studyExport: async () => [{ ...row, selfId: 9002 }] }));
});

test('sharing keeps only public fields, separates zero from missing, and excludes unverified and custom titles', () => {
  const { reportCard } = share();
  const card = reportCard(row);
  assert.match(JSON.stringify(card), /里加机场/);
  assert.match(JSON.stringify(card), /胜利/);
  assert.deepEqual(card.metrics.slice(0, 3).map(m => m.value), ['0', '–', '0']);
  assert.doesNotMatch(JSON.stringify(card), /8999557|707123|Secret|Sensitive|Private|Starling/);
  for (const mode of ['ranked', 'custom', 'pve', 'unknown']) {
    assert.doesNotMatch(JSON.stringify(reportCard({ ...row, map: 'Secret', mode })), /Secret/);
    assert.match(JSON.stringify(reportCard({ ...row, map: 'Riga Airport', mode })), /Riga Airport/);
  }
  for (const item of [null, { ...row, selfTeam: 'spectators' }, { ...row, selfId: null }, { ...row, report: { state: 'pending' } }]) {
    assert.equal(reportCard(item), null);
  }
});

test('rounding cannot turn a nonempty subset of wins into a perfect or winless record', () => {
  const { careerStats } = loadTs('../src/main/career/model.ts');
  const { careerCard } = share();
  const sample = demo.career({ accountId: 202 });
  for (const [winRate, expected, display = expected] of [[0, '0%'], [1, '100%'], [null, '–'],
    [1 / 250, '<1%', '0.4%'], [249 / 250, '>99%', '99.6%'], [10021 / 10066, '>99%', '99.6%'],
    [.6715, '67%', '67.2%'], [.989, '99%', '98.9%'], [.00001, '<1%', '<0.1%'], [.99999, '>99%', '>99.9%']]) {
    const totals = { ...sample.totals, winRate };
    assert.equal(careerStats(totals).winRate, expected);
    assert.equal(careerCard({ ...sample, totals }).result, display);
  }
});

test('career image covers the chosen range, decided sample, sparse metrics and anonymous ranked totals', () => {
  const { careerCard } = share();
  const summary = demo.career({ accountId: 202 });
  summary.filter.from = +new Date(2026, 1, 1);
  summary.filter.to = +new Date(2026, 2, 1);
  summary.performance.destructionScoreSamples = 0;
  summary.performance.lossScoreSamples = 3;
  summary.performance.lossScore = 21;
  const card = careerCard(summary);
  assert.match(card.period, /2026-02-01.*2026-02-28/);
  assert.match(card.title, /8 场/);
  assert.match(card.detail, /已判胜负 7/);
  assert.deepEqual(card.metrics.slice(1, 3).map(m => [m.value, m.samples]), [['–', 0], ['7', 3]]);
  assert.doesNotMatch(JSON.stringify(card), /8999557|Starling|Ash|Review/);
  assert.equal(careerCard({ ...summary, filter: { ...summary.filter, accountId: null } }), null);
});

test('comparison reads the selected account once per pair and ignores late responses on switching or clearing', async () => {
  const { useComparison } = compare();
  const scope = effectScope();
  const anchor = shallowRef({ matchId: row.matchId, accountId: row.selfId });
  const active = shallowRef({ ...row, matchId: 20, selfTeam: 'alpha', outcome: 'loss' });
  const pending = [];
  const state = scope.run(() => useComparison(() => anchor.value, () => active.value, {
    studyPage: (filter, limit) => new Promise(resolve => pending.push({ filter, limit, resolve })),
  }));
  try {
    assert.deepEqual(pending[0].filter, { personal: true, accountId: row.selfId, matchId: row.matchId });
    assert.equal(pending[0].limit, 1);
    active.value = { ...active.value, matchId: 21 };
    await nextTick();
    pending[1].resolve({ rows: [row] }); await nextTick();
    assert.deepEqual(state.pair.value.map(v => [v.matchId, v.selfTeam, v.outcome]),
      [[8999557, 'bravo', 'win'], [21, 'alpha', 'loss']]);
    pending[0].resolve({ rows: [] }); await nextTick();
    assert.equal(state.pair.value[1].matchId, 21);
    active.value = { ...active.value, matchId: 22 };
    await nextTick();
    assert.equal(state.pair.value, null);
    anchor.value = null; await nextTick();
    pending[2].resolve({ rows: [row] }); await nextTick();
    assert.equal(state.pair.value, null);
  } finally { scope.stop(); }
});

test('comparison rejects same match, mismatched accounts, absent reports and a wrong baseline', async () => {
  const { useComparison } = compare();
  const scope = effectScope();
  const active = shallowRef(row);
  const state = scope.run(() => useComparison(() => ({ matchId: row.matchId, accountId: row.selfId }), () => active.value,
    { studyPage: async () => ({ rows: [{ ...row, matchId: 99 }] }) }));
  try {
    for (const item of [row, { selfId: 99 }, { selfTeam: 'spectators' }, { report: { state: 'none' } }, {}]) {
      active.value = { ...row, matchId: 21, ...item };
      await nextTick(); await nextTick();
      assert.equal(state.pair.value, null);
      assert.ok(state.message.value);
    }
  } finally { scope.stop(); }
});

test('returning to a comparison restores the pin; a new account starts without it', () => {
  globalThis.location = { search: '?tab=history' };
  const nav = loadTs('../src/main/navigation.ts');
  nav.openStudyHistory({ accountId: 707123 }, row.matchId);
  nav.historyComparison.value = { matchId: row.matchId, accountId: 707123 };
  nav.selectMatch(21);
  nav.openReplay({ id: 21 });
  nav.goBack();
  assert.equal(nav.selectedMatch.value, 21);
  assert.equal(nav.historyComparison.value.matchId, row.matchId);
  nav.openStudyHistory({ accountId: 9901 });
  assert.equal(nav.historyComparison.value, null);
  nav.goBack();
  assert.equal(nav.historyComparison.value.accountId, 707123);
});

test('filter options follow a late initial page and never display results from a previous account', async () => {
  const { useStudyFacets } = loadTs('../src/main/study/facets.ts');
  const scope = effectScope();
  const visible = shallowRef(true), account = shallowRef('all'), initial = shallowRef();
  const pending = [];
  const state = scope.run(() => useStudyFacets(visible, account, () => 'all', () => initial.value, {
    studyPage: () => new Promise(resolve => pending.push(resolve)),
  }));
  try {
    initial.value = { maps: ['首场'], accounts: [] }; await nextTick();
    assert.deepEqual(state.facets.value.maps, ['首场']);
    account.value = 101; await nextTick();
    assert.equal(state.facets.value, undefined);
    account.value = 102; await nextTick();
    pending.at(-1)({ facets: { maps: ['新号'] } }); await nextTick();
    pending.at(-2)({ facets: { maps: ['旧号'] } }); await nextTick();
    assert.deepEqual(state.facets.value.maps, ['新号']);
    visible.value = false; await nextTick();
    assert.equal(state.facets.value, undefined);
  } finally { scope.stop(); }
});

test('desktop save passes a format and payload only, and distinguishes cancellation from failure and success', async () => {
  const { saveLocal } = loadTs('../src/main/study/save.ts');
  const requests = [];
  globalThis.isTauri = true;
  globalThis.window = { __TAURI_INTERNALS__: { invoke: async (cmd, data) => {
    requests.push({ cmd, data });
    if (data.kind === 'csv') throw Error('failure');
    return data.kind === 'notes';
  } } };
  try {
    assert.equal(await saveLocal('notes', '复盘'), 'saved');
    assert.equal(await saveLocal('match', 'data:image/png;base64,iVBORw0KGgo='), 'cancelled');
    await assert.rejects(saveLocal('csv', 'csv'), /failure/);
    assert.deepEqual(requests.slice(0, 2), [
      { cmd: 'save_local_export', data: { kind: 'notes', content: '复盘' } },
      { cmd: 'save_local_export', data: { kind: 'match', content: 'iVBORw0KGgo=' } },
    ]);
  } finally {
    delete globalThis.isTauri;
    delete globalThis.window;
  }
});

test('share dates include the final local day and retain the resolved ranked account', () => {
  const { shareFilter } = share();
  assert.deepEqual(shareFilter(202, '2026-03-08', '2026-03-08'), {
    accountId: 202, personal: true, mode: 'ranked', from: +new Date(2026, 2, 8), to: +new Date(2026, 2, 9),
  });
  assert.deepEqual(shareFilter(202, '', ''), { accountId: 202, personal: true, mode: 'ranked' });
  assert.equal(shareFilter(202, '', '2026-03-08'), null);
  assert.equal(shareFilter(202, '2026-03-09', '2026-03-08'), null);
});

test('the anonymous poster uses two radars and integer ELO for both scopes', () => {
  const { careerCard, reportCard, drawCard } = share();
  const summary = demo.career({ accountId: 202 });
  summary.ratings = [{ matchId: 8999557, before: 2100.2, after: 2110.9, at: 123 }];
  const career = careerCard(summary);
  const match = reportCard({ ...row, ratingAfter: 2110.9, ratingBefore: 2100.2, ratingDelta: 10.7 });
  const sparse = reportCard({ ...row, ratingAfter: null, ratingBefore: 2100.2 });
  for (const card of [career, match, sparse]) {
    const texts = [];
    const context = new Proxy({
      fillText: text => texts.push(text),
      createLinearGradient: () => ({ addColorStop() {} }),
    }, { get: (o, k) => o[k] ?? (() => {}) });
    const canvas = { getContext: () => context };
    drawCard(canvas, card, { radar: card === sparse ? undefined : summary.radar });
    assert.deepEqual([canvas.width, canvas.height], [1200, 720]);
    const output = texts.join(' ').replaceAll(',', '');
    assert.doesNotMatch(output, /8999557|707123|Secret|Sensitive|Private|Starling|undefined|NaN|Infinity|2100[.]2|2110[.]9/);
    for (const label of ['BAX', '作战效能', '单位偏好', card.result, '2100']) assert.ok(output.includes(label), label);
    if (card !== sparse) assert.match(output, /2111/);
    if (!card.match) assert.match(output, /ELO 走势/);
  }
});
