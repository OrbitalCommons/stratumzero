// StratumZero launch film. One page draws any instant of the video: window.renderAt(t)
// paints three stacked canvases (background, WebGL board, 2D type and graphics).
// capture.cjs steps t through every frame; open index.html?t=24 (or ?play) to preview.
import * as THREE from 'three';
import { GLTFLoader } from '../build/assets/GLTFLoader.js';
import { MeshoptDecoder } from '../build/assets/meshopt_decoder.module.js';
import { RoomEnvironment } from '../build/assets/RoomEnvironment.js';

const W = 1920, H = 1080, BPM = 120, BEAT = 60 / BPM, BAR = 4 * BEAT;
const bar = n => n * BAR;                                  // seconds at the start of bar n
const S = { logo: [0, 3], hook: [3, 7], reveal: [7, 11], timebase: [11, 17], word: [17, 23], shutter: [23, 27], extras: [27, 31], pitch: [31, 35], end: [35, 39] };
export const DURATION = bar(39);

const INK = '#e8ecf6', INK2 = '#b4bdd2', INK3 = '#7b86a3', ACCENT = '#7cc4ff', AMBER = '#ffc477', LED = '#5dff8f', RED = '#ff6b81', BG = '#05070d';
const SANS = '-apple-system, "SF Pro Display", system-ui, "Helvetica Neue", sans-serif';
const MONO = '"SF Mono", ui-monospace, Menlo, monospace';
const LSB_US = 1e6 / 65536;

// ------------------------------------------------------------------ helpers
const clamp = (x, a = 0, b = 1) => Math.min(b, Math.max(a, x));
const lerp = (a, b, k) => a + (b - a) * k;
const ramp = (t, a, b) => clamp((t - a) / (b - a));       // 0 -> 1 between a and b
const easeOut = k => 1 - (1 - k) ** 3;
const easeInOut = k => k < 0.5 ? 4 * k * k * k : 1 - (-2 * k + 2) ** 3 / 2;
const pulse = t => Math.exp(-((t / BEAT) % 1) * 5);        // 1 on each beat, decaying
function rand(seed) { let s = seed >>> 0; return () => ((s = Math.imul(s ^ (s >>> 15), 2246822507) ^ Math.imul(s ^ (s >>> 13), 3266489909), (s ^= s >>> 16) >>> 0) / 4294967296); }

const bgc = document.getElementById('bg').getContext('2d');
const ui = document.getElementById('ui').getContext('2d');

function text(s, x, y, o = {}) {
  const { size = 48, weight = 600, color = INK, align = 'left', alpha = 1, font = SANS, track = 0, base = 'alphabetic', glow = 0 } = o;
  if (alpha <= 0) return 0;
  ui.save();
  ui.globalAlpha *= alpha; ui.fillStyle = color; ui.textAlign = align; ui.textBaseline = base;
  ui.font = `${weight} ${size}px ${font}`; ui.letterSpacing = `${track}px`;
  // a gradient fill can't be a shadow colour (the assignment is ignored), so glow in a fixed tint
  if (glow) { ui.shadowColor = typeof color === 'string' ? color : (o.glowColor ?? '#9fd2ff'); ui.shadowBlur = glow; }
  ui.fillText(s, x, y);
  const w = ui.measureText(s).width;
  ui.restore();
  return w;
}
// Text that lands on a cue: dt is seconds since the cue (see at()). It is fully visible on the
// cue's own frame and then settles (a small scale punch), so the hit and the word coincide.
function rise(s, x, y, dt, o = {}) {
  if (dt < 0) return 0;
  const punch = 1 + 0.07 * Math.exp(-dt * 10), size = o.size ?? 48;
  ui.save(); ui.translate(x, y - size * 0.35); ui.scale(punch, punch); ui.translate(-x, -(y - size * 0.35));
  const w = text(s, x, y, o); ui.restore(); return w;
}
// seconds since a cue, with the cue snapped to the 8th-note grid
const GRID = BEAT / 2;
const at = (u, cue) => u - Math.round(cue / GRID) * GRID;
const on = (u, cue) => at(u, cue) >= 0 ? 1 : 0;            // 0 before the cue, 1 from it
const pop = (u, cue) => { const d = at(u, cue); return d < 0 ? 0 : 1 + 0.12 * Math.exp(-d * 10); };  // scale for things that pop in
function measure(s, size, weight = 600, font = SANS, track = 0) { ui.save(); ui.font = `${weight} ${size}px ${font}`; ui.letterSpacing = `${track}px`; const w = ui.measureText(s).width; ui.restore(); return w; }
function roundRect(c, x, y, w, h, r) { c.beginPath(); c.roundRect(x, y, w, h, r); }

// the OrbitalCommons mark: three descending four-point stars (assets/mark.svg, 32 x 64 box)
const MARK = [new Path2D('M16 3C16 10.15 19.85 14 27 14C19.85 14 16 17.85 16 25C16 17.85 12.15 14 5 14C12.15 14 16 10.15 16 3Z'),
  new Path2D('M16 27.5C16 33.025 18.975 36 24.5 36C18.975 36 16 38.975 16 44.5C16 38.975 13.025 36 7.5 36C13.025 36 16 33.025 16 27.5Z'),
  new Path2D('M16 47C16 51.55 18.45 54 23 54C18.45 54 16 56.45 16 61C16 56.45 13.55 54 9 54C13.55 54 16 51.55 16 47Z')];
