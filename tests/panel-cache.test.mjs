import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { parse } from '@vue/compiler-sfc';
import { compile, createRenderer, h, nextTick, onActivated, ref } from 'vue';

test('player and reminder tabs keep separate cached panels across navigation and settings', async () => {
  const source = readFileSync(new URL('../src/main/MainApp.vue', import.meta.url), 'utf8');
  const template = parse(source).descriptor.template.content;
  const cached = template.match(/<KeepAlive\b[^>]*>[\s\S]*?<\/KeepAlive>/)[0];
  const active = [], created = [], errors = [];
  const panel = name => ({
    name,
    setup() {
      created.push(name);
      onActivated(() => active.push(name));
      return () => h('section');
    },
  });
  const panels = { players: panel('PlayersPanel'), reminders: panel('RemindersPanel'), history: panel('HistoryPanel') };
  const tab = ref('reminders');
  const renderer = createRenderer({
    createElement: () => ({}), insert() {}, remove() {}, patchProp() {},
    parentNode() {}, nextSibling() {}, createComment: () => ({}),
  });
  const app = renderer.createApp({
    components: { SettingsPanel: panel('SettingsPanel') },
    setup: () => ({ tab, panels, guide: null }),
    render: compile(cached),
  });
  app.config.errorHandler = error => errors.push(error.message);
  app.mount({});
  try {
    for (const page of ['players', 'settings', 'reminders', 'history', 'players']) {
      tab.value = page;
      await nextTick();
      assert.deepEqual(errors, []);
    }
    assert.deepEqual(active, ['RemindersPanel', 'PlayersPanel', 'RemindersPanel', 'PlayersPanel']);
    assert.equal(created.filter(n => n === 'PlayersPanel').length, 1);
    assert.equal(created.filter(n => n === 'RemindersPanel').length, 1);
  } finally { app.unmount(); }
});
