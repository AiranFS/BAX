import { readFile, writeFile, stat } from 'node:fs/promises';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const upstream = 'JohnJinHM/BAX';
const stable = /^(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)$/;

function checkVersion(value) {
  if (typeof value !== 'string' || !stable.test(value)) throw new Error('发布版本必须是 X.Y.Z');
  return value.split('.').map(BigInt);
}

function validateSignature(signature, name, version) {
  if (!signature || !/^[A-Za-z0-9+/=\r\n]+$/.test(signature)) throw new Error(`无效签名：${name}`);
  const comment = Buffer.from(signature, 'base64').toString('utf8')
    .split(/\r?\n/).find(line => line.startsWith('trusted comment: '));
  const fields = comment?.slice('trusted comment: '.length).split('\t');
  if (!fields?.includes(`file:${name}`) || !fields.includes(`version:${version}`)) {
    throw new Error(`签名中的安装包或版本与更新清单不符：${name}`);
  }
}

export async function releaseManifest(directory, version, notes = '', repository = process.env.GITHUB_REPOSITORY || upstream) {
  const target = checkVersion(version);
  if (!/^[A-Za-z0-9][A-Za-z0-9-]*\/[A-Za-z0-9_-][A-Za-z0-9_.-]*$/.test(repository)) {
    throw new Error('无效的 GITHUB_REPOSITORY');
  }
  const tag = repository.toLowerCase() === upstream.toLowerCase() ? 'v' + version : 'custom-v' + version;
  const name = `BAX_${version}_x64-setup.exe`;
  const file = path.join(directory, name);
  if (!(await stat(file)).size) throw new Error(`安装包为空：${name}`);
  const signature = (await readFile(`${file}.sig`, 'utf8')).trim();
  validateSignature(signature, name, version);
  const installer = { signature, url: `https://github.com/${repository}/releases/download/${tag}/${name}` };
  // 已安装的旧客户端仍会按原 target 查询更新。
  const platforms = { 'windows-x86_64': installer, 'windows-x86_64-full': installer, 'windows-x86_64-lite': installer };
  let deltaV1;
  let sidecar;
  try { sidecar = await readFile(path.join(directory, 'delta-v1.json'), 'utf8'); }
  catch (e) { if (e.code !== 'ENOENT') throw e; }
  if (sidecar) {
    deltaV1 = JSON.parse(sidecar);
    validateSignature(deltaV1.signature, name, version);
    const from = checkVersion(deltaV1.from);
    const index = from.findIndex((part, i) => part !== target[i]);
    if (index === -1 || from[index] > target[index] || !deltaV1.signature ||
        !Number.isSafeInteger(deltaV1.size) || deltaV1.size <= 0 || deltaV1.size > 128 * 1024 ** 2 ||
        !Number.isSafeInteger(deltaV1.output) || deltaV1.output <= 0 || deltaV1.output > 256 * 1024 ** 2 ||
        deltaV1.size !== (await stat(file + '.from-' + deltaV1.from + '.bxd')).size)
      throw new Error('Invalid delta metadata');
  }
  return { ...(deltaV1 && { deltaV1 }), version, notes, pub_date: new Date().toISOString(), platforms };
}

if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) {
  const [directory, version, notesFile] = process.argv.slice(2);
  const notes = notesFile ? await readFile(notesFile, 'utf8') : `BAX ${version}：详见 Release 说明。`;
  const manifest = await releaseManifest(directory, version, notes);
  await writeFile(path.join(directory, 'latest.json'), JSON.stringify(manifest, null, 2) + '\n');
}
