// What a capture is, how edits change it and one painter for all of it:
// previews, thumbnails, the editor and the saved file.
"use strict";

const COLORS = ["#ff383c", "#ff8d28", "#ffcc00", "#34c759", "#0088ff", "#1d1d1f", "#ffffff"];
const COLOR_NAMES = ["Red", "Orange", "Yellow", "Green", "Blue", "Black", "White"];
const SIZES = { arrow: [5, 8, 13], line: [3, 5, 9], rect: [3, 5, 8], oval: [3, 5, 8], pen: [3, 6, 10], marker: [14, 22, 34], text: [17, 24, 36], step: [13, 17, 24] };
const FILLS = {
  lagoon: ["#0c4a55", "#6fc4b1"], dusk: ["#20344f", "#e9a779"], moss: ["#2f4a3c", "#b9cf8f"], plum: ["#3b2747", "#d78aa0"],
  sky: ["#4e8fd0", "#d8ecf7"], sand: ["#d9b48a", "#f6ead7"], ink: ["#10191d", "#2b3a41"], paper: ["#ffffff", "#eef1f1"],
};
const readable = c => (c === "#ffffff" || c === "#ffcc00") ? "#10191d" : "#ffffff";

const Caps = {
  all: [],
  make(o) {
    const c = { id: uid(), kind: "pic", at: Date.now(), W: Stage.W, H: Stage.H, log: Scene.log.slice(), ptr: [], clicks: [], keys: [], dur: 0, mic: false, sys: false, ...o };
    c.edit = Object.assign(this.blank(c), o.edit || {});
    c.past = []; c.next = [];
    return c;
  },
  blank: c => ({
    marks: [], crop: { x: 0, y: 0, w: c.area.w, h: c.area.h }, bg: null, trim: [0, c.dur], cuts: [], speeds: [], zooms: [], caps: null, capsOn: true, flags: c.flags || [],
    cam: c.cam ? { on: true, mirror: false, ...c.cam } : null, ptr: { show: true, size: 1, smooth: false, clicks: Prefs.clicks, keys: true },
    vol: { mic: 1, sys: 1, micOn: true, sysOn: true }, out: { type: c.kind === "rec" ? "MP4" : "PNG", scale: 1, small: false },
  }),
  get shown() { return this.all.filter(c => !c.gone).sort((a, b) => b.at - a.at); },
  add(c) { this.all.push(c); Recents.refresh?.(); return c; },
};

// ---------------------------------------------------------------- time
// Edits keep the original's time. These turn it into what a viewer sees.
const Time = {
  segs(c) {
    const e = c.edit, [a, b] = e.trim, cuts = [...e.cuts].sort((x, y) => x.a - y.a); let out = [], at = a;
    for (const k of cuts) { if (k.b <= at || k.a >= b) continue; if (k.a > at) out.push({ a: at, b: k.a, s: 1 }); at = Math.max(at, k.b); }
    if (at < b) out.push({ a: at, b, s: 1 });
    for (const sp of e.speeds) out = out.flatMap(g => {
      const x = Math.max(g.a, sp.a), y = Math.min(g.b, sp.b); if (y <= x) return [g];
      return [{ a: g.a, b: x, s: g.s }, { a: x, b: y, s: sp.s }, { a: y, b: g.b, s: g.s }].filter(q => q.b - q.a > .5);
    });
    return out;
  },
  total: c => Time.segs(c).reduce((n, g) => n + (g.b - g.a) / g.s, 0),
  shown(c, src) { let n = 0; for (const g of Time.segs(c)) { if (src < g.a) return n; if (src <= g.b) return n + (src - g.a) / g.s; n += (g.b - g.a) / g.s; } return n; },
  source(c, out) { const gs = Time.segs(c); for (const g of gs) { const d = (g.b - g.a) / g.s; if (out <= d) return g.a + out * g.s; out -= d; } return gs.length ? gs.at(-1).b : 0; },
  speed: (c, src) => Time.segs(c).find(g => src >= g.a && src <= g.b)?.s || 1,
};

// ---------------------------------------------------------------- geometry
function frameOf(e) {
  const k = e.crop, b = e.bg; if (!b) return { w: k.w, h: k.h, x: 0, y: 0 };
  const pad = Math.max(k.w, k.h) * b.pad; let w = k.w + pad * 2, hh = k.h + pad * 2;
  if (b.ratio) { if (w / hh < b.ratio) w = hh * b.ratio; else hh = w / b.ratio; }
  return { w, h: hh, x: (w - k.w) / 2, y: (hh - k.h) / 2 };
}
const ease = t => t < .5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
function viewAt(c, t) {
  const k = c.edit.crop; let v = { ...k };
  for (const z of c.edit.zooms) { if (t < z.a || t > z.b) continue; const ramp = Math.min(480, (z.b - z.a) / 2.2), f = ease(clamp(Math.min(t - z.a, z.b - t) / ramp, 0, 1)); v = { x: lerp(k.x, z.x, f), y: lerp(k.y, z.y, f), w: lerp(k.w, z.w, f), h: lerp(k.h, z.h, f) }; }
  return v;
}

