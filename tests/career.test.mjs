import test from 'node:test';
import assert from 'node:assert/strict';
import { loadTs } from './load-ts.mjs';

function navigation() {
  globalThis.location = { search: '?tab=career' };
  const path = loadTs.resolve('../src/main/navigation.ts');
  delete loadTs.cache[path];
  return loadTs(path);
}
const model = () => loadTs('../src/main/career/model.ts');
const filter = { personal: true, accountId: 202, mode: 'ranked', from: 111, to: 222 };

test('a ranked sample includes archived-only matches, and its drill-downs match the complete journal-aware history', () => {
  const { createStudyDemo } = loadTs('../src/dev/study.ts');
  const { careerFilter, careerRows, groups } = model();
  const api = createStudyDemo(new URLSearchParams(), () => false);
  const input = careerFilter(null, 0);
  const sample = api.career(input);
  assert.equal(sample.filter.accountId, 202);
  assert.equal(sample.totals.total, 8);
  assert.equal(sample.totals.draws, 1);
  assert.equal(sample.totals.remoteOnly, 1);
  assert.equal(sample.coverage.total, 12);
  for (const group of Object.keys(groups)) {
    const rows = careerRows(sample, group);
    assert.ok(rows.length, group);
    for (const row of rows) assert.equal(api.page(row.filter).total, row.totals.total, row.label);
  }
  api.save(8999557, { ...api.read(8999557), queue: 'party' });
  const updated = api.career(input);
  assert.equal(updated.queues.find(group => group.key === 'party').totals.total, 2);
  assert.equal(updated.teammates[0].totals.total, 8);
  const remote = createStudyDemo(new URLSearchParams('remoteOnly'), () => false).career(input);
  assert.equal(remote.totals.total, 1);
  assert.equal(remote.totals.remoteOnly, 1);
  assert.equal(remote.versions.length, 0);
});

test('a career visit restores account, date range, group, expanded rows and scroll after nested drill-downs', () => {
  const nav = navigation();
  assert.equal(nav.currentTab.value, 'career');
  const original = { accountId: 202, days: 90, group: 'queues', limit: 40, scroll: 547 };
  nav.careerView.value = { ...original };
  nav.openStudyHistory({ ...filter, queue: 'party' });
  nav.openPlayer(101);
  nav.openCareer(101);
  assert.equal(nav.careerView.value.accountId, 101);
  assert.equal(nav.careerView.value.scroll, 0);
  nav.careerView.value = { ...nav.careerView.value, group: 'maps', days: 7 };
  nav.goBack();
  assert.equal(nav.selectedPlayer.value, 101);
  nav.goBack();
  assert.equal(nav.historyFilter.value.queue, 'party');
  nav.goBack();
  assert.equal(nav.currentTab.value, 'career');
  assert.deepEqual(nav.careerView.value, original);
});

test('the ranked scope includes today and counts local calendar days, including DST', () => {
  const { careerFilter } = model();
  const now = new Date(2026, 2, 11, 23, 59);
  const base = { personal: true, mode: 'ranked', accountId: 202 };
  for (const [days, from] of [[7, new Date(2026, 2, 5)], [30, new Date(2026, 1, 10)], [90, new Date(2025, 11, 12)]]) {
    assert.deepEqual(careerFilter(202, days, now), { ...base, from: +from, to: +new Date(2026, 2, 12) });
  }
  assert.deepEqual(careerFilter(202, 0, now), base, 'all time includes unknown dates');
  assert.equal(careerFilter(null, 30, now).accountId, null, 'engine resolves the default account');
});

test('every group passes the resolved sample directly to history, with party and teammates independent', () => {
  const nav = navigation();
  const { careerRows } = model();
  const totals = { total: 457 };
  const summary = { filter, teammates: [{ id: 311, name: 'Fern', totals }] };
  const cases = { maps: ['Lake', { map: 'Lake' }], factions: ['ru', { faction: 'ru' }],
    daily: ['2026-01-02', { day: '2026-01-02' }], specs: [[3,4], { specs: [3,4] }],
    versions: ['1.2.3', { version: '1.2.3' }], queues: ['unknown', { queue: 'unknown' }],
    teammates: [null, { teammateId: 311 }] };
  for (const [group, [key, expected]] of Object.entries(cases)) {
    if (key != null) summary[group] = [{ key, totals }];
    const [row] = careerRows(summary, group);
    assert.equal(row.totals.total, 457);
    nav.openStudyHistory(row.filter);
    const drill = nav.historyFilter.value;
    assert.equal(drill.accountId, summary.filter.accountId);
    assert.deepEqual(drill, { ...filter, ...expected });
    nav.goBack();
  }
});

test('decided games exclude draws, canceled and unknown; zero ELO and missing values stay distinct', () => {
  const { careerStats } = model();
  const totals = { total: 7, wins: 1, losses: 3, draws: 1, unknown: 1, cancelled: 1, winRate: .25, ratingDelta: 0 };
  assert.deepEqual(careerStats(totals), { decided: 4, winRate: '25%', change: '0' });
  assert.deepEqual(careerStats({ ...totals, wins: 0, losses: 0, winRate: null, ratingDelta: null }),
    { decided: 0, winRate: '–', change: '–' });
  assert.equal(careerStats({ ...totals, wins: 0, winRate: 0 }).winRate, '0%');
});

test('daily results keep missing days distinct from net zero and compare newest first', () => {
  const { careerRows } = model();
  const daily = [{ key: '2026-12-03', totals: { total: 5, ratingDelta: null } },
    { key: '2026-12-12', totals: { total: 1, ratingDelta: 0 } }];
  const rows = careerRows({ filter, daily }, 'daily');
  assert.deepEqual(rows.map(r => [r.filter.day, r.totals.ratingDelta]), [['2026-12-12', 0], ['2026-12-03', null]]);
  assert.equal(daily[0].key, '2026-12-03', 'chart data stays chronological');
});

