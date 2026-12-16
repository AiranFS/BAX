import test from 'node:test';
import assert from 'node:assert/strict';
import { effectScope, shallowRef, nextTick } from 'vue';
import { loadTs } from './load-ts.mjs';

function fixture() {
  return { filter: { accountId: 202, personal: true, mode: 'ranked', from: 10, to: 60 }, ratings: [
    { matchId: 1, at: 20, before: 2002, after: 2010 },
    { matchId: 2, at: 28, before: 2010, after: null },
    { matchId: 3, at: 40, before: 2010, after: 2000 },
  ] };
}
test('rewind respects the chosen period, before vs after, and the latest stop restores the full view', async () => {
  const { useRewind } = loadTs('../src/main/career/rewind.ts');
  const scope = effectScope(), summary = shallowRef(fixture()), calls = [];
  try {
    const r = scope.run(() => useRewind(summary, async filter => { calls.push(filter); return { filter }; }));
    assert.deepEqual(r.points.value.map(p => p.matchId), [1,1,2,3]);
    for (const index of [0, 1, 2, 3]) {
      r.cursor.value = index;
      await new Promise(resolve => setImmediate(resolve));
    }
    assert.deepEqual(calls, [20,21,28].map(to => ({...summary.value.filter, to})));
    assert.equal(r.point.value, null);
    assert.equal(r.past.value, null);
    assert.equal(r.loading.value, false);
  } finally { scope.stop(); }
});

test('fast scrubbing coalesces, never repaints another match or account, and handles failed reads', async () => {
  const { useRewind } = loadTs('../src/main/career/rewind.ts');
  const scope = effectScope(), summary = shallowRef(fixture()), pending = [];
  try {
    const r = scope.run(() => useRewind(summary, filter => new Promise((resolve, reject) =>
      pending.push({ filter, resolve: () => resolve({ filter }), reject }))));
    const wait = () => new Promise(resolve => setImmediate(resolve));
    r.cursor.value = 0;
    await wait();
    r.cursor.value = 1;
    await nextTick();
    r.cursor.value = 2;
    await wait();
    assert.equal(pending.length, 1);
    pending[0].resolve();
    await wait();
    assert.equal(r.past.value, null);
    assert.equal(pending[1].filter.to, 28);
    pending[1].resolve();
    await wait();
    assert.equal(r.past.value.filter.to, 28);
    r.cursor.value = 1;
    await wait();
    pending[2].reject(new Error('unavailable'));
    await wait();
    assert.ok(r.failed.value);
    r.cursor.value = 0;
    await wait();
    summary.value = { ...fixture(), filter: { accountId: 555 } };
    await nextTick();
    pending[3].resolve();
    await wait();
    assert.equal(r.point.value, null);
    assert.equal(r.past.value, null);
    assert.equal(r.failed.value, false);
  } finally { scope.stop(); }
});

test('peer annotations preserve strict wins at either end and omit absent samples', () => {
  const { peerPercent } = loadTs('../src/main/career/performance.ts');
  assert.equal(peerPercent({beaten:0,players:0}), null);
  assert.equal(peerPercent({beaten:0,players:50}), '0%');
  assert.equal(peerPercent({beaten:4,players:6}), '67%');
  assert.equal(peerPercent({beaten:300,players:301}), '>99%');
  assert.equal(peerPercent({beaten:1,players:301}), '<1%');
  assert.equal(peerPercent({beaten:5,players:5}), '100%');
});

test('background refresh tracks the same match and phase, changes of scope or missing matches reset it', async () => {
  const { useRewind } = loadTs('../src/main/career/rewind.ts');
  const scope = effectScope(), summary = shallowRef(fixture());
  const tick = () => new Promise(resolve => setImmediate(resolve));
  try {
    const r = scope.run(() => useRewind(summary, async filter => ({ filter })));
    r.cursor.value = 2;
    await tick();
    summary.value = fixture();
    await tick();
    assert.equal(r.cursor.value, 2);
    const updated = fixture();
    updated.ratings.unshift({ matchId: 4, at: 11, before: 1999, after: 2002 });
    updated.ratings[2].at = 31;
    summary.value = updated;
    await tick();
    assert.equal(r.cursor.value, 3);
    assert.equal(r.point.value.matchId, 2);
    assert.equal(r.past.value.filter.to, 31);
    summary.value = { ...updated, ratings: updated.ratings.filter(p => p.matchId !== 2) };
    await tick();
    assert.equal(r.cursor.value, null);
    assert.equal(r.past.value, null);
    r.cursor.value = 1;
    await tick();
    summary.value = { ...updated, filter: { ...updated.filter, from: 9 } };
    await tick();
    assert.equal(r.cursor.value, null);
  } finally { scope.stop(); }
});