const MARK_C = [[16, 14], [16, 36], [16, 54]];
function mark(cx, cy, h, ks = [1, 1, 1], alpha = 1, pops = [1, 1, 1]) {       // ks: per-star 0..1 entrance; pops: extra scale
  const s = h / 64;
  ui.save(); ui.translate(cx - 16 * s, cy - 32 * s); ui.scale(s, s);
  MARK.forEach((p, i) => {
    const k = easeOut(clamp(ks[i])); if (k <= 0) return;
    const [mx, my] = MARK_C[i];
    ui.save(); ui.translate(mx, my); ui.scale(k * (pops[i] || 1), k * (pops[i] || 1)); ui.rotate((1 - k) * 0.8); ui.translate(-mx, -my);
    ui.globalAlpha = alpha * k; ui.fillStyle = INK; ui.shadowColor = ACCENT; ui.shadowBlur = 30 * (1.4 - k) / s * 0.05 + 18;
    ui.fill(p); ui.restore();
  });
  ui.restore();
}
function wordmark(cx, y, size, alpha = 1) {
  const a = measure('Orbital', size, 700), b = measure('Commons', size, 700);
  const x = cx - (a + b) / 2;
  text('Orbital', x, y, { size, weight: 700, alpha });
  text('Commons', x + a, y, { size, weight: 700, color: ACCENT, alpha });
}

// ------------------------------------------------------------------ background
const stars = (() => { const r = rand(11); return Array.from({ length: 420 }, () => ({ x: r() * W, y: r() * H, s: 0.4 + r() * 1.5, a: 0.15 + r() * 0.6, p: r() * 6.28 })); })();
function background(t, glow = 0.5, hue = [124, 196, 255]) {
  bgc.fillStyle = BG; bgc.fillRect(0, 0, W, H);
  const g = bgc.createRadialGradient(W / 2, H * 0.42, 0, W / 2, H * 0.42, W * 0.7);
  g.addColorStop(0, `rgba(${hue[0] * 0.22 | 0},${hue[1] * 0.22 | 0},${hue[2] * 0.3 | 0},${glow})`); g.addColorStop(1, 'rgba(5,7,13,0)');
  bgc.fillStyle = g; bgc.fillRect(0, 0, W, H);
  for (const s of stars) {
    bgc.globalAlpha = s.a * (0.7 + 0.3 * Math.sin(t * 1.3 + s.p));
    bgc.fillStyle = '#cfe0ff'; bgc.beginPath(); bgc.arc((s.x + t * 4 * s.s) % W, s.y, s.s, 0, 6.3); bgc.fill();
  }
  bgc.globalAlpha = 1;
}

// ------------------------------------------------------------------ the optical word
// Integrated brightness of bit k over an exposure [ts, ts+te) seconds (validation/webcam-method.md §2.1).
function bitIntensity(k, ts, te) {
  const P = 2 ** (k + 1) / 65536;
  const Hk = x => { const n = Math.floor(x / P); return n * P / 2 + Math.max(0, x - n * P - P / 2); };
  return clamp((Hk(ts + te) - Hk(ts)) / te);
}
const wordAt = frac => Math.floor((frac % 1) * 65536) & 0xffff;

// A row of 16 LEDs drawn in 2D. vals[i] is the brightness of bit 15-i.
function ledRow(x, y, pitch, r, vals, o = {}) {
  const { alpha = 1, labels = false, dimFrom = -1 } = o;
  ui.save(); ui.globalAlpha *= alpha;
  for (let i = 0; i < 16; i++) {
    const v = clamp(vals[i]), cx = x + i * pitch;
    ui.fillStyle = '#0c1410'; ui.strokeStyle = 'rgba(93,255,143,.22)'; ui.lineWidth = 2;
    ui.beginPath(); ui.arc(cx, y, r, 0, 6.3); ui.fill(); ui.stroke();
    if (v > 0.01) {
      const g = ui.createRadialGradient(cx, y, 0, cx, y, r * 2.6);
      g.addColorStop(0, `rgba(190,255,210,${0.95 * v})`); g.addColorStop(0.3, `rgba(93,255,143,${0.75 * v})`); g.addColorStop(1, 'rgba(93,255,143,0)');
      ui.fillStyle = g; ui.beginPath(); ui.arc(cx, y, r * 2.6, 0, 6.3); ui.fill();
    }
    if (labels) text(String(15 - i), cx, y + r + 34, { size: 20, font: MONO, color: i > dimFrom && dimFrom >= 0 ? AMBER : INK3, align: 'center', weight: 500 });
  }
  ui.restore();
}

