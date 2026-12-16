import test from 'node:test';
import assert from 'node:assert/strict';
import { loadTs } from './load-ts.mjs';

const { matchRadar, teamRadar } = loadTs('../src/main/report/performance.ts');
const player = { sorties: 0, destructionScore: 600, lossesScore: 0, objectives: 2, spawnedScore: 2100, composition: [] };

test('short reports with no deployment list still use official scores and objectives', () => {
  const radar = matchRadar(player, 600);
  assert.deepEqual([...radar.combat], [2700, 2, 0, 210]);
  assert.ok(radar.preferences.every(v => v === null));
  assert.deepEqual([...matchRadar(player, 0).combat], [null, 2, null, null]);
});

test('team radar averages each axis over available players and retains real zeros', () => {
  const team = teamRadar([player, { ...player, destructionScore: 0, objectives: null, spawnedScore: null,
    composition: [{ class: 'tank', value: 100 }] }], 600);
  assert.deepEqual([...team.combat], [1350, 2, 0, 210]);
  assert.equal(team.preferences[3], 100);
  assert.equal(team.preferences[1], 0);
  assert.deepEqual([...teamRadar([], 600).combat], [null, null, null, null]);
});

test('omitted zero captures close the player and share radars and count in both team averages', () => {
  const active = { ...player, sorties: 4, objectives: null };
  assert.deepEqual(matchRadar(active, 600), matchRadar({...active, objectives: 0}, 600));
  assert.equal(teamRadar([player, active], 600).combat[1], 1);
  assert.equal(matchRadar({ ...active, spawnedScore: null }, 600).combat[1], 0);
  assert.equal(matchRadar({ ...active, sorties: 0, spawnedScore: null }, 600).combat[1], null);
});