// ---------------------------------------------------------------- the original picture
const canvas = (w, hh) => { const c = document.createElement("canvas"); c.width = Math.max(1, Math.round(w)); c.height = Math.max(1, Math.round(hh)); return c; };
function original(c, t, px) {
  const still = c.kind === "pic"; px = Math.min(px, c.long ? 2 : 3);
  if (still && c._base && c._basePx >= px - .01) return c._base;
  const el = still || !c._base ? canvas(c.area.w * px, c.area.h * px) : c._base;
  if (!still && (el.width !== Math.round(c.area.w * px) || el.height !== Math.round(c.area.h * px))) { el.width = Math.round(c.area.w * px); el.height = Math.round(c.area.h * px); }
  const g = el.getContext("2d"); g.setTransform(1, 0, 0, 1, 0, 0); g.clearRect(0, 0, el.width, el.height);
  g.setTransform(px, 0, 0, px, -c.area.x * px, -c.area.y * px);
  const at = still ? c.t : c.t0 + t;
  if (c.long) { g.setTransform(px, 0, 0, px, 0, -(c.from || 0) * px); Scene.page(g, { x: 0, y: 0, w: c.area.w, h: (c.from || 0) + c.area.h }, 0, Scene.state(c.log, at), at); }
  else Scene.draw(g, { W: c.W, H: c.H, t: at, log: c.log, only: c.only, left: c.left, px });
  c._base = el; c._basePx = px; return el;
}

