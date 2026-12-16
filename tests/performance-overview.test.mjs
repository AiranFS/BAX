import test from 'node:test';
import assert from 'node:assert/strict';
import { loadTs } from './load-ts.mjs';

test('career averages keep zero, missing scores and independent sample counts distinct', () => {
  const { performanceStats, valueRatio } = loadTs('../src/main/career/performance.ts');
  const performance = { kills: 28, losses: 12, objectives: 4, suppliedAllies: 0,
    destructionScore: 0, destructionScoreSamples: 2, lossScore: 1300, lossScoreSamples: 1,
    spawnedScore: 0, spawnedScoreSamples: 0 };
  const stats = performanceStats({ performance, totals: { performanceSamples: 3 } });
  assert.deepEqual(stats, { kills: 28 / 3, losses: 4, objectives: 4 / 3, suppliedAllies: 0,
    destructionScore: 0, lossScore: 1300, spawnedScore: null });
  assert.equal(valueRatio(stats), 0);
  assert.equal(valueRatio({ destructionScore: 320, lossScore: null }), null);
  assert.equal(valueRatio({ destructionScore: null, lossScore: 55 }), null);
  assert.equal(valueRatio({ destructionScore: 100, lossScore: 0 }), null);
  assert.equal(valueRatio({ destructionScore: 550, lossScore: 200 }), 2.75);
});

test('ratings use actual observations in order, keeping the first known before and missing end', () => {
  const { eloSeries } = loadTs('../src/main/career/performance.ts');
  assert.deepEqual(eloSeries([
    { matchId: 1, at: null, before: 2000, after: 1900 },
    { matchId: 2, at: 100, before: 2050, after: 2100 },
    { matchId: 3, at: 110, before: 2100, after: null },
    { matchId: 4, at: 130, before: null, after: 2067 },
    { matchId: 5, at: 170, before: 2078, after: null },
  ]).map(p => [p.matchId, p.value, p.phase]), [[2,2050,'before'], [2,2100,'after'], [3,2100,'before'], [4,2067,'after'], [5,2078,'before']]);
  assert.deepEqual(eloSeries([{ matchId: 4, at: null, before: 12, after: null }]), []);
});

test('both teams share a scale while the reference remains a regular polygon', () => {
  const { radarSeries } = loadTs('../src/main/career/performance.ts');
  const axes = [{ low: 0, median: 20, base: 40 }, { low: 0, median: 100, base: 200, lowerIsBetter: true }];
  assert.deepEqual(radarSeries(axes, [80, null], [20, 0]),
    { current: [1, null], comparison: [.25, .5], reference: [.25, .25] });
  assert.deepEqual(radarSeries(axes, [0, 50]).current, [0, .75]);
  assert.deepEqual(radarSeries(axes, [null, 100], [null, 50]),
    { current: [null, .5], comparison: [null, .75], reference: [.5, .5] });
  const secondaryOnly = radarSeries(axes, [], [80, null]);
  assert.deepEqual(secondaryOnly.current, [null, null]);
  assert.deepEqual(secondaryOnly.comparison, [1, null]);
  assert.deepEqual(secondaryOnly.reference, [.25, .25]);
});

test('development fixture includes real fight measurements in both period radars', () => {
  const { createStudyDemo } = loadTs('../src/dev/study.ts');
  const { radar } = createStudyDemo(new URLSearchParams(), () => false).career({});
  assert.equal(radar.combat.length, 4);
  assert.ok(radar.preferenceGames > 0);
  assert.equal(radar.preferences.length, 8);
  assert.ok(Math.abs(radar.preferences.reduce((a,b)=>a+b,0)-100) < .001);
});
