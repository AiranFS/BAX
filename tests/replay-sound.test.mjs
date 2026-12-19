import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test, { after } from 'node:test';
import { createServer } from 'vite';

const vite = await createServer({ configFile: false, optimizeDeps: { noDiscovery: true },
  server: { middlewareMode: true, hmr: false, ws: false, watch: null }, appType: 'custom' });
after(() => vite.close());
const { soundEvents, firingCue } = await vite.ssrLoadModule('/src/replay/sound-events.ts');
const { prepareScene, sampleTrack, shotFlight } = await vite.ssrLoadModule('/src/replay/scene.ts');
const { smokeEvents } = await vite.ssrLoadModule('/src/replay/smoke-events.ts');
const ammo = (kind, name = '', trajectory = 10) => ({ kind, name, trajectory, speed: 100, aoe: 12 });
const unit = (id, x) => ({ id, player: id, unit: id, name: 'Test', kind: 'tank', born: 0, end: null, death: null, track: [0, x, 0, 0, 20, x, 0, 0] });
const empty = { format: 1, match: 1, map: null, mapName: '', players: [], duration: 20, winner: null,
  units: [unit(1, 0), unit(2, 100)], missiles: [], deaths: [], shots: [], control: [], ammo: {} };
const events = overrides => {
  const scene = prepareScene({ ...empty, ...overrides }), position = (u,t,p) => sampleTrack(u.track,t,p), ground = () => 0;
  const smoke = smokeEvents(scene, i => shotFlight(scene, scene.shots[i], position, ground));
  return soundEvents(scene, position, ground, smoke);
};

test('smoke shell uses the visual landing instead of a blast; each vehicle activation sounds once', () => {
  const sounds = events({ shots: [[2,1,136,0,100,0,0]], ammo: {136: ammo('indirect','Obus 82 SMK',30)}, vehicleSmoke:[[3,2]] });
  assert.deepEqual(sounds.map(e=>e.cue).sort(), ['mortar','smokeShell','smokeVehicle']);
  for (const cue of ['smokeVehicle','smokeShell']) assert.equal(sounds.find(e=>e.cue===cue).position.x, 100);
  assert.equal(sounds.find(e=>e.cue==='smokeVehicle').at,3);
});

test('weapon presets distinguish guns using the same cartridge; older or unknown shell IDs fall back to bore diameter', () => {
  assert.equal(firingCue(9, ammo('bullet', '7.62x54mm')), 'machineGun');
  assert.equal(firingCue(100, ammo('bullet', '7.62x54mm')), 'rifle');
  assert.equal(firingCue(9999, ammo('shell', '30×165mm AP')), 'autocannon');
  assert.equal(firingCue(9999, ammo('shell', '125mm AP')), 'mainGun');
});

test('tracked missile owns its onset and terminal; a distant target is not a hit', () => {
  const missile = { id: 7, ammo: 75, born: 1, end: 3, source: 1, target: 2, track: [1, 0, 0, 0, 3, 100, 200, 0] };
  const data = { shots: [[1.03, 1, 75, 2]], missiles: [missile], ammo: { 75: ammo('missile') } };
  assert.deepEqual(events(data).map(e => [e.at,e.cue]), [[1,'launch'],[3,'airburst']]);
  assert.deepEqual(events({ ...data, missiles: [{...missile,track:[1,0,0,0,3,99,0,0]}] }).map(e=>e.cue), ['launch','hit']);
  assert.deepEqual(events({ ...data, units: [unit(1,0), {...unit(2,100),end:1.5}],
    missiles: [{...missile,track:[1,0,0,0,3,99,0,0]}] }).map(e=>e.cue), ['launch','ground']);
});

test('ground arrival uses the visual flight time; death supersedes a near-simultaneous target contact', () => {
  const data = { shots: [[1,1,8,0,100,0,0],[3,1,8,2]], ammo: {8:ammo('shell','125mm')} };
  const plain = events(data);
  assert.deepEqual(plain.map(e=>e.cue), ['mainGun','ground','mainGun','hit']);
  assert.ok(Math.abs(plain[1].at-2)<.01);
  const final = events({...data, deaths:[[4,1,2]], control:[{t:6,zone:7,owner:null,players:[]},{t:7,zone:7,owner:'alpha',players:[]}]});
  assert.deepEqual(final.map(e=>e.cue), ['mainGun','ground','mainGun','destroy','capture']);
});

test('the complete bank fits the shipping budget and its clip regions do not overlap', async () => {
  const base = new URL('../src/replay-soundbank/', import.meta.url);
  const audio = await readFile(new URL('combat.ogg', base)), table = await readFile(new URL('bank.json', base));
  assert.equal(audio.toString('ascii',0,4),'OggS');
  assert.ok(audio.length + table.length < 5_000_000);
  const { clips, tracked, nuclear } = JSON.parse(table);
  for (const cue of ['bomb', 'nuclear', 'tracks', 'rotor']) assert.ok(clips[cue], cue);
  assert.ok(tracked.length && nuclear.length);
  let end = 0;
  for (const [start, duration] of Object.values(clips).sort((a,b)=>a[0]-b[0])) {
    assert.ok(start >= end && duration > 0);
    end = start + duration;
  }
});

test('shell smoke durations use the replay version, preserving earlier recordings', () => {
  const shots = [132, 136, 73, 87, 192, 193, 414, 420, 68].map((ammo, i) => [i, 1, ammo, 0, 50, 0, 0]);
  const durations = client => smokeEvents(prepareScene({ ...empty, client, shots }),
    () => ({ duration: 1, to: { x: 50, z: 0 } })).map(c => c.duration);
  assert.deepEqual(durations('1.5.0.1'), [30, 30, 40, 40, 40, 40, 40, 40, 60]);
  assert.deepEqual(durations('1.3.0.1'), shots.map(() => 60));
  assert.deepEqual(durations(''), shots.map(() => 60));
});
