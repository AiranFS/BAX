import test from 'node:test';
import assert from 'node:assert/strict';
import { loadTs } from './load-ts.mjs';
const fixture = loadTs('../src/dev/fixture.ts');

test('adaptive PvE only counts the two allies and keeps their real fixture ratings', () => {
  const match = fixture.adaptiveMatch('pve', 'loading');
  assert.deepEqual(match.players.map(p => p.id), [201, 202]);
  assert.deepEqual(match.teams, [{ team: 'bravo', players: 2, rated: 2, averageRating: 2128 }]);
  assert.equal(match.mode, 'pve');
  assert.equal(fixture.fixtureReport(match.matchId), null);
});

test('custom spectators and missing ratings do not enter the team average', () => {
  const match = fixture.adaptiveMatch('custom', 'ended');
  assert.equal(match.mode, 'custom');
  assert.equal(match.players.filter(p => p.team === 'spectators').length, 1);
  assert.deepEqual(match.teams[0], { team: 'alpha', players: 3, rated: 2, averageRating: 2065 });
  assert.equal(fixture.fixtureReport(match.matchId), null);
});

test('adaptive stages distinguish unassigned, countdown, running, result and disconnect', () => {
  const scene = stage => fixture.adaptiveMatch('ranked', stage);
  assert.equal(scene('menu'), null);
  const waiting = scene('waitingRoom');
  assert.equal(waiting.rosterKnown, false);
  assert.ok(waiting.players.every(p => p.team === null));
  assert.equal(scene('loading').players.length, 10);
  assert.ok(scene('loading').teams.every(t => t.players === t.rated));
  assert.ok(scene('deployment').clock.startAt > Date.now());
  const battle = scene('battle');
  assert.equal(battle.phase, 'inBattle');
  assert.ok(battle.clock.startAt < Date.now());
  assert.ok(fixture.fixtureReport(scene('ended').matchId)?.analysis);
  assert.equal(scene('exited').connection, 'disconnected');
});

test('adaptive docks use a centered game frame and avoid the scoreboard on narrow screens', () => {
  const place = (stage, width, height = 1080) => fixture.previewDock(stage, width, height, 300, 100);
  assert.deepEqual(place('menu', 1920), { x:1580, y:924 });
  assert.deepEqual(place('menuLeft', 1920), { x:224, y:924 });
  assert.deepEqual(place('menuBelow', 1920), { x:810, y:152 });
  assert.deepEqual(place('briefingRight', 1920), { x:1500, y:16 });
  assert.deepEqual(place('briefing', 2560), { x: 440, y: 16 });
  assert.deepEqual(place('battle', 1920), { x: 1320, y: 8 });
  assert.deepEqual(fixture.previewDock('battle', 1920, 1080, 385, 108), { x: 1519, y: 112 });
  assert.deepEqual(place('battle', 1600), { x: 1284, y: 112 });
  assert.deepEqual(place('result', 1440, 810), { x: 1095, y: 698 });
});