// ---------------------------------------------------------------- marks
const isBox = m => ["rect", "oval", "redact", "blur", "pixel", "spot", "lens", "image"].includes(m.type);
const isLine = m => m.type === "arrow" || m.type === "line";
const bendAt = m => { const mx = (m.x1 + m.x2) / 2, my = (m.y1 + m.y2) / 2, dx = m.x2 - m.x1, dy = m.y2 - m.y1, l = Math.hypot(dx, dy) || 1, b = m.bend || 0; return { mx, my, nx: -dy / l, ny: dx / l, cx: mx - dy / l * b * 2, cy: my + dx / l * b * 2 }; };
const curve = (m, u) => { const { cx, cy } = bendAt(m), v = 1 - u; return { x: v * v * m.x1 + 2 * v * u * cx + u * u * m.x2, y: v * v * m.y1 + 2 * v * u * cy + u * u * m.y2 }; };
const probe = document.createElement("canvas").getContext("2d");
const textSize = m => m.s || SIZES.text[m.size];
/** Where the lines break, and where each begins in the text. Words move on to the next line. One that is too long by itself is split. */
function breakLines(text, width) {
  const out = [], fits = s => probe.measureText(s.trimEnd()).width <= width; let at = 0;
  for (const par of text.split("\n")) {
    let line = "", from = at; at += par.length + 1; if (!width || fits(par)) { out.push([par, from]); continue; }
    for (const w of par.split(/(?<=[\s-])(?=\S)/)) {
      if (line && !fits(line + w)) { out.push([line, from]); from += line.length; line = ""; } line += w;
      while (!fits(line) && line.length > 1) { let n = line.length - 1; while (n > 1 && !fits(line.slice(0, n))) n--; out.push([line.slice(0, n), from]); from += n; line = line.slice(n); }
    }
    out.push([line, from]);
  }
  return out;
}
/** `wide` is the width a text was given. Without one it is as wide as its longest line, up to `limit`. */
function textBox(m, limit) {
  const s = textSize(m), px = m.fill ? s * .52 : 0, py = m.fill ? s * .3 : 0, text = m.text || " "; probe.font = Scene.font(s, 650); const l = breakLines(text, m.wide ? m.wide + s * .03 : limit), max = Math.max(...l.map(q => probe.measureText(q[0].trimEnd()).width), s * .4);
  return { x: m.x, y: m.y, w: (m.wide || max) + px * 2, h: l.length * s * 1.24 + py * 2, px, py, s, max, lines: l.map(q => q[0]), starts: l.map(q => q[1]), soft: l.length > text.split("\n").length };
}
/** The place in the text that is nearest to a point. */
function caretAt(b, p) {
  const i = clamp(Math.floor((p.y - b.y - b.py) / (b.s * 1.24)), 0, b.lines.length - 1), l = b.lines[i]; probe.font = Scene.font(b.s, 650); let best = 0, d = 1e9; for (let n = 0; n <= l.length; n++) { const q = Math.abs(probe.measureText(l.slice(0, n)).width - (p.x - b.x - b.px)); if (q < d) { d = q; best = n; } } return b.starts[i] + best;
}
function bounds(m) {
  if (isLine(m)) { const p = [0, .25, .5, .75, 1].map(u => curve(m, u)); const xs = p.map(q => q.x), ys = p.map(q => q.y), s = SIZES[m.type][m.size]; const x = Math.min(...xs) - s, y = Math.min(...ys) - s; return { x, y, w: Math.max(...xs) + s - x, h: Math.max(...ys) + s - y }; }
  if (m.type === "text") return textBox(m);
  if (m.type === "step") { const r = SIZES.step[m.size]; return { x: m.x - r, y: m.y - r, w: r * 2, h: r * 2 }; }
  if (m.pts) { const xs = m.pts.map(p => p[0]), ys = m.pts.map(p => p[1]), s = SIZES[m.type][m.size] / 2; const x = Math.min(...xs) - s, y = Math.min(...ys) - s; return { x, y, w: Math.max(...xs) + s - x, h: Math.max(...ys) + s - y }; }
  return { x: Math.min(m.x, m.x + m.w), y: Math.min(m.y, m.y + m.h), w: Math.abs(m.w), h: Math.abs(m.h) };
}
function shift(m, dx, dy) { if (isLine(m)) { m.x1 += dx; m.y1 += dy; m.x2 += dx; m.y2 += dy; } else if (m.pts) m.pts = m.pts.map(p => [p[0] + dx, p[1] + dy]); else { m.x += dx; m.y += dy; } }
function touches(m, p, slack = 7) {
  const b = bounds(m);
  if (isLine(m)) { const s = SIZES[m.type][m.size] / 2 + slack; for (let i = 0; i <= 40; i++) { const q = curve(m, i / 40); if (Math.hypot(q.x - p.x, q.y - p.y) < s) return true; } return false; }
  if (m.pts) { const s = SIZES[m.type][m.size] / 2 + slack; return m.pts.some((q, i) => { const n = m.pts[i + 1] || q; const L = Math.hypot(n[0] - q[0], n[1] - q[1]) || 1; const u = clamp(((p.x - q[0]) * (n[0] - q[0]) + (p.y - q[1]) * (n[1] - q[1])) / L / L, 0, 1); return Math.hypot(q[0] + (n[0] - q[0]) * u - p.x, q[1] + (n[1] - q[1]) * u - p.y) < s; }); }
  const o = { x: b.x - slack, y: b.y - slack, w: b.w + slack * 2, h: b.h + slack * 2 }; if (!inside(p, o)) return false;
  if ((m.type === "rect" || m.type === "oval") && !m.fill) { const i = slack + 5; return !(p.x > b.x + i && p.x < b.x + b.w - i && p.y > b.y + i && p.y < b.y + b.h - i); }
  return true;
}
const followed = (c, m, t) => { if (!m.follow || c.kind !== "rec") return m; const d = Scene.state(c.log, c.t0 + t).scroll - Scene.state(c.log, c.t0 + m.born).scroll; if (!d) return m; const q = clone(m); shift(q, 0, -d); return q; };