// ------------------------------------------------------------------ 3D board
const MM = 0.001;
let renderer, scene, camera, boardReady = false;
const leds = [];           // [row][col] -> { mat, sprite }
async function setup3d() {
  renderer = new THREE.WebGLRenderer({ canvas: document.getElementById('gl'), antialias: true, alpha: true, preserveDrawingBuffer: true });
  renderer.setPixelRatio(1); renderer.setSize(W, H, false);
  renderer.outputColorSpace = THREE.SRGBColorSpace; renderer.toneMapping = THREE.ACESFilmicToneMapping; renderer.toneMappingExposure = 0.92;
  scene = new THREE.Scene();
  scene.environment = new THREE.PMREMGenerator(renderer).fromScene(new RoomEnvironment(), 0.04).texture;
  const sun = new THREE.DirectionalLight(0xffffff, 1.6); sun.position.set(-0.25, 0.5, 0.3); scene.add(sun);
  scene.add(new THREE.HemisphereLight(0xcfd8ff, 0x10121c, 0.35));
  camera = new THREE.PerspectiveCamera(30, W / H, 0.002, 3);
  const loader = new GLTFLoader().setMeshoptDecoder(MeshoptDecoder), tex = new THREE.TextureLoader();
  const A = '../build/assets/';
  const [carrier, module, ...faces] = await Promise.all([loader.loadAsync(A + 'carrier.glb'), loader.loadAsync(A + 'module.glb'),
    ...['carrier-top', 'carrier-bottom', 'module-top', 'module-bottom'].map(n => tex.loadAsync(`${A}${n}.webp`))]);
  for (const f of faces) { f.colorSpace = THREE.SRGBColorSpace; f.anisotropy = renderer.capabilities.getMaxAnisotropy(); }
  faces[1].flipY = faces[3].flipY = false;
  dress(carrier.scene, faces[0], faces[1], { x0: 20, z0: 10, w: 180, h: 100 });
  dress(module.scene, faces[2], faces[3], { x0: 100, z0: 101.45, w: 20, h: 45 });
  const board = new THREE.Group(); board.position.set(-0.11, 0, -0.06); scene.add(board);
  board.add(carrier.scene);
  const mg = new THREE.Group(); mg.position.set(45 * MM, 3.6 * MM, -91.45 * MM); mg.add(module.scene); board.add(mg);
  // LEDs: D10..D73, four rows of sixteen, bit 15 first. Make each one emissive and give it a glow sprite.
  const glow = glowTexture();
  board.updateMatrixWorld(true);
  for (let r = 0; r < 4; r++) {
    leds.push([]);
    for (let c = 0; c < 16; c++) {
      const node = carrier.scene.getObjectByName(`D${10 + r * 16 + c}`);
      const mats = [];
      node.traverse(m => { if (m.isMesh) { m.material = m.material.clone(); m.material.emissive = new THREE.Color(LED); m.material.emissiveIntensity = 0; mats.push(m.material); } });
      const p = new THREE.Box3().setFromObject(node).getCenter(new THREE.Vector3());
      const sprite = new THREE.Sprite(new THREE.SpriteMaterial({ map: glow, color: LED, blending: THREE.AdditiveBlending, depthWrite: false, transparent: true, opacity: 0 }));
      sprite.position.set(p.x, p.y + 0.0012, p.z); sprite.scale.setScalar(0.0075); scene.add(sprite);
      leds[r].push({ mats, sprite });
    }
  }
  boardReady = true;
}
function glowTexture() {
  const c = document.createElement('canvas'); c.width = c.height = 128; const x = c.getContext('2d');
  const g = x.createRadialGradient(64, 64, 0, 64, 64, 64);
  g.addColorStop(0, 'rgba(255,255,255,1)'); g.addColorStop(0.25, 'rgba(255,255,255,.55)'); g.addColorStop(1, 'rgba(255,255,255,0)');
  x.fillStyle = g; x.fillRect(0, 0, 128, 128);
  const t = new THREE.CanvasTexture(c); t.colorSpace = THREE.SRGBColorSpace; return t;
}
function dress(root, top, bottom, o) {
  const holder = root.children[0] || root; root.updateMatrixWorld(true);
  for (const node of [...holder.children]) {
    if (/^[A-Z]+\d+$/.test(node.name)) continue;
    node.traverse(m => { if (m.isMesh) m.material = new THREE.MeshStandardMaterial({ color: 0x5a5236, roughness: 0.8 }); });
    const box = new THREE.Box3().setFromObject(node);
    for (const [map, y, down] of [[top, box.max.y + 0.00002, false], [bottom, box.min.y - 0.00002, true]]) {
      const plane = new THREE.Mesh(new THREE.PlaneGeometry(o.w * MM, o.h * MM), new THREE.MeshStandardMaterial({ map, alphaTest: 0.5, roughness: 0.62, metalness: 0, color: 0x8c8c8c, envMapIntensity: 0.5 }));
      plane.rotation.x = down ? Math.PI / 2 : -Math.PI / 2;
      plane.position.set((o.x0 + o.w / 2) * MM, y, (o.z0 + o.h / 2) * MM); holder.add(plane);
    }
  }
}
// board mm (KiCad x, y) -> world; z up from the board surface in mm
const bp = (x, y, z = 0) => new THREE.Vector3((x - 110) * MM, (1.6 + z) * MM, (y - 60) * MM);
function setLeds(t, gain = 1) {
  // the true word in real time. At 120 BPM the top bits are the music's grid: bit 15 flips on
  // every beat, bit 14 on every 8th, bit 13 on every 16th. A 2 ms exposure leaves the fastest
  // bits half-lit.
  const frac = t % 1;
  for (let r = 0; r < 4; r++) for (let c = 0; c < 16; c++) {
    const v = bitIntensity(15 - c, frac, 0.002) * gain, L = leds[r][c];
    for (const m of L.mats) m.emissiveIntensity = v * 1.5;
    L.sprite.material.opacity = v * 0.5;
  }
}
// camera move: keys = [[time, position, target], ...] in world metres
function cam(t, keys) {
  let i = 0; while (i < keys.length - 2 && t > keys[i + 1][0]) i++;
  const [t0, p0, q0] = keys[i], [t1, p1, q1] = keys[i + 1], k = easeInOut(ramp(t, t0, t1));
  camera.position.lerpVectors(p0, p1, k); camera.lookAt(new THREE.Vector3().lerpVectors(q0, q1, k));
}
function draw3d(t, alpha = 1) {
  const gl = document.getElementById('gl');
  gl.style.opacity = alpha;
  if (alpha <= 0 || !boardReady) { gl.style.opacity = 0; return; }
  setLeds(t); renderer.render(scene, camera);
}
const V = (x, y, z) => new THREE.Vector3(x, y, z);

// ------------------------------------------------------------------ scenes
// Each scene draws for local time u (seconds since its start) and global time t.
function sceneLogo(u, t) {
  background(t, 0.55);
  const out = 1 - ramp(u, bar(3) - 0.45, bar(3));
  ui.globalAlpha = out;
  mark(W / 2, 400, 250, [on(u, 0), on(u, BEAT), on(u, 2 * BEAT)], 1, [pop(u, 0), pop(u, BEAT), pop(u, 2 * BEAT)]);
  wordmark(W / 2, 665, 104, on(u, BAR));
  rise('FIRST HARDWARE RELEASE', W / 2, 760, at(u, 2 * BAR), { size: 30, font: MONO, weight: 500, color: AMBER, align: 'center', track: 12 });
  ui.globalAlpha = 1;
}

