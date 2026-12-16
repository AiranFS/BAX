import test from 'node:test';
import assert from 'node:assert/strict';
import { loadTs } from './load-ts.mjs';
const { dockStage, dockSize, boardCells, comparison, overlayMode, visibleRows } = loadTs('../src/shared/overlay-layout.ts');
const { OverlayAutomation } = loadTs('../src/shared/overlay-automation.ts');

const settings = { adaptiveLayout: true, autoExpand: true, showPostMatch: true, briefingScale: 1, battleScale: 1, resultScale: 1 };
const match = { matchId: 2, phase: 'loading', connection: 'connected', rosterKnown: true, players: [], connectingNames: [] };

test('the dock uses live phases, independent of mode, roster completeness and clock', () => {
  for (const mode of ['ranked', 'custom', 'pve', 'unknown']) {
    for (const [phase, target] of Object.entries({ waitingRoom: 'briefing', loading: 'briefing', deployment: 'battle', inBattle: 'battle', ended: 'result' })) {
      assert.equal(dockStage({ ...match, mode, phase, rosterKnown: false }, settings, false, false), target);
    }
  }
  assert.equal(dockStage({ ...match, connection:'reconnecting' }, settings), 'briefing');
  assert.equal(dockStage({ ...match, phase:'inBattle', connection:'reconnecting' }, settings), 'battle');
  assert.equal(dockStage({ ...match, phase:'ended', connection:'disconnected' }, settings), 'menu');
  assert.equal(dockStage(null, settings), 'menu');
  assert.equal(dockStage(null, settings, true), null);
  assert.equal(dockStage(null, {...settings, adaptiveLayout:false}), null);
  const size = dockSize({stage:'menu', viewport:{width:3840,height:2160}},false,2,{...settings, menuScale:1.2});
  assert.equal(size.width,320);
  assert.equal(size.zoom,1.2);
  assert.equal(dockStage(match, settings, true, false), null);
  assert.equal(dockStage(match, settings, false, true), null);
  assert.equal(dockStage(match, { ...settings, adaptiveLayout: false }), null);
  assert.equal(dockStage({ ...match, phase:'ended' }, { ...settings, showPostMatch:false }), 'menu');
});

test('a transient viewport loss preserves the dock, but a game move or resize takes effect', () => {
  const { nextViewport } = loadTs('../src/shared/overlay-layout.ts');
  const game = { x:-3840, y:0, width:3840, height:2160 };
  assert.equal(nextViewport(null, game), game);
  assert.equal(nextViewport(game, null), game);
  assert.equal(nextViewport(game, {...game}), game);
  const moved = {...game, x:0, width:1920, height:1080};
  assert.equal(nextViewport(game, moved), moved);
  assert.equal(nextViewport(moved, {...moved, y:40}).y, 40);
});

test('deployment changes anchors immediately; only the collapse threshold controls the list', () => {
  const prefs = { ...settings, collapseBeforeBattleSecs:60 };
  for (const mode of ['ranked', 'unknown', 'custom', 'pve']) {
    const m = { ...match, mode, phase:'deployment', clock:{startAt:61_000} };
    const auto = new OverlayAutomation();
    auto.update({...match, rosterKnown:false},prefs,0,'briefing');
    assert.equal(auto.update(m,prefs,1000,'battle'),false);
    assert.equal(dockStage(m,prefs,false,false,true),'battle');
    assert.equal(auto.update(m,prefs,11000,'battle'),null);
    assert.equal(auto.update({...m,phase:'inBattle'},prefs,62000,'battle'),null);
    const late = new OverlayAutomation();
    assert.equal(late.update(m,prefs,0,'battle'),true);
    assert.equal(late.update(m,prefs,1000,'battle'),false);
    assert.equal(new OverlayAutomation().update(m,{...prefs,autoExpand:false},1000,'battle'),null);
  }
});

test('briefing keeps its anchor as the waiting room resolves to a match mode', () => {
  const { dockPlacement } = loadTs('../src/shared/overlay-layout.ts');
  const viewport = { x:0, y:0, width:3840, height:2160 };
  for (const [briefingSide, anchor] of [['left', 'briefing'], ['right', 'briefingRight']]) {
    const prefs = { ...settings, briefingSide };
    for (const mode of ['ranked', 'custom', 'pve', 'unknown']) {
      const place = m => dockPlacement({ stage: dockStage(m, prefs), viewport }, prefs).stage;
      assert.equal(place({ ...match, phase:'waitingRoom', mode:'unknown', rosterKnown:false }), anchor);
      assert.equal(place({ ...match, mode }), anchor);
      assert.equal(place({ ...match, mode, connection:'reconnecting' }), anchor);
      assert.equal(place({ ...match, mode, phase:'deployment' }), 'battle');
    }
  }
  assert.equal(dockPlacement(null, settings), null);
  assert.equal(dockPlacement({ stage:'menu', viewport }, { ...settings, menuAnchor:'menuBelow' }).stage, 'menuBelow');
});