function paintMark(g, m, src, px, area) {
  const col = m.color; g.save(); g.lineCap = "round"; g.lineJoin = "round";
  const lift = (blur = 5, y = 1.5, a = .28) => { g.shadowColor = `rgba(6,18,24,${a})`; g.shadowBlur = blur * px; g.shadowOffsetY = y * px; };
  if (m.type === "arrow") {
    const s = SIZES.arrow[m.size], n = 28, L = Math.hypot(m.x2 - m.x1, m.y2 - m.y1), head = Math.min(s * 3.3 + 4, L * .62), u1 = clamp(1 - head * .82 / Math.max(L, 1), 0, 1), left = [], right = [];
    for (let i = 0; i <= n; i++) { const u = u1 * i / n, a = curve(m, u), b = curve(m, Math.min(1, u + .01)), d = Math.hypot(b.x - a.x, b.y - a.y) || 1, w = lerp(s * .22, s * .62, i / n), nx = -(b.y - a.y) / d * w, ny = (b.x - a.x) / d * w; left.push([a.x + nx, a.y + ny]); right.unshift([a.x - nx, a.y - ny]); }
    const e = { x: m.x2, y: m.y2 }, q = curve(m, u1), ang = Math.atan2(e.y - q.y, e.x - q.x), hw = head * .56, bx = e.x - Math.cos(ang) * head, by = e.y - Math.sin(ang) * head, nx = -Math.sin(ang), ny = Math.cos(ang);
    lift(6, 2, .3); g.fillStyle = g.strokeStyle = col; g.lineWidth = Math.max(1.5, s * .36);
    g.beginPath(); left.forEach((p, i) => i ? g.lineTo(...p) : g.moveTo(...p)); g.lineTo(bx + nx * hw, by + ny * hw); g.lineTo(e.x, e.y); g.lineTo(bx - nx * hw, by - ny * hw); right.forEach(p => g.lineTo(...p)); g.closePath(); g.stroke(); g.shadowColor = "transparent"; g.fill();
  } else if (m.type === "line") { lift(); g.strokeStyle = col; g.lineWidth = SIZES.line[m.size]; const b = bendAt(m); g.beginPath(); g.moveTo(m.x1, m.y1); g.quadraticCurveTo(b.cx, b.cy, m.x2, m.y2); g.stroke(); }
  else if (m.type === "rect" || m.type === "oval") {
    const b = bounds(m), s = SIZES[m.type][m.size]; g.beginPath(); m.type === "rect" ? g.roundRect(b.x, b.y, b.w, b.h, Math.min(8, b.w / 4, b.h / 4)) : g.ellipse(b.x + b.w / 2, b.y + b.h / 2, b.w / 2, b.h / 2, 0, 0, 7);
    if (m.fill) { g.globalAlpha = .2; g.fillStyle = col; g.fill(); g.globalAlpha = 1; } lift(4, 1, .25); g.strokeStyle = col; g.lineWidth = s; g.stroke();
  } else if (m.type === "text") {
    const b = textBox(m); if (m.fill) { lift(8, 2, .26); g.fillStyle = col; g.beginPath(); g.roundRect(b.x, b.y, b.w, b.h, b.s * .42); g.fill(); g.shadowColor = "transparent"; }
    g.font = Scene.font(b.s, 650); g.textBaseline = "alphabetic"; b.lines.forEach((l, i) => { const y = b.y + b.py + b.s * (.97 + i * 1.24); if (!m.fill) { g.lineWidth = b.s * .2; g.strokeStyle = col === "#ffffff" ? "rgba(16,25,29,.85)" : "#ffffff"; g.strokeText(l, b.x + b.px, y); } g.fillStyle = m.fill ? readable(col) : col; g.fillText(l, b.x + b.px, y); });
  } else if (m.type === "step") {
    const r = SIZES.step[m.size]; lift(7, 2, .32); g.beginPath(); g.arc(m.x, m.y, r, 0, 7); g.fillStyle = "#fff"; g.fill(); g.shadowColor = "transparent"; g.beginPath(); g.arc(m.x, m.y, r - 2, 0, 7); g.fillStyle = col; g.fill();
    g.font = Scene.font(r * 1.12, 700); g.fillStyle = readable(col); g.textAlign = "center"; g.fillText(m.n, m.x, m.y + r * .4);
  } else if (m.pts) {
    g.strokeStyle = col; g.lineWidth = SIZES[m.type][m.size]; if (m.type === "marker") { g.globalCompositeOperation = "multiply"; g.globalAlpha = .5; g.lineCap = "butt"; } else lift(3, 1, .22);
    const p = m.pts; g.beginPath(); g.moveTo(...p[0]); if (p.length < 3) g.lineTo(p.at(-1)[0] + .1, p.at(-1)[1]); else { for (let i = 1; i < p.length - 1; i++) g.quadraticCurveTo(p[i][0], p[i][1], (p[i][0] + p[i + 1][0]) / 2, (p[i][1] + p[i + 1][1]) / 2); g.lineTo(...p.at(-1)); } g.stroke();
  } else if (m.type === "image") { const b = bounds(m), c = Caps.all.find(q => q.id === m.cap); if (c) { m.pic || Object.defineProperty(m, "pic", { value: finished(c, 900, c.kind === "rec" ? c.dur * .7 : 0), configurable: true }); lift(16, 5, .34); g.fillStyle = "#fff"; g.beginPath(); g.roundRect(b.x, b.y, b.w, b.h, 8); g.fill(); g.shadowColor = "transparent"; g.clip(); g.drawImage(m.pic, b.x, b.y, b.w, b.h); }
  } else {
    const b = bounds(m); if (b.w < 1 || b.h < 1) { g.restore(); return; }
    const kx = src.width / area.w, ky = src.height / area.h;
    if (m.type === "redact") { g.fillStyle = "#10191d"; g.beginPath(); g.roundRect(b.x, b.y, b.w, b.h, 3); g.fill(); }
    if (m.type === "blur") { g.beginPath(); g.roundRect(b.x, b.y, b.w, b.h, 4); g.clip(); g.filter = `blur(${(9 * px).toFixed(1)}px)`; const o = 24, x = Math.max(0, b.x - o), y = Math.max(0, b.y - o), w = Math.min(area.w, b.x + b.w + o) - x, hh = Math.min(area.h, b.y + b.h + o) - y; if (w > 0 && hh > 0) { g.drawImage(src, x * kx, y * ky, w * kx, hh * ky, x, y, w, hh); g.drawImage(src, x * kx, y * ky, w * kx, hh * ky, x, y, w, hh); } g.filter = "none"; }
    if (m.type === "pixel") { const n = 11, w = Math.max(1, Math.round(b.w / n)), hh = Math.max(1, Math.round(b.h / n)), t = canvas(w, hh), q = t.getContext("2d"); q.imageSmoothingQuality = "high"; q.drawImage(src, b.x * kx, b.y * ky, b.w * kx, b.h * ky, 0, 0, w, hh); g.beginPath(); g.roundRect(b.x, b.y, b.w, b.h, 3); g.clip(); g.imageSmoothingEnabled = false; g.drawImage(t, b.x, b.y, b.w, b.h); g.imageSmoothingEnabled = true; }
    if (m.type === "lens") { const r = Math.min(b.w, b.h) / 2, cx = b.x + b.w / 2, cy = b.y + b.h / 2, z = 2; lift(16, 5, .38); g.beginPath(); g.arc(cx, cy, r, 0, 7); g.fillStyle = "#fff"; g.fill(); g.shadowColor = "transparent"; g.save(); g.beginPath(); g.arc(cx, cy, r - 3, 0, 7); g.clip(); g.drawImage(src, (cx - r / z) * kx, (cy - r / z) * ky, r * 2 / z * kx, r * 2 / z * ky, cx - r, cy - r, r * 2, r * 2); g.restore(); }
  }
  g.restore();
}