function sceneHook(u, t) {
  background(t, 0.3, [255, 120, 140]);
  const b = u / BAR;                                       // bars into the scene
  const out = 1 - ramp(u, bar(4) - 0.25, bar(4));
  ui.globalAlpha = out;
  // a camera frame with a timestamp that stops being trustworthy
  const fx = 250, fy = 270, fw = 640, fh = 400;
  const kIn = 1;
  ui.save(); ui.globalAlpha *= kIn;
  roundRect(ui, fx, fy, fw, fh, 18); ui.fillStyle = '#0b1020'; ui.fill(); ui.lineWidth = 3; ui.strokeStyle = 'rgba(140,170,230,.35)'; ui.stroke();
  // a little scene inside the frame: a satellite streak
  ui.save(); ui.beginPath(); ui.roundRect(fx, fy, fw, fh, 18); ui.clip();
  const r = rand(5); for (let i = 0; i < 60; i++) { ui.globalAlpha = kIn * (0.2 + r() * 0.6); ui.fillStyle = '#cfe0ff'; ui.fillRect(fx + r() * fw, fy + r() * fh, 2, 2); }
  ui.globalAlpha = kIn; ui.strokeStyle = INK; ui.lineWidth = 4; ui.lineCap = 'round';
  // One captured frame per tick: the satellite moves on between frames, and each exposure
  // records a short streak, so the streak jumps rather than glides.
  const tickIdx = Math.floor(u / (BEAT / 2));
  const sx = fx - 50 + (90 + tickIdx * 50) % (fw + 100);
  ui.beginPath(); ui.moveTo(sx, fy + 300 - (sx - fx) * 0.3); ui.lineTo(sx + 38, fy + 300 - (sx + 38 - fx) * 0.3); ui.stroke();
  ui.restore();
  text(`FRAME ${String(417 + tickIdx).padStart(6, '0')}`, fx + 24, fy + 44, { size: 22, font: MONO, color: INK3, weight: 500 });
  ui.restore();
  // the timestamp advances one frame period per frame: exact in bar 0, off by milliseconds from bar 1
  const jitter = b >= 1;
  const jr = rand(1000 + tickIdx);
  const usTotal = Math.round(tickIdx * 1e6 / 30) + (jitter ? Math.floor(jr() * 40000) : 0);   // 30 fps
  const stamp = `12:00:${String(Math.floor(usTotal / 1e6)).padStart(2, '0')}.${String(Math.floor(usTotal / 1000) % 1000).padStart(3, '0')} ${String(usTotal % 1000).padStart(3, '0')}`;
  const shake = jitter ? (jr() - 0.5) * 10 * pulse(u * 2) : 0;
  text(stamp, fx + fw / 2 + shake, fy + fh + 90, { size: 64, font: MONO, weight: 600, color: jitter ? RED : INK, align: 'center', alpha: kIn, glow: jitter ? 24 : 0 });
  text(jitter ? 'TIMESTAMP · ± MILLISECONDS' : 'TIMESTAMP', fx + fw / 2, fy + fh + 135, { size: 22, font: MONO, weight: 500, color: jitter ? RED : INK3, align: 'center', track: 6, alpha: kIn });
  // copy on the right
  const cx = 1020;
  rise('Your camera stamps', cx, 330, at(u, 0), { size: 84, weight: 750 });
  rise('every frame.', cx, 430, at(u, BEAT), { size: 84, weight: 750 });
  rise("It's guessing.", cx, 570, at(u, BAR), { size: 104, weight: 800, color: RED });
  const causes = ['USB latency.', 'Driver buffers.', 'Exposure delay.', 'Rolling shutter.'];
  causes.forEach((c, i) => rise(c, cx + (i % 2) * 400, 680 + Math.floor(i / 2) * 64, at(u, 2 * BAR + i * BEAT), { size: 44, weight: 600, color: INK2 }));
  rise('Milliseconds of maybe.', cx, 860, at(u, 3 * BAR), { size: 60, weight: 750, color: AMBER });
  ui.globalAlpha = 1;
  // whiteout into the drop
  const flash = ramp(u, bar(4) - 0.3, bar(4));
  if (flash > 0) { ui.fillStyle = `rgba(232,236,246,${flash ** 2})`; ui.fillRect(0, 0, W, H); }
}

function sceneReveal(u, t) {
  background(t, 0.7);
  cam(u, [[0, V(-0.105, 0.012, 0.062), V(-0.02, 0.0, 0.004)], [bar(1.6), V(-0.03, 0.05, 0.13), V(-0.01, 0, 0.004)], [bar(4), V(0.09, 0.115, 0.215), V(0.0, 0, 0.0)]]);
  draw3d(t, 1);
  const flash = 1 - ramp(u, 0, 0.3);
  if (flash > 0) { ui.fillStyle = `rgba(232,236,246,${flash ** 2 * 0.3})`; ui.fillRect(0, 0, W, H); }
  const scrim = ui.createLinearGradient(0, 0, 0, 420); scrim.addColorStop(0, 'rgba(5,7,13,.95)'); scrim.addColorStop(0.7, 'rgba(5,7,13,.55)'); scrim.addColorStop(1, 'rgba(5,7,13,0)');
  ui.fillStyle = scrim; ui.fillRect(0, 0, W, 420);
  // title
  const k = 1, p = (1 + 0.02 * pulse(u)) * pop(u, 0);
  ui.save(); ui.translate(W / 2, 205); ui.scale(p, p);
  const grad = ui.createLinearGradient(0, -90, 0, 30); grad.addColorStop(0, '#ffffff'); grad.addColorStop(1, '#9fd2ff');
  text('STRATUMZERO', 0, 0 + (1 - easeOut(k)) * -30, { size: 168, weight: 800, align: 'center', track: 10, color: grad, alpha: easeOut(k), glow: 40 });
  ui.restore();
  rise("The clock your camera can't argue with.", W / 2, 300, at(u, BAR * 1.0), { size: 54, weight: 600, align: 'center', color: INK });
  rise('GNSS-DISCIPLINED OPTICAL TIME REFERENCE', W / 2, 1000, at(u, BAR * 2), { size: 26, font: MONO, weight: 500, align: 'center', color: AMBER, track: 10 });
  fadeEdge(u, bar(4));
}
function fadeEdge(u, len, d = 0.3) {                        // dip to black at a scene's end
  const k = ramp(u, len - d, len); if (k > 0) { ui.fillStyle = `rgba(5,7,13,${k})`; ui.fillRect(0, 0, W, H); }
}
// a text panel on the left third with a kicker, headline, body lines and a stat
function panel(u, kicker, head, lines, stat, statLabel, color = ACCENT) {
  const g = ui.createLinearGradient(0, 0, 900, 0); g.addColorStop(0, 'rgba(5,7,13,.92)'); g.addColorStop(0.75, 'rgba(5,7,13,.6)'); g.addColorStop(1, 'rgba(5,7,13,0)');
  ui.fillStyle = g; ui.fillRect(0, 0, 900, H);
  rise(kicker, 110, 300, at(u, 0), { size: 26, font: MONO, weight: 500, color, track: 8 });
  head.forEach((h, i) => rise(h, 110, 395 + i * 92, at(u, 0), { size: 84, weight: 800 }));
  const y0 = 395 + head.length * 92 + 10;
  lines.forEach((l, i) => rise(l, 110, y0 + i * 52, at(u, BEAT * 2 + i * GRID), { size: 36, weight: 500, color: INK2 }));
  const k = on(u, BAR), sy = y0 + lines.length * 52 + 120;
  ui.save(); ui.translate(110, sy); ui.scale((1 + 0.02 * pulse(u)) * (pop(u, BAR) ? 1 + (pop(u, BAR) - 1) * 0.6 : 1), (1 + 0.02 * pulse(u)) * (pop(u, BAR) ? 1 + (pop(u, BAR) - 1) * 0.6 : 1));
  const w = text(stat, 0, (1 - easeOut(k)) * 30, { size: 150, weight: 800, color, alpha: easeOut(k), font: SANS, glow: 30 });
  ui.restore();
  rise(statLabel, 110 + w * 1.12 + 34, sy - 14, at(u, BAR), { size: 30, font: MONO, weight: 500, color: INK2 });
}

