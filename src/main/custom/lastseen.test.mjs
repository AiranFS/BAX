import test from 'node:test';
import assert from 'node:assert/strict';
import { loadTs } from '../../../tests/load-ts.mjs';

const { sample, validRect, validList, dragRect, validPreview, track } = loadTs('../src/main/custom/lastseen-model.ts');

test('Last seen: reverse drag and strict normalized xyxy including float32 collapse', () => {
  assert.deepEqual(dragRect({ x: 1, y: 0.8 }, { x: 0, y: 0.1 }), [0, 0.1, 1, 0.8]);
  assert.ok(validRect([0, 0, 1, 1]));
  for (const r of [[0,0,0,1], [0,1,1,0], [-1,0,1,1], [0,0,1,1.1], [NaN,0,1,1],
    [0,0,1,Infinity], [0,0,1], ['0',0,1,1], [0.5,0,0.500000001,1]]) assert.equal(validRect(r), false);
});

test('Last seen: a draft accepts zero through sixteen valid zones', () => {
  assert.ok(validList([]));
  const zones = Array(16).fill([0,0,1,1]);
  assert.ok(validList(zones));
  assert.equal(validList([...zones, zones[0]]), false);
  assert.equal(validList([[0,0,1,0]]), false);
});

test('Last seen: 3×3 per-channel numeric median at native resolution', () => {
  const calls = [];
  const ctx = { getImageData(...args) {
    calls.push(args);
    return { data: Uint8ClampedArray.from([0,1,10,99,100,110,120,240,255].flatMap((n,i) => [n, 255-n, i, 255])) };
  } };
  for (const pos of [0,0.5,1]) assert.deepEqual(sample(ctx, 100, 50, { x: pos, y: pos }), [100,155,4]);
  assert.deepEqual(calls, [[0,0,3,3], [49,24,3,3], [97,47,3,3]]);
  assert.deepEqual(sample({ getImageData: () => ({ data: [42,10,20,255] }) }, 1, 1, { x: 1, y: 0 }), [42,10,20]);
});

test('Last seen: preview payload distinguishes auto, HUD, user and nullable layers', () => {
  const frame = { frame: 1, width: 100, height: 50, image: 'data:image/png;base64,iVBORw==',
    detections: [], minimap: null, bax: [0,0,1,1], exclusions: [], hud: [[0,0,0.2,0.1]] };
  assert.ok(validPreview(frame));
  for (const patch of [{ width: 0 }, { image: 'remote' }, { frame: 0.1 }, { hud: null },
    { minimap: [0,0,0,0] }, { exclusions: [[0,0,1,2]] }]) assert.equal(validPreview({ ...frame, ...patch }), false);
});

test('Last seen: both tracks keep references visible, latest at right, finite geometry', () => {
  for (const [keys, ref] of [[['capture_fps','overlay_fps'],60], [['total_vision_ms','gpu_cs_ms','detect_ms','inference_ms'],8]]) {
    const rows = [NaN, 2 * ref].map(n => Object.fromEntries(keys.map(key => [key,n])));
    const t = track(rows, keys, ref);
    assert.ok(t.refY > 6 && t.refY < 96);
    assert.equal(t.lines.length, keys.length);
    for (const line of t.lines) {
      assert.equal(line.latest, 2 * ref);
      assert.match(line.points, /^0,96 600,[0-9.]+$/);
    }
    assert.equal(track([], keys, ref).lines[0].points, '');
    assert.match(track([rows[0]], keys, ref).lines[0].points, /^600,96$/);
  }
});