function paintSpots(g, spots, k) { if (!spots.length) return; g.save(); g.beginPath(); g.rect(k.x, k.y, k.w, k.h); for (const m of spots) { const b = bounds(m); g.roundRect(b.x, b.y, b.w, b.h, 8); } g.fillStyle = "rgba(6,18,24,.6)"; g.fill("evenodd"); g.restore(); }

// ---------------------------------------------------------------- pointer, camera, words
function pointerAt(c, t) {
  const p = c.ptr; if (!p.length) return null;
  const at = q => { let lo = 0, hi = p.length - 1; if (q <= p[0].t) return p[0]; if (q >= p[hi].t) return p[hi]; while (hi - lo > 1) { const m = (lo + hi) >> 1; p[m].t <= q ? lo = m : hi = m; } const a = p[lo], b = p[hi], f = (q - a.t) / (b.t - a.t || 1); return { x: lerp(a.x, b.x, f), y: lerp(a.y, b.y, f) }; };
  if (!c.edit.ptr.smooth) return at(t);
  let x = 0, y = 0, n = 0; for (let i = -6; i <= 6; i++) { const w = Math.exp(-i * i / 14), q = at(t + i * 34); x += q.x * w; y += q.y * w; n += w; } return { x: x / n, y: y / n };
}
function arrowCursor(g, x, y, s) { g.save(); g.translate(x, y); g.scale(s, s); g.beginPath(); [[0, 0], [0, 17], [4.2, 13.2], [7, 19.6], [10, 18.3], [7.2, 12], [12.6, 11.8]].forEach((p, i) => i ? g.lineTo(...p) : g.moveTo(...p)); g.closePath(); g.shadowColor = "rgba(0,0,0,.35)"; g.shadowBlur = 5; g.shadowOffsetY = 2; g.fillStyle = "#fff"; g.lineWidth = 2.6; g.strokeStyle = "#fff"; g.lineJoin = "round"; g.stroke(); g.shadowColor = "transparent"; g.fillStyle = "#0b1114"; g.fill(); g.restore(); }