function sceneTimebase(u, t) {
  background(t, 0.5);
  const shot = Math.min(2, Math.floor(u / bar(2))), su = u - shot * bar(2), L = bar(2);
  // each shot: subject (board mm), camera offset from it (m). The subject is framed right of
  // centre, clear of the text panel, with a slow push-in and drift.
  const [subj, off] = [[bp(183.5, 86.7, 1), V(0.085, 0.05, 0.03)],        // GNSS receiver + antenna SMA, from the connector edge
    [bp(158, 63.5, 2), V(0.058, 0.05, -0.012)],                          // OCXO
    [bp(155, 42, 5), V(0.055, 0.06, 0.05)]][shot];                      // module: FPGA end
  const k = easeInOut(su / L), o = off.clone().multiplyScalar(lerp(1.12, 0.92, k)).applyAxisAngle(V(0, 1, 0), lerp(-0.12, 0.12, k));
  camera.position.copy(subj).add(o);
  const right = new THREE.Vector3().crossVectors(o.clone().negate(), V(0, 1, 0)).normalize();
  camera.lookAt(subj.clone().addScaledVector(right, -0.021).add(V(0, -0.004, 0)));
  draw3d(t, 1);
  if (shot === 0) panel(su, '01 · ABSOLUTE TIME', ['Locked to', 'GNSS.'], ['Four constellations. One answer: UTC.', 'A pulse marks every second.'], '30 ns', 'PULSE ACCURACY, RMS', LED);
  if (shot === 1) panel(su, '02 · THE TIMEBASE', ['An oven-', 'controlled', 'oscillator.'], ['10 MHz. Held steady between pulses.', 'Every tick is 100 ns.'], '100 ns', 'TICKS', AMBER);
  if (shot === 2) panel(su, '03 · NO SOFTWARE IN THE PATH', ['Time stays', 'in hardware.'], ['An FPGA counts every tick', 'and captures every edge.', 'No OS. No USB. No jitter.'], '64-bit', 'TICK COUNTER', ACCENT);
  fadeEdge(su, L, 0.22);
}

