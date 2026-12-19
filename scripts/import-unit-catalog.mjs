// 从 BA-Units 当前导出与历史提交生成随 BAX 打包的单位目录。
import { execFileSync } from 'node:child_process';
import { copyFile, mkdir, readFile, readdir, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const project = fileURLToPath(new URL('../', import.meta.url));
const source = path.resolve(process.argv[2] ?? 'C:/Projects/BA-Units');
const assets = process.argv[3];
const destination = path.join(project, 'crates/bax-core/src/unit-catalog');
const known = new Map([
  ['1.1.0.2', 'ed40c89'],
  ['1.1.1.1', 'dcfbca0'],
  ['1.2.0.3', '00116fd'],
  ['1.2.2.1', '148a890'],
  ['1.3.0', '97c654c'],
  ['1.5.0.1', null],
]);

const iconDir = path.join(project, 'public/unit-icons');
const icons = new Set(await readdir(iconDir));
const thumbnail = name => name && icons.has(`${name}.webp`) ? `${name}.webp` : null;
const translations = new Map();
// 这些中文标签在导出表中对应多个英文拼写，统一归并至已有界面用词。
const sharedCaptions = new Map([
  ['弹药 · 高爆弹头', 'Ammunition · High explosive warhead'],
  ['弹药 · 集束弹头', 'Ammunition · Cluster warhead'],
  ['弹药 · ATACMS弹道导弹, 集束弹头', 'Ammunition · ATACMS cluster missile'],
  ['装甲组件 · 附加装甲', 'Armor package · Additional armor'],
  ['外侧挂架 · 电子对抗吊舱', 'Outer pylons · ECM pod'],
]);
const read = async (file, ref) => {
  const relative = `output/${file}`;
  const raw = ref
    ? execFileSync('git', ['show', `${ref}:${relative}`], { cwd: source, maxBuffer: 8 * 1024 * 1024 })
    : await readFile(path.join(source, relative));
  return JSON.parse(raw);
};

await mkdir(destination, { recursive: true });
for (const [version, ref] of known) {
  const [manifest, data, chinese, english] = await Promise.all([
    read('manifest.json', ref), read('database.json', ref),
    read('localization/chi.json', ref), read('localization/eng.json', ref),
  ]);
  if (manifest.game_version !== version) {
    throw new Error(`Expected ${version} at ${ref ?? source}, got ${manifest.game_version}`);
  }
  const normalize = loc => new Map(Object.entries(loc).map(([k, v]) => [k.toLowerCase(), v]));
  const [zh, en] = [normalize(chinese), normalize(english)];
  const label = key => key ? (en.get(key.toLowerCase()) ?? key) : null;
  const caption = key => key ? (zh.get(key.toLowerCase()) || label(key)) : null;
  if (assets) {
    const names = new Set([...data.Units.map(u => u.ThumbnailFileName), ...data.Options.map(o => o.ThumbnailOverride)]);
    for (const name of names) {
      if (!name || /[\\/]/.test(name) || icons.has(`${name}.webp`)) continue;
      const file = `${name}.webp`;
      try {
        await copyFile(path.join(assets, file), path.join(iconDir, file));
        icons.add(file);
      } catch (e) {
        if (e.code !== 'ENOENT') throw e;
      }
    }
  }
  const modifications = new Map(data.Modifications.map(row => [row.Id, row]));
  const groups = new Map();
  const options = Object.fromEntries(data.Options.map(option => {
    const group = modifications.get(option.ModificationId);
    if (!group) throw new Error(`Option ${option.Id} is missing modification ${option.ModificationId}`);
    if (!groups.has(group.UnitId)) groups.set(group.UnitId, new Set());
    groups.get(group.UnitId).add(group.Id);
    const keys = [group.UIName, option.UIName];
    const config = keys.map(caption).filter(Boolean).join(' · ');
    translations.set(config, sharedCaptions.get(config) ?? keys.map(label).filter(Boolean).join(' · '));
    return [option.Id, [group.UnitId, group.Id, group.Order, option.Cost,
      // Suffixes are literals: localizing V resolves to an unrelated rank.
      option.ReplaceUnitId, label(option.ReplaceUnitName), option.ConcatenateWithUnitName || null,
      config,
      thumbnail(option.ThumbnailOverride)]];
  }));
  const units = Object.fromEntries(data.Units.map(unit => [unit.Id, {
    name: unit.HUDName?.trim() || unit.Name?.trim() || null,
    category: unit.CategoryType,
    role: unit.Role,
    base_cost: unit.Cost >= 0 ? unit.Cost : null,
  }]));
  const unit_countries = Object.fromEntries(data.Units
    .filter(unit => unit.CountryId === 1 || unit.CountryId === 2)
    .map(unit => [unit.Id, unit.CountryId]));
  const appearances = Object.fromEntries(data.Units.map(unit => [unit.Id,
    [thumbnail(unit.ThumbnailFileName), groups.get(unit.Id)?.size ?? 0]]));
  const specializations = Object.fromEntries(data.Specializations.filter(s => s.ShowInHangar)
    .map(s => [s.Id, [s.CountryId, caption(s.UIName)]]));
  const unitSpecs = {};
  for (const row of data.SpecializationAvailabilities) {
    if (specializations[row.SpecializationId]) {
      (unitSpecs[row.UnitId] ??= []).push(row.SpecializationId);
    }
  }
  const unit_specs = Object.fromEntries(Object.entries(unitSpecs)
    .map(([id, ids]) => [id, [...new Set(ids)].sort((a, b) => a - b)]));
  const catalog = { version, units, appearances, options, specializations, unit_specs, unit_countries };
  await writeFile(path.join(destination, `${version}.json`), JSON.stringify(catalog) + '\n');
  if (!ref) {
    const countries = Object.fromEntries(Object.entries(specializations).map(([id, [country]]) => [id, country]));
    await writeFile(path.join(project, 'crates/bax-engine/src/spec-units.json'), JSON.stringify({ version, countries }) + '\n');
  }
  console.log(`${version}: ${data.Units.length} units, ${data.Options.length} options`);
}
const sorted = [...translations].filter(([zh, en]) => zh !== en)
  .sort(([a], [b]) => a < b ? -1 : a > b ? 1 : 0);
await writeFile(path.join(project, 'src/i18n/loadouts-en.json'), JSON.stringify(Object.fromEntries(sorted), null, 2) + '\n');
