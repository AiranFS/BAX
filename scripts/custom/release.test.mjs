import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdtemp, mkdir, writeFile, rm } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { releaseManifest } from '../release-manifest.mjs';

const version = '1.0.1';
const name = 'BAX_1.0.1_x64-setup.exe';
const signature = Buffer.from('untrusted comment: fixture\nAA==\ntrusted comment: timestamp:1\tfile:' + name + '\tversion:1.0.1\nAA==').toString('base64');

test('Fork feed uses custom tag, validates the delta and keeps all legacy aliases', async t => {
  const root = resolve('.local/sync-test');
  await mkdir(root, { recursive: true });
  const dir = await mkdtemp(join(root, 'manifest-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const file = join(dir, name);
  await writeFile(file, 'installer fixture');
  await writeFile(file + '.sig', signature);
  const old = process.env.GITHUB_REPOSITORY;
  t.after(() => {
    if (old === undefined) delete process.env.GITHUB_REPOSITORY;
    else process.env.GITHUB_REPOSITORY = old;
  });
  process.env.GITHUB_REPOSITORY = 'AiranFS/BAX';
  const feed = await releaseManifest(dir, version);
  assert.equal(feed.version, version);
  assert.equal(feed.deltaV1, undefined);
  assert.equal(Object.keys(feed.platforms).length, 3);
  for (const target of Object.values(feed.platforms)) {
    assert.equal(target.url, 'https://github.com/AiranFS/BAX/releases/download/custom-v1.0.1/' + name);
    assert.equal(target.signature, signature);
  }
  for (const bad of ['v1.0.1', '1.0.1-rc', '01.0.1', '1.0.1+dev', '1.0.1\n']) {
    await assert.rejects(releaseManifest(dir, bad), /X.Y.Z/);
  }
  await assert.rejects(releaseManifest(dir, version, '', '../untrusted'), /GITHUB_REPOSITORY/);
  const delta = { from: '1.0.0', size: 3, output: 100, signature };
  const sidecar = join(dir, 'delta-v1.json');
  await writeFile(file + '.from-1.0.0.bxd', 'bxd');
  await writeFile(sidecar, JSON.stringify(delta));
  assert.deepEqual((await releaseManifest(dir, version)).deltaV1, delta);
  for (const change of [{ from: '1.0.1' }, { from: '1.1.0' }, { size: 0 }, { size: 4 }, { output: 268435457 }]) {
    await writeFile(sidecar, JSON.stringify({ ...delta, ...change }));
    await assert.rejects(releaseManifest(dir, version), /Invalid delta metadata/);
  }
});