// 2D scene: what the LED word is and how a frame reads it to ~5 µs
function sceneWord(u, t) {
  background(t, 0.45, [93, 255, 143]);
  const X0 = 300, PITCH = 88, Y = 420, R = 28;
  const a = u < bar(2), b = u >= bar(2) && u < bar(4), c = u >= bar(4);
  if (a) {
    const frac = (u * 0.085 + 0.731) % 1;
    const vals = Array.from({ length: 16 }, (_, i) => bitIntensity(15 - i, frac, 0.0005));
    rise('64 LEDs. One number.', W / 2, 190, at(u, 0.1), { size: 96, weight: 800, align: 'center' });
    rise('The fraction of the current UTC second, in binary.', W / 2, 262, at(u, BEAT), { size: 40, weight: 500, align: 'center', color: INK2 });
    ledRow(X0, Y, PITCH, R, vals, { alpha: 1, labels: true });
    text('BIT', X0 - 90, Y + R + 34, { size: 20, font: MONO, color: INK3, align: 'center' });
    const w = wordAt(frac), k = at(u, BEAT * 2);
    rise('0x' + w.toString(16).toUpperCase().padStart(4, '0'), 520, 690, k, { size: 110, font: MONO, weight: 700, color: LED, align: 'center', glow: 24 });
    rise('=', W / 2 - 150, 684, k, { size: 90, weight: 300, color: INK3, align: 'center' });
    rise(`.${(w / 65536).toFixed(6).slice(2)} s`, 1230, 690, k, { size: 110, font: MONO, weight: 700, align: 'center' });
    rise('past the second, UTC', 1230, 745, at(u, BEAT * 2), { size: 28, font: MONO, weight: 500, color: INK3, align: 'center' });
    const k2 = at(u, BAR);
    rise('One step = 15.26 µs', W / 2, 900, k2, { size: 72, weight: 800, align: 'center', color: AMBER });
    rise('1/65536 of a second. Four identical rows, so nothing hides it.', W / 2, 960, at(u, BAR + BEAT), { size: 32, weight: 500, align: 'center', color: INK2 });
  }
  if (b) {
    const v = u - bar(2);
    rise('A half-lit bit is data.', W / 2, 170, at(v, 0.1), { size: 96, weight: 800, align: 'center' });
    rise('A bit that flips during the exposure glows part-way. The fraction is time.', W / 2, 240, at(v, BEAT), { size: 38, weight: 500, align: 'center', color: INK2 });
    // waveforms of bits 5..0 across 1.4 ms, with a 250 µs exposure window sliding over them
    const span = 1400e-6, te = 250e-6, gx = 330, gw = 1260, gy = 320, rowH = 62;
    const ts0 = 0.5 + 180e-6 + (easeInOut(ramp(v, BEAT * 2, bar(2) - BEAT))) * 700e-6;
    const sx = s => gx + (s - 0.5) / span * gw;
    const kk = 1;
    ui.save(); ui.globalAlpha = kk;
    for (let j = 0; j < 6; j++) {
      const bit = 5 - j, y = gy + j * rowH, P = 2 ** (bit + 1) / 65536;
      text(`bit ${bit}`, gx - 30, y + 30, { size: 24, font: MONO, color: INK3, align: 'right', weight: 500 });
      ui.strokeStyle = 'rgba(93,255,143,.7)'; ui.lineWidth = 3; ui.beginPath();
      let on = bitIntensity(bit, 0.5, 1e-9) > 0.5; ui.moveTo(gx, y + (on ? 8 : 40));
      for (let s = Math.ceil(0.5 / (P / 2)) * (P / 2); s < 0.5 + span; s += P / 2) { ui.lineTo(sx(s), y + (on ? 8 : 40)); on = !on; ui.lineTo(sx(s), y + (on ? 8 : 40)); }
      ui.lineTo(gx + gw, y + (on ? 8 : 40)); ui.stroke();
    }
    // exposure window
    const ex = sx(ts0), ew = te / span * gw;
    ui.fillStyle = 'rgba(124,196,255,.16)'; ui.strokeStyle = ACCENT; ui.lineWidth = 3;
    roundRect(ui, ex, gy - 14, ew, 6 * rowH + 6, 8); ui.fill(); ui.stroke();
    text('EXPOSURE · 250 µs', ex + ew / 2, gy - 28, { size: 22, font: MONO, color: ACCENT, align: 'center', weight: 600 });
    ui.restore();
    // what the camera records: the six low bits, part-lit
    const vals = Array.from({ length: 16 }, (_, i) => bitIntensity(15 - i, ts0, te));
    ledRow(X0, 790, PITCH, R, vals, { alpha: kk, labels: true, dimFrom: 9 });
    text('WHAT THE FRAME RECORDS', W / 2, 720, { size: 22, font: MONO, color: INK3, align: 'center', track: 6, alpha: kk });
    for (let i = 10; i < 16; i++) text(`${Math.round(vals[i] * 100)}%`, X0 + i * PITCH, 790 + R + 68, { size: 22, font: MONO, color: AMBER, align: 'center', weight: 600, alpha: kk });
    rise('Sixteen brightnesses pin down one instant.', W / 2, 990, at(v, BAR), { size: 44, weight: 650, align: 'center', color: INK });
  }
  if (c) {
    const v = u - bar(4);
    rise('Fit all 64 LEDs.', W / 2, 250, at(v, 0.05), { size: 84, weight: 800, align: 'center', color: INK2 });
    // the uncertainty collapses from one step to five microseconds
    const k = easeInOut(ramp(v, 0.5, BAR)), val = lerp(15.26, 5, k), p = 1 + 0.05 * pulse(v) * (k >= 1 ? 1 : 0.3);
    ui.save(); ui.translate(W / 2, 640); ui.scale(p, p);
    const s = k >= 1 ? '5 µs' : `${val.toFixed(2)} µs`;
    const grad = ui.createLinearGradient(0, -260, 0, 40); grad.addColorStop(0, '#ffffff'); grad.addColorStop(1, k >= 1 ? '#5dff8f' : '#ffc477');
    text(s, 0, 0, { size: 380, weight: 800, align: 'center', color: grad, glow: 60, glowColor: k >= 1 ? LED : AMBER, alpha: 1 });
    ui.restore();
    rise('From a single frame.', W / 2, 800, at(v, BAR), { size: 88, weight: 800, align: 'center' });
    rise('Absolute. UTC. Read straight out of your own image.', W / 2, 880, at(v, BAR + BEAT), { size: 40, weight: 500, align: 'center', color: INK2 });
  }
  const seg = a ? u : b ? u - bar(2) : u - bar(4);
  fadeEdge(seg, bar(2), 0.2);
}

