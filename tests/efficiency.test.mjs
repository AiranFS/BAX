import test from 'node:test';
import assert from 'node:assert/strict';
import { getEventListeners } from 'node:events';
import { loadTs } from './load-ts.mjs';

const { createSnapshotFeed, snapshotFeed } = loadTs('../src/shared/efficiency.ts');
const sample = (revision, enabled = true, seq = 0) => ({
  revision, ui: { 'ui.efficiency': { enabled } }, alert: seq ? { seq } : null,
});
class Page extends EventTarget {
  hidden = false;
  hide(hidden) {
    this.hidden = hidden;
    this.dispatchEvent(new Event('visibilitychange'));
  }
}

test('hidden main view buffers one newest revision, rejects stale reads and resumes once', () => {
  const page = new Page();
  const feed = createSnapshotFeed();
  feed.watchMain(page);
  feed.watchMain(page);
  assert.equal(getEventListeners(page, 'visibilitychange').length, 1);
  feed.accept(sample(2));
  page.hide(true);
  assert.ok(feed.paused.value);
  const latest = sample(100);
  for (let n=3; n<100; n++) feed.accept(sample(n));
  feed.accept(latest);
  feed.accept(sample(95, false));
  assert.equal(feed.snapshot.value.revision, 2);
  page.hide(false);
  const restored = feed.snapshot.value;
  assert.equal(restored.revision, latest.revision);
  page.hide(true);
  feed.accept(sample(101, false));
  assert.equal(feed.snapshot.value.revision, 101);
  assert.equal(feed.paused.value, false);
  feed.stop();
  assert.equal(getEventListeners(page, 'visibilitychange').length, 0);
});

test('alerts bypass coalescing, HUD and defaults stay live, even on a hidden first mount', () => {
  const page = new Page();
  const main = createSnapshotFeed(), overlay = createSnapshotFeed();
  page.hide(true);
  main.watchMain(page);
  for (const feed of [main, overlay]) {
    feed.accept({ revision: 2, ui: {} });
    feed.accept(sample(3, false));
    assert.equal(feed.snapshot.value.revision, 3);
    feed.accept(sample(4, true, 1));
    assert.equal(feed.snapshot.value.alert.seq, 1);
    feed.accept(sample(5, true, 1));
    feed.accept(sample(6, true, 2));
    assert.equal(feed.snapshot.value.revision, 6);
    feed.accept(sample(7, true, 2));
  }
  assert.equal(main.snapshot.value.revision, 6);
  assert.equal(overlay.snapshot.value.revision, 7);
  assert.equal(overlay.lightweight.value, false);
  page.hide(false);
  assert.equal(main.snapshot.value.revision, 7);
  main.stop();
});

test('useNow stops polling during a hidden lightweight session, then refreshes and disposes', () => {
  const { effectScope } = loadTs('vue');
  const { useNow } = loadTs('../src/shared/useNow.ts');
  const scope = effectScope(), page = new Page();
  const previous = globalThis.window;
  const active = new Set();
  globalThis.window = {setInterval(fn) {active.add(fn); return fn;}, clearInterval: fn => active.delete(fn)};
  try {
    snapshotFeed.watchMain(page);
    snapshotFeed.accept(sample(1));
    const now = scope.run(() => useNow(100));
    assert.equal(active.size, 1);
    page.hide(true);
    assert.equal(active.size, 0);
    now.value = 0;
    page.hide(false);
    assert.ok(now.value > 0);
    assert.equal(active.size, 1);
  } finally {
    scope.stop();
    snapshotFeed.stop();
    if (previous === undefined) delete globalThis.window; else globalThis.window = previous;
  }
  assert.equal(active.size, 0);
});
