import test from 'node:test';
import assert from 'node:assert/strict';
import { loadTs } from './load-ts.mjs';

const { shallowRef } = loadTs('vue');
const { useSetting } = loadTs('../src/shared/settings.ts');

test('menu defaults below the lobby ready status and respects saved corner choices', () => {
  const snapshot = shallowRef(null);
  const overlay = useSetting(snapshot, 'ui.overlay');
  assert.equal(overlay.value.menuAnchor, 'menuBelow');
  snapshot.value = { ui: { 'ui.overlay': { menuScale: 1.1 } } };
  assert.equal(overlay.value.menuAnchor, 'menuBelow');
  for (const menuAnchor of ['menu', 'menuLeft', 'menuBelow']) {
    snapshot.value = { ui: { 'ui.overlay': { menuAnchor } } };
    assert.equal(overlay.value.menuAnchor, menuAnchor);
  }
});

test('loading defaults to the right for new and legacy automatic settings, preserving manual sides', () => {
  const snapshot = shallowRef(null);
  const overlay = useSetting(snapshot, 'ui.overlay');
  assert.equal(overlay.value.briefingSide, 'right');
  for (const [briefingSide, expected] of [['auto', 'right'], ['left', 'left'], ['right', 'right']]) {
    snapshot.value = { ui: { 'ui.overlay': { briefingSide, briefingScale: 1.2 } } };
    assert.equal(overlay.value.briefingSide, expected);
    assert.equal(overlay.value.briefingScale, 1.2);
  }
});

test('legacy sidebar preferences survive the switch to adaptive layout without scaling the game stages', () => {
  const sidebar = { width: 480, scale: 1.45, snapEdges: false, autoExpand: false, showPostMatch: false };
  const snapshot = shallowRef({ ui: { 'ui.overlay': sidebar } });
  const overlay = useSetting(snapshot, 'ui.overlay');
  assert.equal(overlay.value.adaptiveLayout, true);
  assert.equal(overlay.value.menuScale, 1);
  assert.deepEqual([overlay.value.briefingScale, overlay.value.battleScale, overlay.value.resultScale], [1, 1, 1]);
  for (const [key, value] of Object.entries(sidebar)) assert.equal(overlay.value[key], value);
});

test('switching back to free mode retains individual stage scales and fills missing stages', () => {
  const saved = { showExperimentalFeatures: true, adaptiveLayout: false, briefingScale: 0.8, resultScale: 1.3 };
  const overlay = useSetting(shallowRef({ ui: { 'ui.overlay': saved } }), 'ui.overlay');
  assert.equal(overlay.value.adaptiveLayout, false);
  assert.deepEqual([overlay.value.briefingScale, overlay.value.battleScale, overlay.value.resultScale], [0.8, 1, 1.3]);
  assert.equal(overlay.value.scale, 1);
});

test('out-of-range or malformed scales cannot collapse the overlay or exceed the slider bounds', () => {
  const saved = { briefingScale: 0, battleScale: -1, resultScale: 2 };
  const snapshot = shallowRef({ ui: { 'ui.overlay': saved } });
  const overlay = useSetting(snapshot, 'ui.overlay');
  assert.deepEqual([overlay.value.briefingScale, overlay.value.battleScale, overlay.value.resultScale], [0.8, 0.8, 1.3]);
  snapshot.value = { ui: { 'ui.overlay': { briefingScale: null, battleScale: '125%', resultScale: 1.15 } } };
  assert.deepEqual([overlay.value.briefingScale, overlay.value.battleScale, overlay.value.resultScale], [1, 1, 1.15]);
});