/** You, as far as a prototype is concerned. */
function paintFace(g, x, y, w, hh, t, talking) {
  g.save(); g.translate(x + w / 2, y + hh / 2); const k = Math.max(w, hh) / 200; g.scale(k, k);
  const b = g.createLinearGradient(0, -100, 0, 100); b.addColorStop(0, "#cfe3df"); b.addColorStop(1, "#8fb9b4"); g.fillStyle = b; g.fillRect(-190, -110, 380, 220);
  g.fillStyle = "rgba(255,255,255,.28)"; g.fillRect(-170, -96, 74, 120); g.fillRect(-88, -96, 40, 120);
  const sway = Math.sin(t / 900) * 2.4, nod = Math.sin(t / 620) * 1.4; g.translate(sway, nod);
  g.fillStyle = "#1c5f68"; g.beginPath(); g.moveTo(-92, 124); g.quadraticCurveTo(-88, 58, -34, 48); g.lineTo(34, 48); g.quadraticCurveTo(88, 58, 92, 124); g.fill();
  g.fillStyle = "#c98f6a"; g.beginPath(); g.roundRect(-17, 22, 34, 38, 14); g.fill(); g.fillStyle = "#dba480"; g.beginPath(); g.ellipse(0, -12, 41, 49, 0, 0, 7); g.fill();
  g.fillStyle = "#2b1d18"; g.beginPath(); g.moveTo(-45, -10); g.quadraticCurveTo(-54, -70, 2, -70); g.quadraticCurveTo(54, -70, 45, -10); g.quadraticCurveTo(40, -36, 20, -42); g.quadraticCurveTo(-14, -34, -34, -40); g.quadraticCurveTo(-41, -28, -45, -10); g.fill();
  const blink = (t % 3700) < 130; g.fillStyle = "#231814"; for (const ex of [-15, 15]) { g.beginPath(); g.ellipse(ex, -10, 3.7, blink ? .7 : 4.4, 0, 0, 7); g.fill(); }
  g.strokeStyle = "#2b1d18"; g.lineWidth = 3; g.lineCap = "round"; for (const ex of [-15, 15]) { g.beginPath(); g.moveTo(ex - 7, -22); g.quadraticCurveTo(ex, -25, ex + 7, -22); g.stroke(); }
  if (!talking) { g.strokeStyle = "#8a3b34"; g.lineWidth = 3; g.beginPath(); g.moveTo(-12, 12); g.quadraticCurveTo(0, 21, 12, 12); g.stroke(); } const open = talking ? 2 + Math.abs(Math.sin(t / 90) * Math.sin(t / 310)) * 8 : 1.4; if (talking) { g.fillStyle = "#7c2f2c"; g.beginPath(); g.ellipse(0, 15, 11, open, 0, 0, 7); g.fill(); }
  g.restore();
}
function facePath(g, shape, x, y, w, hh) { g.beginPath(); shape === "circle" ? g.ellipse(x + w / 2, y + hh / 2, w / 2, hh / 2, 0, 0, 7) : g.roundRect(x, y, w, hh, Math.min(w, hh) * .16); }
const faceBox = (cam, k) => { const s = cam.size * Math.min(k.w, k.h), w = cam.shape === "wide" ? s * 1.6 : s; return { x: k.x + cam.x * (k.w - w), y: k.y + cam.y * (k.h - s), w, h: s }; };

function paintKeycaps(g, text, cx, y, s) { g.save(); g.font = Scene.font(17 * s, 600); const parts = [...text.matchAll(/[⌃⌥⇧⌘]|[^⌃⌥⇧⌘]+/g)].map(m => m[0]), ws = parts.map(p => Math.max(30 * s, g.measureText(p).width + 18 * s)), sum = ws.reduce((a, b) => a + b + 5 * s, -5 * s); let x = cx - sum / 2; parts.forEach((p, i) => { g.fillStyle = "rgba(12,22,27,.86)"; g.beginPath(); g.roundRect(x, y, ws[i], 32 * s, 8 * s); g.fill(); g.fillStyle = "#fff"; g.textAlign = "center"; g.fillText(p, x + ws[i] / 2, y + 22 * s); x += ws[i] + 5 * s; }); g.restore(); }
function paintCaption(g, text, k, s) { g.save(); const size = 19 * s; g.font = Scene.font(size, 600); const words = text.split(" "), lines = [""]; for (const w of words) { const l = lines.at(-1), n = l ? l + " " + w : w; if (g.measureText(n).width > k.w * .78 && l) lines.push(w); else lines[lines.length - 1] = n; } const lh = size * 1.34, w = Math.max(...lines.map(l => g.measureText(l).width)) + size * 1.3, hh = lines.length * lh + size * .6, x = k.x + k.w / 2, y = k.y + k.h - hh - k.h * .06; g.fillStyle = "rgba(10,20,24,.8)"; g.beginPath(); g.roundRect(x - w / 2, y, w, hh, size * .5); g.fill(); g.fillStyle = "#fff"; g.textAlign = "center"; lines.forEach((l, i) => g.fillText(l, x, y + size * .3 + lh * (i + .74))); g.restore(); return { x: x - w / 2, y, w, h: hh }; }

