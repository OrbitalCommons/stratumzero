// Frame capture for the launch film. Serves this directory, opens film/index.html in
// headless Chromium and screenshots window.renderAt(t).
//   node capture.cjs stills 2 8 15 ...        -> build/stills/t<sec>.png
//   node capture.cjs frames [workers=6]       -> build/frames/%05d.png at 30 fps
const http = require('http'), fs = require('fs'), path = require('path'), os = require('os');
function loadPlaywright() {
  const candidates = [
    process.env.PLAYWRIGHT,
    'playwright',
    'playwright-core',
    '@playwright/test',
    path.join(os.homedir(), 'repos/orbitalcommons.github.io/node_modules/@playwright/test'),
    '/tmp/pw-test/node_modules/playwright-core',
  ].filter(Boolean);
  for (const c of candidates) {
    try { return require(c); } catch {}
  }
  throw new Error('Playwright not found; set PLAYWRIGHT=<path-to-playwright-module>');
}
function findChromiumExecutable() {
  if (process.env.CHROMIUM_EXECUTABLE_PATH) return process.env.CHROMIUM_EXECUTABLE_PATH;
  if (process.platform === 'darwin') return undefined;
  const cacheDir = path.join(os.homedir(), '.cache/ms-playwright');
  if (fs.existsSync(cacheDir)) {
    const dirs = fs.readdirSync(cacheDir).filter(d => d.startsWith('chromium-')).sort().reverse();
    for (const d of dirs) {
      const bin = path.join(cacheDir, d, 'chrome-linux64/chrome');
      if (fs.existsSync(bin)) return bin;
    }
  }
  for (const bin of ['/usr/bin/google-chrome', '/usr/bin/chromium', '/usr/bin/chromium-browser']) {
    if (fs.existsSync(bin)) return bin;
  }
  return undefined;
}
const { chromium } = loadPlaywright();
const ROOT = __dirname, FPS = 30, DURATION = 41 * 4 * 60 / 120;
const MIME = { '.html': 'text/html', '.js': 'text/javascript', '.cjs': 'text/javascript', '.glb': 'model/gltf-binary', '.webp': 'image/webp', '.png': 'image/png', '.svg': 'image/svg+xml', '.json': 'application/json' };
const server = http.createServer((req, res) => {
  const f = path.join(ROOT, decodeURIComponent(req.url.split('?')[0]));
  fs.readFile(f, (e, d) => { if (e) { res.writeHead(404); res.end(); } else { res.writeHead(200, { 'Content-Type': MIME[path.extname(f)] || 'application/octet-stream' }); res.end(d); } });
});
async function page(browser) {
  const p = await browser.newPage({ viewport: { width: 1920, height: 1080 }, deviceScaleFactor: 1 });
  p.on('pageerror', e => console.error('pageerror', e.message)); p.on('console', m => { if (m.type() === 'error') console.error('console', m.text()); });
  await p.goto(`http://127.0.0.1:${server.address().port}/film/index.html`);
  await p.waitForFunction('window.filmReady === true', null, { timeout: 120000 });
  return p;
}
(async () => {
  await new Promise(r => server.listen(0, '127.0.0.1', r));
  const launchOpts = process.platform === 'darwin'
    ? { args: ['--use-angle=metal', '--enable-gpu', '--ignore-gpu-blocklist', '--font-render-hinting=none'] }
    : { executablePath: findChromiumExecutable(), args: ['--use-gl=angle', '--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--ignore-gpu-blocklist', '--font-render-hinting=none'] };
  const [mode, ...rest] = process.argv.slice(2);
  if (mode === 'stills') {
    const browser = await chromium.launch(launchOpts);
    try {
      fs.mkdirSync(path.join(ROOT, 'build/stills'), { recursive: true });
      const p = await page(browser);
      for (const t of rest.map(Number)) {
        await p.evaluate(t => window.renderAt(t), t);
        await p.screenshot({ path: path.join(ROOT, `build/stills/t${t.toFixed(2).padStart(6, '0')}.png`), timeout: 120000 });
      }
    } finally {
      await browser.close();
    }
  } else {
    const workers = +rest[0] || 6, total = Math.round(DURATION * FPS), dir = path.join(ROOT, 'build/frames');
    const resume = !!process.env.RESUME;
    if (!resume) fs.rmSync(dir, { recursive: true, force: true });
    fs.mkdirSync(dir, { recursive: true });
    const isCompletePng = p => {
      try {
        const st = fs.statSync(p);
        if (st.size < 64) return false;
        const fd = fs.openSync(p, 'r'), buf = Buffer.alloc(12);
        fs.readSync(fd, buf, 0, 12, st.size - 12); fs.closeSync(fd);
        return buf.slice(4).equals(Buffer.from([0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82]));
      } catch { return false; }
    };
    const queue = [];
    for (let i = 0; i < total; i++) {
      const out = path.join(dir, String(i).padStart(5, '0') + '.png');
      if (!resume || !isCompletePng(out)) queue.push(i);
    }
    if (resume) console.log(`resuming: ${total - queue.length} done, ${queue.length} remaining`);
    // On Linux software WebGL (SwiftShader), give each worker its own browser/GPU process
    // so frames scale across CPU cores without bottlenecking a single GPU process.
    const sharedBrowser = process.platform === 'darwin' ? await chromium.launch(launchOpts) : null;
    let next = 0, done = total - queue.length; const t0 = Date.now();
    try {
      await Promise.all(Array.from({ length: workers }, async () => {
        const b = sharedBrowser || await chromium.launch(launchOpts);
        try {
          const p = await page(b);
          for (;;) {
            const idx = next++; if (idx >= queue.length) break;
            const i = queue[idx];
            await p.evaluate(t => window.renderAt(t), i / FPS);
            await p.screenshot({ path: path.join(dir, String(i).padStart(5, '0') + '.png'), timeout: 120000 });
            if (++done % 150 === 0) console.log(`${done}/${total} frames, ${((Date.now() - t0) / 1000).toFixed(0)} s`);
          }
        } finally {
          if (!sharedBrowser) await b.close();
        }
      }));
    } finally {
      if (sharedBrowser) await sharedBrowser.close();
    }
    console.log(`${total} frames in ${((Date.now() - t0) / 1000).toFixed(0)} s`);
  }
  server.close();
})();
