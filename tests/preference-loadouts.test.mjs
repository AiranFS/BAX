import test from 'node:test';
import assert from 'node:assert/strict';
import { loadTs } from './load-ts.mjs';
const { preferenceLoadouts } = loadTs('../src/main/preference-loadouts.ts');

test('preference rows use exact catalog captions and keep unrecognized entries', () => {
  const rows = preferenceLoadouts(['弹舱 · 16x AGM-158 JASSM', '弹舱 · 其他', '内侧挂架 · 2x Kh-31P反辐射导弹']);
  assert.equal(rows[0].name, 'Kh-31P');
  assert.equal(rows[0].flip, false);
  assert.equal(rows[1].flip, true);
  assert.equal(rows[1].name, 'JASSM');
  assert.equal(rows[1].count, 16);
  assert.equal(rows[1].slot, 60);
  assert.equal(rows[2].source, '弹舱 · 其他');
  assert.equal(rows[2].slot, undefined);
  const [ground] = preferenceLoadouts(['武器系统 · 16x 导弹'], true);
  assert.equal(ground.source, '武器系统 · 16x 导弹');
  assert.equal(ground.slot, undefined);
});

test('team display totals equal labels across slots and retains the source captions', () => {
  const slots = ['中间挂架 · 2x Kh-58UShK反辐射导弹', '内侧挂架 · 2x Kh-58UShK反辐射导弹'];
  const rows = preferenceLoadouts([...slots, '弹舱 · 其他']);
  assert.equal(rows.length, 2);
  assert.equal(rows[0].count, 4);
  assert.deepEqual(rows[0].sources, slots);
  assert.equal(rows[1].source, '弹舱 · 其他');
});

test('uncatalogued quantities combine without merging free text or nearby variants', () => {
  const rows = preferenceLoadouts(['A · 2x Sample', 'B · 3× Sample', 'C · 1x Sample B', 'D · Sample']);
  assert.deepEqual(rows.map(r => [r.name, r.count]), [['Sample', 5], ['Sample B', 1], ['Sample', null]]);
});

const { setLocale } = loadTs('../src/i18n/index.ts');
const { options } = loadTs('../crates/bax-core/src/unit-catalog/1.5.0.1.json');
const captions = (...ids) => ids.map(id => options[id][7]);

for (const [unit, ids, name, count, slot] of [
  ['Su-57', [1106, 1114], 'PBK-500U', 4, 94],
  ['F-35B', [1039, 1044], 'GBU-55 1000lb', 2, 46],
]) {
  test(unit + ' merges mirrored bays before localization, regardless of slot order', () => {
    try {
      for (const locale of ['zh-CN', 'en']) {
        setLocale(locale);
        for (const sources of [captions(...ids), captions(...ids).reverse()]) {
          const rows = preferenceLoadouts(sources);
          assert.equal(rows.length, 1);
          assert.equal(rows[0].name, name);
          assert.equal(rows[0].count, count);
          assert.equal(rows[0].slot, slot);
          assert.deepEqual(rows[0].sources, sources);
        }
      }
    } finally { setLocale('zh-CN'); }
  });
}

test('an alias shares its icon but keeps its own count; ambiguous captions keep exact slot mappings', () => {
  const [single] = preferenceLoadouts(captions(3084));
  assert.equal(single.name, 'PBK-500U');
  assert.equal(single.count, 1);
  assert.equal(single.slot, 94);
  const rows = preferenceLoadouts(['内侧挂架', '左舷挂架', '外侧挂架'].map(slot =>
    slot + ' · 4x 地狱火反坦克导弹(Hellfire)'));
  assert.deepEqual(rows.map(row => row.slot), [10, 12, undefined]);
  assert.equal(preferenceLoadouts(captions(1106), true)[0].slot, undefined);
});

test('Su-35S uses recorded options: mixed mounts are expanded before totals and tooltips', () => {
  const ids = [2000, 1129, 1118];
  const sources = captions(...ids);
  const rows = preferenceLoadouts(sources, false, 169, ids);
  assert.deepEqual(rows.map(r => [r.name, r.count]), [['R-37',4], ['R-77-1',2], ['电子对抗吊舱',null]]);
  assert.deepEqual(rows[0].sources, sources.slice(0, 2));
  assert.deepEqual(rows[1].sources, [sources[1]]);
  assert.deepEqual(rows.slice(0,2).map(r => r.slot), [98,101]);
  const other = [1999, 1129, 1117];
  const alternatives = preferenceLoadouts(captions(...other), false, 169, other);
  assert.deepEqual(alternatives.slice(0, 2).map(r => [r.name, r.count]), [['R-37',4], ['R-77-1',4]]);
});

test('actual choices include secondary entries and repeated mounts, with no implicit defaults', () => {
  for (const [model, ids, expected] of [
    [44, [1106,1114], [['PBK-500U',4], ['R-73',2]]],
    [295, [1039,1044], [['GBU-55 1000lb',2], ['AMRAAM',2]]],
    [169, [1133], [['R-77-1',6]]],
    [169, [1130], [['副油箱',1]]],
  ]) {
    const rows = preferenceLoadouts(captions(...ids), false, model, ids);
    assert.deepEqual(rows.map(r => [r.name,r.count]), expected);
  }
  const archived = ['中间挂架 · 4x 旧版选项'];
  assert.equal(preferenceLoadouts(archived, false, 307, [null])[0].name, '旧版选项');
  assert.equal(preferenceLoadouts(archived, false, 307, [1129])[0].name, '旧版选项');
});