// ---------------------------------------------------------------- the painter
/** Draw the finished capture into a context whose origin is its top left corner. */
function paint(g, c, t, px, { skip, bare, still } = {}) {
  const e = c.edit, f = frameOf(e), v = still ? { ...e.crop } : viewAt(c, t), z = e.crop.w / v.w, b = e.bg;
  const src = original(c, t, Math.max(.2, px * z)), kx = src.width / c.area.w, ky = src.height / c.area.h;
  g.save();
  if (b && !bare) {
    g.save(); g.beginPath(); g.rect(0, 0, f.w, f.h); g.clip();
    if (b.fill === "blur") { g.filter = `blur(${Math.round(30 * px)}px) saturate(1.3)`; const s = Math.max(f.w / v.w, f.h / v.h) * 1.25; g.drawImage(src, v.x * kx, v.y * ky, v.w * kx, v.h * ky, f.w / 2 - v.w * s / 2, f.h / 2 - v.h * s / 2, v.w * s, v.h * s); g.filter = "none"; g.fillStyle = "rgba(255,255,255,.12)"; g.fillRect(0, 0, f.w, f.h); }
    else { const [p, q] = FILLS[b.fill], gr = g.createLinearGradient(0, 0, f.w * .7, f.h); gr.addColorStop(0, p); gr.addColorStop(1, q); g.fillStyle = gr; g.fillRect(0, 0, f.w, f.h); }
    if (b.shadow) { g.shadowColor = `rgba(0,0,0,${.2 + b.shadow * .4})`; g.shadowBlur = Math.max(f.w, f.h) * .07 * b.shadow * px; g.shadowOffsetY = Math.max(f.w, f.h) * .022 * b.shadow * px; g.fillStyle = "#fff"; g.beginPath(); g.roundRect(f.x, f.y, e.crop.w, e.crop.h, b.radius); g.fill(); }
    g.restore();
  }
  g.translate(f.x, f.y); g.beginPath(); g.roundRect(0, 0, e.crop.w, e.crop.h, b ? b.radius : c.only ? 16 : 0); g.clip();
  g.save(); g.scale(z, z); g.translate(-v.x, -v.y); g.imageSmoothingQuality = "high";
  g.drawImage(src, 0, 0, c.area.w, c.area.h);
  const live = e.marks.filter(m => m !== skip && m.id !== skip?.id && (c.kind === "pic" || still || (t >= m.a && t <= m.b))).map(m => followed(c, m, t));
  for (const m of live) if (["blur", "pixel", "redact"].includes(m.type)) paintMark(g, m, src, px * z, c.area);
  paintSpots(g, live.filter(m => m.type === "spot"), { x: 0, y: 0, w: c.area.w, h: c.area.h });
  if (c.kind === "rec" && e.ptr.show && c.ptr.length) {
    const p = pointerAt(c, t);
    if (e.ptr.clicks) for (const k of c.clicks) { const d = (t - k.t) / 460; if (d >= 0 && d <= 1) { g.beginPath(); g.arc(k.x, k.y, 8 + ease(d) * 24 * e.ptr.size, 0, 7); g.fillStyle = `rgba(13,146,136,${.34 * (1 - d)})`; g.fill(); g.lineWidth = 2.5; g.strokeStyle = `rgba(13,146,136,${.9 * (1 - d)})`; g.stroke(); } }
    const down = c.clicks.some(k => t >= k.t && t - k.t < 130); arrowCursor(g, p.x, p.y, e.ptr.size * (down ? .88 : 1));
  }
  for (const m of live) if (!["blur", "pixel", "redact", "spot"].includes(m.type)) { const n = c.kind === "rec" && !still ? clamp((t - m.a) / 130, 0, 1) : 1; g.globalAlpha = n; paintMark(g, m, src, px * z, c.area); g.globalAlpha = 1; }
  g.restore();
  const K = { x: 0, y: 0, w: e.crop.w, h: e.crop.h }, s = clamp(Math.min(K.w, K.h * 1.5) / 720, .55, 1.6);
  if (e.cam?.on && !within(c.unseen, t)) { const q = faceBox(e.cam, K); g.save(); g.shadowColor = "rgba(0,0,0,.36)"; g.shadowBlur = 18 * px; g.shadowOffsetY = 5 * px; facePath(g, e.cam.shape, q.x, q.y, q.w, q.h); g.fillStyle = "#fff"; g.fill(); g.restore(); g.save(); facePath(g, e.cam.shape, q.x + 2.5, q.y + 2.5, q.w - 5, q.h - 5); g.clip(); if (e.cam.mirror) { g.translate(q.x * 2 + q.w, 0); g.scale(-1, 1); } paintFace(g, q.x, q.y, q.w, q.h, t + 400, (e.caps || SPOKEN(c)).some(w => t >= w.a && t <= w.b)); g.restore(); }
  if (c.kind === "rec" && e.ptr.keys) { const k = c.keys.findLast(k => t >= k.t && t - k.t < 1100); if (k) paintKeycaps(g, k.s, K.w / 2, K.h - (e.caps && e.capsOn ? 108 : 58) * s, s); }
  if (e.caps && e.capsOn) { const w = e.caps.find(w => t >= w.a && t <= w.b); c._cap = w ? { w, box: paintCaption(g, w.text, K, s) } : null; } else c._cap = null;
  g.restore();
}

