import test from 'node:test';
import assert from 'node:assert/strict';
import { loadTs } from './load-ts.mjs';

const { displaySettings, displaySettingsKey, visibleBadges } = loadTs('../src/shared/player-display.ts');
const settings = value => displaySettings({ ui: { [displaySettingsKey]: value } });
const current = { symbol: '疑', detail: '对局 ID 52' };
const row = { labels: [current], profile: { level: 20, rating: 2100 }, traceCount: 3 };
const observations = [
  { symbol: '疑', detail: '对局 ID 33', observedIn: 82, observedAt: 100 },
  { symbol: '效', detail: '对局 ID 54', observedIn: 82, observedAt: 100 },
];

test('profile evidence follows badge visibility and never assigns older observations to current labels', () => {
  const view = value => visibleBadges(row, settings(value), 'profile', { observedWarnings: '疑、效、远、空', observations, currentMatchId: 101 });
  assert.deepEqual(view({}).map(b => b.symbol), ['疑', '标', '小']);
  const visible = view({ showPreviousTags: true, hidden: ['空', '标'], pages: { profile: { placements: { 小: 'hidden' } } } });
  assert.deepEqual(visible.map(b => b.symbol), ['疑', '远', '效']);
  assert.equal(visible[0].detail, current.detail);
  assert.equal(visible[0].previous, false);
  assert.equal(visible[0].evidence, undefined);
  assert.equal(visible[1].previous, true);
  assert.equal(visible[1].evidence, undefined);
  assert.equal(visible[2].evidence.observedAt, 100);
  assert.equal(visible[2].detail, '对局 ID 54');
});

test('current evidence uses only a matching observation and retains bilingual samples', () => {
  const { setLocale } = loadTs('../src/i18n/index.ts');
  const tag = { ...current, detailEn: 'Match ID 52' };
  const fresh = { ...tag, observedAt: 201, observedIn: 101 };
  const read = () => visibleBadges({ ...row, labels: [tag] }, settings({}), 'profile', {
    observations: [...observations, fresh], currentMatchId: 101,
  })[0];
  assert.equal(read().evidence.observedAt, 201);
  try {
    setLocale('en');
    assert.equal(read().detail, 'Match ID 52');
    assert.equal(read().evidence.observedAt, 201);
  } finally {
    setLocale('zh-CN');
  }
});
