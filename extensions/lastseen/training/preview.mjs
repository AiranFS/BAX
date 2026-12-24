// 从仓库根运行，只访问本机虚构数据预览页。
import { spawn } from 'node:child_process';
import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import vue from '@vitejs/plugin-vue';
import { createServer } from 'vite';

const local = resolve('.local/vision');
await mkdir(local, { recursive: true });
const server = await createServer({
  configFile: false,
  plugins: [vue()],
  cacheDir: resolve(local, 'vite-cache'),
  server: { host: '127.0.0.1', port: 17889, strictPort: true, watch: null },
});
try {
  await server.listen();
  const scenes = [['train', 'cover&battle=1'], ['test', 'lineupScene=later']];
  for (const [tag, query] of scenes) {
    const chrome = process.env.CHROME || 'C:/Program Files/Google/Chrome/Application/chrome.exe';
    const args = [
      '--headless=new', '--disable-background-networking', '--disable-sync', '--no-first-run',
      '--disable-extensions', '--disable-component-update', '--no-default-browser-check',
      '--disable-gpu', '--user-data-dir=' + resolve(local, 'chrome-profile'),
      '--virtual-time-budget=12000', '--window-size=1100,740',
      '--screenshot=' + resolve(local, tag + '.png'),
      'http://127.0.0.1:17889/dev/overlay.html?' + query,
    ];
    await new Promise((done, fail) => {
      const child = spawn(chrome, args, { timeout: 22000, stdio: 'inherit' });
      child.once('error', fail);
      child.once('exit', code => code === 0 ? done() : fail(Error('Chrome exit ' + code)));
    });
  }
} finally {
  await server.close();
}