/** What the microphone would have heard. */
const LINES = ["So this is the checkout page.", "I fill in everything and press pay now.", "It thinks for a second, and then it fails.", "Look at the total, it says not a number.", "The discount is where it goes wrong."];
/** Muted and hidden stretches of a recording: [start, end] pairs. Nothing was recorded there. */
const within = (spans, t) => !!spans?.some(([a, b]) => t >= a && t < b);
const TALK = c => { if (!c.mic) return []; const n = clamp(Math.floor(c.dur / 2100), 1, LINES.length), step = c.dur / n; return LINES.slice(0, n).map((text, i) => ({ id: "w" + i, a: i * step + step * .06, b: (i + 1) * step - step * .08, text })); };
const SPOKEN = c => TALK(c).filter(w => !within(c.quiet?.mic, (w.a + w.b) / 2));
const loud = (c, t, which) => { if (within(c.quiet?.[which], t)) return 0; const n = Math.sin(t / 47) * Math.sin(t / 131) * Math.sin(t / 19 + (which === "mic" ? 0 : 2)); if (which === "mic") return TALK(c).some(w => t >= w.a && t <= w.b) ? .25 + Math.abs(n) * .75 : .04 + Math.abs(n) * .05; return .14 + Math.abs(Math.sin(t / 260)) * .3 + Math.abs(n) * .25; };

/** A small finished picture. cover fills the box, otherwise it fits inside. */
function thumb(c, w, hh, { t, cover = true, into, px = Stage.dpr } = {}) {
  const el = into || canvas(w * px, hh * px); if (into && (el.width !== Math.round(w * px) || el.height !== Math.round(hh * px))) { el.width = Math.round(w * px); el.height = Math.round(hh * px); }
  const g = el.getContext("2d"), f = frameOf(c.edit); g.setTransform(1, 0, 0, 1, 0, 0); g.clearRect(0, 0, el.width, el.height);
  const k = cover ? Math.max(w / f.w, hh / f.h) : Math.min(w / f.w, hh / f.h); t ??= c.kind === "rec" ? c.edit.trim[0] + (c.edit.trim[1] - c.edit.trim[0]) * .72 : 0;
  g.setTransform(px * k, 0, 0, px * k, (w - f.w * k) / 2 * px, (cover && c.long ? 0 : (hh - f.h * k) / 2) * px);
  // A clip redraws its original all the time. Leave the editor's copy alone.
  const keep = c._base, kp = c._basePx; if (c.kind === "rec") c._base = null; paint(g, c, t, px * k); if (c.kind === "rec") { c._base = keep; c._basePx = kp; }
  el.style.width = w + "px"; el.style.height = hh + "px"; return el;
}
/** The whole thing at a given width. */
function finished(c, width, t = 0) { const f = frameOf(c.edit), px = width / f.w, el = canvas(f.w * px, f.h * px), g = el.getContext("2d"); g.scale(px, px); paint(g, c, t, px); return el; }

function weight(c, out = c.edit.out) {
  const f = frameOf(c.edit), mp = f.w * f.h * 4 * out.scale * out.scale / 1e6;
  if (c.kind === "pic") return out.type === "JPG" ? mp * .11 : mp * .24;
  const s = Time.total(c) / 1000; return out.type === "GIF" ? mp * s * (out.small ? .22 : .5) : Math.max(.05, mp * s * (out.small ? .045 : .16));
}
const dims = (c, k = c.edit.out.scale) => { const f = frameOf(c.edit); return `${Math.round(f.w * 2 * k)} × ${Math.round(f.h * 2 * k)}`; };

// ---------------------------------------------------------------- history of one capture
const Edits = {
  mark(c) { c.past.push(clone(c.edit)); if (c.past.length > 80) c.past.shift(); c.next = []; },
  undo(c) { if (!c.past.length) return false; c.next.push(clone(c.edit)); c.edit = c.past.pop(); return true; },
  redo(c) { if (!c.next.length) return false; c.past.push(clone(c.edit)); c.edit = c.next.pop(); return true; },
};