// 2D scene: rolling shutter, measured
function sceneShutter(u, t) {
  background(t, 0.45, [255, 196, 119]);
  const a = u < bar(2), b = u >= bar(2);
  const TL = 18.52e-6;                                      // line time used in the illustration
  // the sensor frame on the left: four LED rows at image lines 300, 420, 540, 660 of 1080
  const fx = 130, fy = 250, fw = 820, fh = 620, lines = 1080, rowsY = [190, 420, 650, 880];
  const t0 = 0.612345;
  const frame = (scan, showTimes) => {
    roundRect(ui, fx, fy, fw, fh, 16); ui.fillStyle = '#080c16'; ui.fill(); ui.lineWidth = 3; ui.strokeStyle = 'rgba(140,170,230,.35)'; ui.stroke();
    text('SENSOR · 1080 LINES', fx, fy - 18, { size: 22, font: MONO, color: INK3, weight: 500, track: 4 });
    rowsY.forEach((ly, r) => {
      const y = fy + ly / lines * fh, ts = t0 + ly * TL;
      const seen = scan + 1e-6 >= ly / lines;
      const vals = Array.from({ length: 16 }, (_, i) => seen ? bitIntensity(15 - i, ts, 100e-6) : 0);
      ledRow(fx + 72, y, 45, 15, vals, { alpha: seen ? 1 : 0.5 });
      if (showTimes && seen) text(`+${(ly * TL * 1e3).toFixed(2)} ms`, fx + fw + 24, y + 11, { size: 32, font: MONO, color: AMBER, weight: 600 });
    });
    if (scan < 1) {                                          // the readout line
      const y = fy + scan * fh;
      const g = ui.createLinearGradient(0, y - 40, 0, y); g.addColorStop(0, 'rgba(124,196,255,0)'); g.addColorStop(1, 'rgba(124,196,255,.35)');
      ui.fillStyle = g; ui.fillRect(fx + 3, y - 40, fw - 6, 40);
      ui.strokeStyle = ACCENT; ui.lineWidth = 4; ui.shadowColor = ACCENT; ui.shadowBlur = 18; ui.beginPath(); ui.moveTo(fx + 3, y); ui.lineTo(fx + fw - 3, y); ui.stroke(); ui.shadowBlur = 0;
    }
  };
  if (a) {
    rise('Rolling shutter?', W / 2, 150, at(u, 0.05), { size: 110, weight: 800, align: 'center' });
    // the readout line reaches one LED row on each beat (beats 2 to 5), so each row lights on the hit
    const hits = [[1, 0], ...rowsY.map((ly, r) => [2 + r, ly]), [6, lines]];
    const ub = u / BEAT, hi = hits.findIndex(([bt]) => ub < bt);
    const scan = hi === 0 ? 0 : hi < 0 ? 1 : lerp(hits[hi - 1][1], hits[hi][1], (ub - hits[hi - 1][0]) / (hits[hi][0] - hits[hi - 1][0])) / lines;
    frame(scan, true);
    rise('Your sensor reads', 1200, 420, at(u, BEAT), { size: 68, weight: 750 });
    rise('line by line.', 1200, 500, at(u, BEAT * 1.5), { size: 68, weight: 750 });
    rise('The top and bottom of one frame', 1200, 620, at(u, BAR), { size: 38, weight: 500, color: INK2 });
    rise('are milliseconds apart.', 1200, 672, at(u, BAR + GRID), { size: 38, weight: 500, color: INK2 });
    rise('Four rows. Four timestamps.', 1200, 800, at(u, BAR * 1.5), { size: 48, weight: 750, color: AMBER });
  }
  if (b) {
    const v = u - bar(2);
    rise('One frame measures your sensor.', W / 2, 150, at(v, 0.05), { size: 92, weight: 800, align: 'center' });
    ui.save(); ui.globalAlpha = 1; frame(1, false); ui.restore();
    // plot: image line vs decoded time
    const px = 1120, py = 300, pw = 660, ph = 500;
    ui.strokeStyle = 'rgba(140,170,230,.4)'; ui.lineWidth = 2; ui.beginPath(); ui.moveTo(px, py); ui.lineTo(px, py + ph); ui.lineTo(px + pw, py + ph); ui.stroke();
    text('IMAGE LINE', px + pw / 2, py + ph + 46, { size: 22, font: MONO, color: INK3, align: 'center', track: 4 });
    ui.save(); ui.translate(px - 34, py + ph / 2); ui.rotate(-Math.PI / 2); text('DECODED TIME', 0, 0, { size: 22, font: MONO, color: INK3, align: 'center', track: 4 }); ui.restore();
    const X = l => px + l / lines * pw, Yt = l => py + ph - (l * TL) / (lines * TL) * ph;
    const kl = easeInOut(ramp(v, BEAT * 3, BAR + BEAT));
    if (kl > 0) { ui.strokeStyle = ACCENT; ui.lineWidth = 4; ui.shadowColor = ACCENT; ui.shadowBlur = 14; ui.beginPath(); ui.moveTo(X(0), Yt(0)); ui.lineTo(X(lines * kl), Yt(lines * kl)); ui.stroke(); ui.shadowBlur = 0; }
    rowsY.forEach((ly, r) => {
      const k = pop(v, BEAT + r * GRID); if (k <= 0) return;
      ui.fillStyle = AMBER; ui.shadowColor = AMBER; ui.shadowBlur = 20; ui.beginPath(); ui.arc(X(ly), Yt(ly), 13 * k, 0, 6.3); ui.fill(); ui.shadowBlur = 0;
    });
    const ks = at(v, BAR + BEAT);
    rise('slope = line time', px + 50, py + 60, ks, { size: 34, font: MONO, weight: 600, color: ACCENT });
    rise('18.52 µs / line', px + 50, py + 106, at(v, BAR + BEAT * 1.5), { size: 34, font: MONO, weight: 600, color: INK });
    rise('intercept = frame start, UTC', px + 190, py + ph - 40, at(v, BAR + BEAT * 2), { size: 30, font: MONO, weight: 600, color: AMBER });
    rise('Line time to nanoseconds per line. No datasheet required.', W / 2, 990, at(v, BAR + BEAT * 3), { size: 42, weight: 650, align: 'center' });
  }
  const seg = a ? u : u - bar(2);
  fadeEdge(seg, bar(2), 0.2);
}

function sceneExtras(u, t) {
  background(t, 0.5);
  cam(u, [[0, V(0.19, 0.045, 0.085), V(0.07, 0.0, 0.0)], [bar(4), V(0.16, 0.07, -0.055), V(0.065, 0.0, 0.004)]]);
  draw3d(t, 1);
  const g = ui.createLinearGradient(0, 0, 1000, 0); g.addColorStop(0, 'rgba(5,7,13,.94)'); g.addColorStop(0.7, 'rgba(5,7,13,.62)'); g.addColorStop(1, 'rgba(5,7,13,0)');
  ui.fillStyle = g; ui.fillRect(0, 0, 1000, H);
  rise('One timebase.', 110, 170, at(u, 0.1), { size: 84, weight: 800 });
  rise('Every interface.', 110, 258, at(u, BEAT), { size: 84, weight: 800, color: ACCENT });
  const cards = [['TRIGGER IN', 'Any edge, stamped on the 100 ns tick.', AMBER], ['TRIGGER OUT', 'Fires on the exact tick you schedule.', AMBER],
    ['NTP OVER WI-FI', 'A stratum-1 server for the whole bench.', LED], ['HOLDOVER', 'The oven carries time through GNSS loss.', ACCENT]];
  cards.forEach(([k, d, col], i) => {
    const cue = (2 + i * 3) * BEAT, e = on(u, cue); if (e <= 0) return;
    const y = 360 + i * 150, x = 110 + 40 * Math.exp(-at(u, cue) * 10);
    ui.save(); ui.globalAlpha = e;
    roundRect(ui, x, y, 760, 122, 16); ui.fillStyle = 'rgba(17,23,38,.86)'; ui.fill(); ui.strokeStyle = 'rgba(140,170,230,.2)'; ui.lineWidth = 2; ui.stroke();
    ui.fillStyle = col; ui.fillRect(x, y + 18, 6, 86);
    text(k, x + 34, y + 50, { size: 26, font: MONO, weight: 600, color: col, track: 6 });
    text(d, x + 34, y + 96, { size: 34, weight: 600 });
    ui.restore();
  });
  fadeEdge(u, bar(4));
}

