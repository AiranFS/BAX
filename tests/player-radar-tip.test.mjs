import test from 'node:test';
import assert from 'node:assert/strict';
import {loadTs} from './load-ts.mjs';
const { surpassedPercent, radarDetail, distributionCache } = loadTs('../src/shared/radar-tip.ts');
test('percentage is the share strictly surpassed, reversed for lower losses, and absent for missing samples', () => {
  assert.equal(surpassedPercent([1,2,2,4],2,false),25);
  assert.equal(surpassedPercent([1,2,2,4],2,true),25);
  assert.equal(surpassedPercent([1,2,4],1,true),200/3);
  assert.equal(surpassedPercent([],4,false),null);
  assert.equal(surpassedPercent([1],null,false),null);
  assert.equal(surpassedPercent([0,0,0],0,false),0);
});
test('each radar axis lays out population, mean and reference, range, then method', () => {
  assert.equal(radarDetail(25,'10','8','5','12','按场平均。'),
    '超过了 25% 的玩家（本机归档）\n\n场均 10 · 基准 8\n低值 5 · 高值 12\n\n计算方式：按场平均。');
  assert.match(radarDetail(null,'–','8','5','12','方法'),/^暂无可比较的样本/);
  assert.match(radarDetail(surpassedPercent(Array.from({length:200},(_,i)=>i),199),'','','','',''),/^超过了 99.5%/);
  assert.doesNotMatch(radarDetail(99.999,'','','','',''),/超过了 100%/);
});
test('two charts share a pending read, cache by archive revision and retry failed reads',async () => {
  let calls=0;
  const cache=distributionCache(async () => { if (++calls===2) throw Error('busy'); return {n:calls}; });
  const [a,b]=await Promise.all([cache('1'),cache('1')]); assert.equal(a,b); assert.equal(calls,1);
  await assert.rejects(cache('2')); assert.deepEqual(await cache('2'),{n:3});
});

test('read-only and compact radars keep their theme layers without nested interactions', async () => {
  const { createServer } = await import('vite');
  const { default: vue } = await import('@vitejs/plugin-vue');
  const { h } = await import('vue');
  const { renderToString } = await import('vue/server-renderer');
  const server = await createServer({ configFile: false, plugins: [vue(), {
    name: 'offline-snapshot',
    transform(_, id) {
      if (id.endsWith('/src/shared/engine.ts'))
        return 'export const useSnapshot = () => ({value: null}), commands = {};';
    },
  }], appType: 'custom', server: { middlewareMode: true, watch: null, hmr: false, ws: false },
  optimizeDeps: { noDiscovery: true, include: [] }, logLevel: 'error' });
  try {
    const { default: Radar } = await server.ssrLoadModule('/src/shared/PlayerRadar.vue');
    const { combatAxes, preferenceAxes } = loadTs('../src/shared/player-analysis.ts');
    const { default: Performance } = await server.ssrLoadModule('/src/main/career/PerformanceRadar.vue');
    const values = combatAxes.map(a => a.median);
    const samples = {games: 8, destructionGames: 7, lossGames: 6, efficiencyGames: 7};
    const history = await renderToString(h(Performance, { values, samples, compare: false, referenceLabel:'base',
      history: true, comparison: values.map(v => v * .85) }));
    assert.equal((history.match(/tabindex="0"/g) ?? []).length, 4);
    assert.match(history, /有效对局 7 场/);
    assert.match(history, /class="[^"]*historical-reference/);
    assert.doesNotMatch(history, /class="benchmark"/);
    const match = await renderToString(h(Performance, { values, compare:true, referenceLabel:'base', comparison: values }));
    assert.doesNotMatch(match, /tabindex=|historical-reference/);
    assert.match(match, /class="benchmark"/);
    for (const [axes, mode] of [[combatAxes, 'readOnly'], [preferenceAxes, 'readOnly'], [preferenceAxes, 'compact']]) {
      const markup = await renderToString(h(Radar, { [mode]: true, axes, title: 'test', games: 3,
        values: axes.map(a => a.median) }));
      assert.match(markup, /class="ticks"/);
      assert.match(markup, /class="heat"/);
      assert.equal((markup.match(/<rect[^>]*class="dial"/g) ?? []).length, axes.length);
      assert.equal(/class="radar [^"]*preference/.test(markup), axes === preferenceAxes);
      assert.doesNotMatch(markup, /tabindex=/);
    }
  } finally { await server.close(); }
});
