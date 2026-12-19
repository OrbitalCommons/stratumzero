// Frame capture for the launch film. Serves this directory, opens film/index.html in
// headless Chromium and screenshots window.renderAt(t).
//   node capture.cjs stills 2 8 15 ...        -> build/stills/t<sec>.png
//   node capture.cjs frames [workers=6]       -> build/frames/%05d.png at 30 fps
const { chromium } = require(process.env.PLAYWRIGHT || '/Users/meawoppl/repos/orbitalcommons.github.io/node_modules/@playwright/test');
const http = require('http'), fs = require('fs'), path = require('path');
const ROOT = __dirname, FPS = 30, DURATION = 39 * 4 * 60 / 120;
const MIME = { '.html': 'text/html', '.js': 'text/javascript', '.cjs': 'text/javascript', '.glb': 'model/gltf-binary', '.webp': 'image/webp', '.svg': 'image/svg+xml', '.json': 'application/json' };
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
  const browser = await chromium.launch({ args: ['--use-angle=metal', '--enable-gpu', '--ignore-gpu-blocklist', '--font-render-hinting=none'] });
  const [mode, ...rest] = process.argv.slice(2);
  if (mode === 'stills') {
    fs.mkdirSync(path.join(ROOT, 'build/stills'), { recursive: true });
    const p = await page(browser);
    for (const t of rest.map(Number)) { await p.evaluate(t => window.renderAt(t), t); await p.screenshot({ path: path.join(ROOT, `build/stills/t${t.toFixed(2).padStart(6, '0')}.png`) }); }
  } else {
    const workers = +rest[0] || 6, total = Math.round(DURATION * FPS), dir = path.join(ROOT, 'build/frames');
    fs.rmSync(dir, { recursive: true, force: true }); fs.mkdirSync(dir, { recursive: true });
    let next = 0, done = 0; const t0 = Date.now();
    await Promise.all(Array.from({ length: workers }, async () => {
      const p = await page(browser);
      for (;;) {
        const i = next++; if (i >= total) break;
        await p.evaluate(t => window.renderAt(t), i / FPS);
        await p.screenshot({ path: path.join(dir, String(i).padStart(5, '0') + '.png') });
        if (++done % 150 === 0) console.log(`${done}/${total} frames, ${((Date.now() - t0) / 1000).toFixed(0)} s`);
      }
    }));
    console.log(`${total} frames in ${((Date.now() - t0) / 1000).toFixed(0)} s`);
  }
  await browser.close(); server.close();
})();