test('the newest account wins while recent matches are loading, and the default account is resolved before paging', async () => {
  const { useCareer } = loadTs('../src/main/career/read.ts');
  let release;
  const api = {
    careerSummary: async f => ({ filter: { ...f, accountId: f.accountId ?? 202 }, totals: { total: 1 } }),
    studyPage: async f => {
      if (f.accountId === 202) await new Promise(resolve => { release = resolve; });
      return { rows: [{ selfId: f.accountId, matchId: f.accountId + 1 }] };
    },
  };
  const state = useCareer(api);
  const initial = state.load({ ...filter, accountId: null });
  await Promise.resolve();
  assert.ok(release, 'requested recent rows for resolved account 202');
  const newer = state.load({ ...filter, accountId: 314 });
  await newer;
  release();
  await initial;
  assert.equal(state.summary.value.filter.accountId, 314);
  assert.deepEqual(state.recent.value.map(r => r.matchId), [315]);
  assert.equal(state.loading.value, false);
});

test('an unrecognized self has no recent matches, a failed request can be retried', async () => {
  const { useCareer } = loadTs('../src/main/career/read.ts');
  let failed = true;
  const state = useCareer({
    async careerSummary() {
      if (failed) throw Error('read failed');
      return { filter: { ...filter, accountId: null }, totals: { total: 0 } };
    },
    studyPage: () => { throw Error('unexpected unrelated history'); },
  });
  await state.load(filter);
  assert.match(String(state.failure.value), /read failed/);
  failed = false;
  await state.load(filter);
  assert.equal(state.failure.value, null);
  assert.equal(state.summary.value.filter.accountId, null);
  assert.deepEqual(state.recent.value, []);
});

test('snapshot range uses only dated observations and labels a missing final rating without filling it in', () => {
  const { snapshotRange } = loadTs('../src/main/career/trend.ts');
  const ratings = [
    { matchId: 1, at: null, before: 1, after: 2 },
    { matchId: 2, at: 100, before: null, after: 0 },
    { matchId: 3, at: 200, before: 12, after: null },
    { matchId: 4, at: 300, before: null, after: null },
  ];
  const range = snapshotRange(ratings, { matchId: 4, at: 300 });
  assert.deepEqual(range, { samples: 2, missingEnd: true, points: [
    { matchId: 2, at: 100, phase: 'after', value: 0 },
    { matchId: 3, at: 200, phase: 'before', value: 12 },
  ] });
  assert.equal(snapshotRange(ratings, { matchId: 3, at: 200 }).missingEnd, true);
  assert.equal(snapshotRange([ratings[1]], { matchId: 2, at: 100 }).points.length, 1);
  assert.deepEqual(snapshotRange([ratings[0]], { matchId: 1, at: null }), { samples: 0, missingEnd: false, points: [] });
  const single = snapshotRange([{ matchId: 9, at: 10, before: 0, after: 12 }], { matchId: 9, at: 10 });
  assert.equal(single.missingEnd, false);
  assert.deepEqual(single.points.map(p => p.value), [0, 12]);
});

test('daily bars use one scale across zero, and a one-sided sample gets the entire plot', () => {
  const { dailyAxis } = loadTs('../src/main/career/trend.ts');
  const mixed = dailyAxis([-2, 1, 8, null, 0]);
  assert.ok(mixed.zero < 50 && mixed.zero > 0);
  assert.equal(mixed.height(8), 4 * mixed.height(-2));
  assert.equal(mixed.height(null), 0);
  assert.equal(mixed.height(0), 0);
  const gains = dailyAxis([0, null, 12, 23]), losses = dailyAxis([0, -15]);
  assert.equal(gains.zero, 0);
  assert.ok(gains.height(23) > 70);
  assert.equal(losses.zero, 100);
  assert.ok(losses.height(-15) > 70);
  assert.equal(dailyAxis([null, 0]).zero, 50);
});

test('failed recent lookup keeps a usable summary; a retry updates both and clears the error', async () => {
  const { useCareer } = loadTs('../src/main/career/read.ts');
  let failed = true;
  const state = useCareer({
    careerSummary: async () => ({ filter, totals: { total: 8 } }),
    studyPage: async () => {
      if (failed) throw Error('page failed');
      return { rows: [{ matchId: 7 }] };
    },
  });
  await state.load(filter);
  assert.equal(state.summary.value?.totals.total, 8);
  assert.match(String(state.recentFailure.value), /page failed/);
  failed = false;
  await state.load(filter);
  assert.equal(state.recentFailure.value, null);
  assert.equal(state.recent.value[0].matchId, 7);
});

test('all-time refresh keeps resolved results visible while a different date selection clears them', async () => {
  const { useCareer } = loadTs('../src/main/career/read.ts');
  const { careerFilter } = model();
  const all = careerFilter(202, 0);
  const state = useCareer({
    careerSummary: async f => ({ filter: { from: null, to: null, ...f }, totals: { total: 3 } }),
    studyPage: async () => ({ rows: [{ matchId: 72 }] }),
  });
  await state.load(all);
  const pending = state.load(all);
  assert.equal(state.summary.value?.totals.total, 3);
  assert.equal(state.recent.value[0]?.matchId, 72);
  await pending;
  const changed = state.load(careerFilter(202, 7));
  assert.equal(state.summary.value, null);
  assert.deepEqual(state.recent.value, []);
  await changed;
});
