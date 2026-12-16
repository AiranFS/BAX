import test from 'node:test';
import assert from 'node:assert/strict';
import { loadTs } from './load-ts.mjs';

const preferences = () => loadTs('../src/main/settings/preferences.ts');

test('settings find bilingual keywords across groups, preserving the forecast opt-in', () => {
  const { findSettings } = preferences();
  for (const [query, key] of [
    ['  GameLogs ', 'logs'], ['导入日志', 'logs'], ['透明度', 'overlay-layout'],
    ['HOTKEY', 'hotkeys'], ['font size', 'type'], ['补取', 'data-health'], ['cache', 'data-health'],
    ['轻量', 'startup'], ['性能', 'startup'], ['后台', 'startup'], ['Lightweight', 'startup'], ['performance', 'startup'],
  ]) assert.ok(findSettings('all', query).has(key), query);
  assert.equal(findSettings('data', 'hotkey').size, 0);
  assert.equal(findSettings('all', '空军预测').size, 0);
  assert.ok(findSettings('all', '空军预测', true).has('player-display'));
});

test('update shortcut resets both filters and reveals the update section', () => {
  const { group, query, visible, reset } = preferences().usePreferences(() => false);
  group.value = 'data';
  query.value = 'backup';
  assert.ok(!visible.value.has('app-update'));
  reset();
  assert.ok(visible.value.has('app-update'));
  for (const term of ['检查更新', 'update']) {
    query.value = term;
    assert.deepEqual([...visible.value], ['app-update']);
  }
});

const fresh = { current: null, replay: null, ui: {}, selfId: null, reminders: [] };
test('skip persists across launches and still allows a manual restart', async () => {
  const { shouldOpenGuide } = preferences();
  assert.equal(await shouldOpenGuide(fresh, 'auto', async () => []), true);
  const skipped = { ...fresh, ui: { 'ui.onboarding': { dismissed: true } } };
  assert.equal(await shouldOpenGuide(skipped, 'auto', async () => []), false);
  assert.equal(await shouldOpenGuide(skipped, 'manual', async () => [{}]), true);
});

test('existing profiles, active games and uncertain history are left alone', async () => {
  const { shouldOpenGuide } = preferences();
  for (const old of [{ selfId: 30 }, { ui: { 'ui.skin': {} } }, { current: {} }, { replay: {} }, { reminders: [{}] }]) {
    assert.equal(await shouldOpenGuide({ ...fresh, ...old }, 'auto', async () => []), false);
  }
  assert.equal(await shouldOpenGuide(fresh, 'auto', async () => [{}]), false);
  assert.equal(await shouldOpenGuide(fresh, 'auto', async () => { throw new Error('busy'); }), false);
});

test('search starts across categories, can narrow results and returns to the previous page', () => {
  const { group, query, visible, reset } = preferences().usePreferences(() => false);
  assert.equal(group.value, 'general');
  group.value = 'players';
  query.value = 'overlay';
  assert.equal(group.value, 'all');
  assert.ok(visible.value.has('player-display'));
  assert.ok(visible.value.has('overlay-layout'));
  group.value = 'overlay';
  assert.ok(!visible.value.has('player-display'));
  query.value = 'overlay opacity';
  assert.deepEqual([...visible.value], ['overlay-layout']);
  query.value = '';
  assert.equal(group.value, 'players');
  reset();
  assert.equal(group.value, 'general');
});

test('search targets individual overlay and color sections', () => {
  const { findSettings } = preferences();
  for (const [query, id] of [
    ['分阶段缩放', 'overlay-window'], ['adaptive', 'overlay-window'], ['自由侧栏', 'overlay-window'],
    ['吸附边缘', 'overlay-window'], ['自动展开', 'overlay-behavior'], ['overlay sound', 'overlay-alerts'],
    ['回放配色', 'replay-colors'], ['比赛记录玩家配色', 'report-colors'],
  ]) assert.deepEqual([...findSettings('all', query)], [id]);
  for (const term of ['air prediction', 'forecast']) assert.equal(findSettings('all', term).size, 0);
});