test('only this match’s known report overrides live mode; editing a single-sided game adds no empty opponent', () => {
  const live = { ...match, mode:'unknown' };
  assert.equal(overlayMode(live, { matchId:2,mode:'custom' }), 'custom');
  assert.equal(overlayMode(live, { matchId:4,mode:'pve' }), 'unknown');
  assert.equal(overlayMode({...live,mode:'pve'},{matchId:2,mode:'unknown'}),'pve');
  const ally = [head('bravo',1),player];
  const projected = [...ally,head('alpha',0)];
  assert.deepEqual(visibleRows(projected,true),ally);
  assert.equal(visibleRows(projected,false),projected);
});

test('4K, 1080p and mixed DPI keep identical physical HUD proportions and scale stages independently', () => {
  for (const [width,height,dpr] of [[1920,1080,1],[3840,2160,1.5],[3840,2160,2],[3440,1440,1.25]]) {
    const viewport = { x:-width,y:0,width,height };
    const size = (stage, pair, prefs = settings) => dockSize({stage, viewport}, pair, dpr, prefs);
    const pixels = s => s.width * s.zoom * dpr;
    assert.ok(Math.abs(pixels(size('briefing',true)) * 1080 / height - 456) < .01);
    assert.ok(pixels(size('briefing',false)) < pixels(size('briefing',true)));
    assert.ok(Math.abs(pixels(size('battle',false)) * 1080 / height - 296) < .01);
    const custom = { ...settings, resultScale:1.25 };
    assert.equal(pixels(size('battle',false,custom)), pixels(size('battle',false)));
    assert.ok(Math.abs(pixels(size('result',false,custom)) / pixels(size('result',false)) - 1.25) < .001);
  }
  const tiny = dockSize({stage:'briefing',viewport:{width:640,height:360}}, true, 1.5, { ...settings, briefingScale:1.3 });
  assert.ok(tiny.width*tiny.zoom*1.5 <= 640);
});

test('no clock: a custom deployment folds immediately, even if ranked air predictions are enabled', () => {
  const auto = new OverlayAutomation();
  const deployment = { ...match, phase:'deployment', mode:'custom', clock:null };
  const prefs = { ...settings, airPredictionEnabled:true };
  assert.equal(auto.update(deployment,prefs,0,'battle'),false);
  assert.equal(auto.update(deployment,prefs,10_000,'battle'),null);
  assert.equal(auto.update({ ...deployment, phase:'inBattle' },prefs,11_000,'battle'),null);
});

const head = (key,count=2) => ({kind:'head',group:{ key },count});
const player = {kind:'player'};
test('board follows A/B despite friendly-first order, keeps unmatched rows and spectators; one side stays single', () => {
  const list = [head('bravo',1),player,head('alpha'),player,player,head('spectators',1),player];
  assert.deepEqual(boardCells(list), ['1 / 2','2 / 2','1 / 1','2 / 1','3 / 1','4 / 1 / auto / -1','5 / 1 / auto / -1']);
  assert.equal(boardCells([head('alpha'),player,player]), null);
  assert.equal(boardCells([head('alpha'),player,player,head('bravo',0)]), null);
  assert.equal(boardCells([head('likely-mine'),player,head('waiting'),player]), null);
});

test('compare only like-for-like teams; never predict from observers, absent sides or PvE', () => {
  const a = {key:'alpha',count:2,rated:2,averageValue:2400};
  const b = {key:'bravo',count:2,rated:2,averageValue:2000};
  const spec = {key:'spectators', count:1, rated:1, averageValue:3800};
  const full = comparison('custom',[b,spec,a]);
  assert.equal(full.left,a);
  assert.equal(full.right,b);
  assert.ok(Math.abs(full.share - 10/11) < .0001);
  for (const other of [{ ...b, count:3 }, { ...b, rated:1 }, { ...b, averageValue:null }])
    assert.equal(comparison('ranked',[a,other]).share, null);
  assert.equal(comparison('pve',[a,spec]),null);
  assert.equal(comparison('pve',[a,b]).share,null);
});

test('docked result is compact once; manual expansion survives late snapshots; free and opt-out behavior remain', () => {
  const auto = new OverlayAutomation();
  const end = { ...match, phase:'ended',endedAt:5000 };
  assert.equal(auto.update(match,settings,1000,'briefing'),true);
  assert.equal(auto.update(end,settings,5000,'result'),false);
  assert.equal(auto.update({...end},settings,6000,'result'),null);
  assert.equal(auto.update(end,settings,6001,null),true);
  assert.equal(auto.update(end,{ ...settings,autoExpand:false },6100,'result'),null);
});

test('free sidebar follows friendly-first order and suppresses incomplete or PvE predictions', () => {
  const a = { key:'alpha', count:5, rated:5, averageValue:1600 };
  const b = { key:'bravo', count:5, rated:5, averageValue:2000 };
  const full = comparison('ranked', [b, a], 'roster');
  assert.equal(full.left, b);
  assert.ok(Math.abs(full.share - 10/11) < .0001);
  for (const other of [{ ...b, rated:1 }, { ...b, count:4, rated:4 }]) {
    const partial = comparison('ranked', [other, a], 'roster');
    assert.equal(partial.left.averageValue, 2000);
    assert.equal(partial.share, null);
  }
  assert.equal(comparison('pve', [b, a], 'roster').share, null);
});
