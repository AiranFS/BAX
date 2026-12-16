import test from 'node:test';
import assert from 'node:assert/strict';
import { loadTs } from './load-ts.mjs';

const review = () => loadTs('../src/main/review.ts');

test('back restores report folds, scroll and history scope independently of a new timed target', () => {
  globalThis.location = { search: '?tab=history' };
  const nav = loadTs('../src/main/navigation.ts');
  nav.openStudyHistory({ accountId: 23, map: 'Hill' }, 401);
  nav.historyExpanded.value = true;
  nav.historyLimit.value = 300;
  nav.historyScroll.value = 613;
  const state = { scroll: 945, profiles: true, expanded: 34, players: [23, 34] };
  nav.openReplay({ id: 401, observer: 23, atSeconds: 17 }, state);
  nav.openReplay({ id: 401, observer: 23, atSeconds: 80 });
  assert.equal(nav.selectedReplay.value.atSeconds, 80);
  nav.goBack();
  assert.equal(nav.selectedReplay.value.atSeconds, 17);
  nav.goBack();
  assert.equal(nav.historyFilter.value.accountId, 23);
  assert.deepEqual([nav.selectedMatch.value, nav.historyExpanded.value, nav.historyLimit.value, nav.historyScroll.value], [401, true, 300, 613]);
  assert.deepEqual(nav.reportReturn.value, state);
  nav.selectMatch(402);
  assert.equal(nav.reportReturn.value, null);
  nav.openPlayer(44);
  nav.openPlayerPreview({ id: 402, map: 'Hill' });
  nav.openReplay({ id: 402, observer: 44, atSeconds: 0 }, state);
  nav.goBack();
  assert.deepEqual(nav.playerPreview.value, { id: 402, map: 'Hill' });
  assert.equal(nav.selectedPlayer.value, 44);
  assert.deepEqual(nav.reportReturn.value, state);
});

test('events have ten seconds of lead-in, invalid times have no action and bookmarks are exact', () => {
  const { leadIn, positionReplay, captureTime } = review();
  assert.equal(leadIn(4),0); assert.equal(leadIn(27),17);
  for (const time of [null, undefined, -1, NaN, Infinity]) assert.equal(leadIn(time), undefined);
  const actions = [];
  const viewer = { time: 27.9, seek: s => actions.push(['seek', s]), setPlaying: b => actions.push(['playing', b]) };
  positionReplay(viewer, 10, { id: 9, atSeconds: 8 });
  assert.deepEqual(actions, [], 'a different match cannot reposition this viewer');
  positionReplay(viewer, 10, { id: 10 });
  assert.deepEqual(actions.splice(0), [['playing', true]]);
  positionReplay(viewer, 10, { id: 10, atSeconds: leadIn(4) });
  assert.deepEqual(actions.splice(0), [['playing', false], ['seek', 0]]);
  const mark = captureTime(viewer);
  assert.equal(mark, 27);
  positionReplay(viewer, 10, { id: 10, atSeconds: mark });
  assert.deepEqual(actions, [['playing', false], ['playing', false], ['seek', 27]]);
});

test('window deltas match chart buckets including minute boundaries, refunds and a partial last minute', () => {
  const { teamCurve, intervalTotal, changeIndex, curveSecond } = review();
  const data = { minutes: 3, durationSecs: 128, teams: [{ team: 'alpha', valueByMinute: [310, -70, 20] }],
    players: [{ id: 9, team: 'alpha' }, { id: 10, team: 'bravo' }],
    sorties: [[9, 59, 8], [9, 60, 47], [10, 61, 99], [9, null, 90], [9, 96, 350, true], [9, 128, 81]]
      .map(([player, deathSecs, cost, refunded = false]) => ({ player, deathSecs, cost, refunded })) };
  const curve = teamCurve(data, 'alpha');
  assert.deepEqual(curve.lost, [8, 47, 81]);
  assert.deepEqual(intervalTotal(curve, 0, 1), { deployed: 310, lost: 8 });
  assert.deepEqual(intervalTotal(curve, 1, 3), { deployed: -50, lost: 128 });
  assert.deepEqual(changeIndex([curve]).map(m => [m.minute, m.team, m.metric, m.value]),
    [[0, 'alpha', 'deployed', 310], [2, 'alpha', 'lost', 81], [1, 'alpha', 'deployed', -70]]);
  assert.deepEqual(changeIndex([{ team: 'bravo', deployed: [0], lost: [0] }]), []);
  assert.equal(curveSecond(1.5, data), 90);
  assert.equal(curveSecond(3, data), 128);
  assert.equal(curveSecond(0, data), 0);
  assert.equal(curveSecond(1, { ...data, durationSecs: null, sorties: [], teams: [] }), undefined);
});

test('note export contains the saved note, tags and exact timestamps in chronological order', () => {
  const { notesText } = review();
  const journal = { revision: 3333, note: '第一行\nline two', tags: ['Hill', 'Review'],
    bookmarks: [{ atSeconds: 64, note: 'right' }, { atSeconds: 0, note: 'start' }] };
  const output = notesText('Match 204', journal);
  assert.match(output, /Match 204[\s\S]*第一行\r?\nline two[\s\S]*Hill, Review[\s\S]*0:00.*start[\s\S]*1:04.*right/);
  assert.doesNotMatch(output, /3333/);
  assert.equal(journal.bookmarks[0].atSeconds, 64);
});