function scenePitch(u, t) {
  background(t, 0.6);
  cam(u, [[0, V(0.0, 0.33, 0.06), V(0, 0, 0.0)], [bar(4), V(0.0, 0.26, 0.10), V(0, 0, 0.0)]]);
  draw3d(t, 0.32);
  ui.fillStyle = 'rgba(5,7,13,.35)'; ui.fillRect(0, 0, W, H);
  const uses = ['Multi-camera fusion.', 'High-speed imaging.', 'Latency audits.', 'Satellite tracking.'];
  if (u < bar(2)) {
    uses.forEach((s, i) => {
      const t0 = i * 2 * BEAT, k = at(u, t0), gone = ramp(u, bar(2) - 0.2, bar(2));
      rise(s, W / 2, 340 + i * 140, k, { size: 112, weight: 800, align: 'center', color: i % 2 ? ACCENT : INK, alpha: 1 - gone });
    });
  } else if (u < bar(3)) {
    const v = u - bar(2);
    rise('If your application', W / 2, 470, at(v, 0.05), { size: 120, weight: 800, align: 'center' });
    rise('needs the precision,', W / 2, 620, at(v, BEAT * 2), { size: 120, weight: 800, align: 'center', color: AMBER });
    const gone = ramp(v, BAR - 0.2, BAR); if (gone > 0) { ui.fillStyle = `rgba(5,7,13,${gone})`; ui.fillRect(0, 0, W, H); }
  } else {
    const v = u - bar(3), p = 1 + 0.04 * Math.exp(-v * 3);
    document.getElementById('gl').style.opacity = 0.12;
    ui.save(); ui.translate(W / 2, 600); ui.scale(p, p);
    const grad = ui.createLinearGradient(0, -150, 0, 40); grad.addColorStop(0, '#ffffff'); grad.addColorStop(1, '#5dff8f');
    text('this is the reference.', 0, 0, { size: 170, weight: 800, align: 'center', color: grad, glow: 50, glowColor: LED, alpha: 1 });
    ui.restore();
    const gone = ramp(v, BAR - 0.35, BAR); if (gone > 0) { ui.fillStyle = `rgba(5,7,13,${gone})`; ui.fillRect(0, 0, W, H); }
  }
}

function sceneEnd(u, t) {
  background(t, 0.65);
  const flash = 1 - ramp(u, 0, 0.3);
  mark(W / 2, 265, 190, [1, 1, 1], 1, [pop(u, 0), pop(u, 0), pop(u, 0)]);
  const k = 1;
  const grad = ui.createLinearGradient(0, 430, 0, 560); grad.addColorStop(0, '#ffffff'); grad.addColorStop(1, '#9fd2ff');
  text('STRATUMZERO', W / 2, 560 + (1 - easeOut(k)) * 30, { size: 150, weight: 800, align: 'center', track: 10, color: grad, alpha: easeOut(k), glow: 36 });
  rise('The first hardware from', W / 2 - 205, 660, at(u, BEAT * 2), { size: 50, weight: 600, align: 'center', color: INK2 });
  const kw = on(u, BEAT * 2);
  ui.save(); ui.globalAlpha = kw; const a = measure('Orbital', 50, 700), b2 = measure('Commons', 50, 700), x = W / 2 + 85;
  text('Orbital', x, 660 + (1 - kw) * 40, { size: 50, weight: 700 }); text('Commons', x + a, 660 + (1 - kw) * 40, { size: 50, weight: 700, color: ACCENT }); ui.restore();
  rise('BETA RELEASE', W / 2, 770, at(u, BAR), { size: 30, font: MONO, weight: 600, align: 'center', color: AMBER, track: 10 });
  rise('orbitalcommons.github.io/projects/stratumzero', W / 2, 870, at(u, BAR + BEAT * 2), { size: 40, font: MONO, weight: 500, align: 'center', color: INK });
  if (flash > 0) { ui.fillStyle = `rgba(232,236,246,${flash ** 2 * 0.25})`; ui.fillRect(0, 0, W, H); }
  const out = ramp(u, bar(3.2), bar(4)); if (out > 0) { ui.fillStyle = `rgba(5,7,13,${out})`; ui.fillRect(0, 0, W, H); }
}

const SCENES = [['logo', sceneLogo, false], ['hook', sceneHook, false], ['reveal', sceneReveal, true], ['timebase', sceneTimebase, true], ['word', sceneWord, false],
  ['shutter', sceneShutter, false], ['extras', sceneExtras, true], ['pitch', scenePitch, true], ['end', sceneEnd, false]];

window.renderAt = function (t) {
  t = clamp(t, 0, DURATION - 1e-4);
  // every frame starts from a clean context: frames render out of order across workers, so no
  // drawing state may carry over from whichever frame a page drew last
  ui.reset(); ui.clearRect(0, 0, W, H);
  const [name, fn, uses3d] = SCENES.find(([n]) => t >= bar(S[n][0]) && t < bar(S[n][1]));
  if (!uses3d) document.getElementById('gl').style.opacity = 0;
  fn(t - bar(S[name][0]), t);
  return name;
};

await setup3d();
window.filmReady = true;
const q = new URLSearchParams(location.search);
if (q.has('play')) { const t0 = performance.now() - (+q.get('play') || 0) * 1000; const loop = () => { window.renderAt(((performance.now() - t0) / 1000) % DURATION); requestAnimationFrame(loop); }; loop(); }
else window.renderAt(+q.get('t') || 0);
