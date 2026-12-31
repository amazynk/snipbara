// A pretend desktop drawn on canvas as a pure function of time and a log of
// what happened. A recording is just a stretch of that log, so it can really
// be played, scrubbed, magnified, blurred, searched and redacted.
"use strict";

const Scene = {
  log: [],
  font: (size, weight = 400) => `${weight} ${size}px -apple-system, "SF Pro Text", system-ui, sans-serif`,
  add(e) { e.t ??= performance.now(); this.log.push(e); this.dirty = true; return e; },

  state(log, t) {
    const s = { scroll: 0, pay: null, msgs: [], email: true, drop: false, typing: 0 };
    for (const e of log) {
      if (e.t > t) break;
      if (e.type === "scroll") s.scroll = e.y;
      else if (e.type === "pay") s.pay = e.t;
      else if (e.type === "msg") s.msgs.push(e);
      else if (e.type === "reset") s.pay = null;
    }
    return s;
  },

  layout(W, H) {
    const top = 30; this.HEAD = 52;
    const b = { id: "browser", app: "Browser", title: "Checkout", x: Math.round(W * .045), y: top + Math.round(H * .055), r: 16 };
    b.w = Math.round(Math.min(Math.max(W * .6, 716), 940)); b.h = Math.round(Math.min(H * .8, 760));
    const c = { id: "chat", app: "Harbor", title: "checkout-bugs", w: Math.round(Math.min(Math.max(W * .3, 300), 430)), h: Math.round(Math.min(H * .66, 600)), r: 16 };
    c.x = Math.min(W - c.w - Math.round(W * .03), b.x + b.w + 28); if (c.x < b.x + b.w - 60) c.x = b.x + b.w - 60; c.y = b.y + Math.round(H * .045);
    return [b, c];
  },
  PAGE: 1720, HEAD: 52,
  view(b) { return { x: b.x, y: b.y + this.HEAD, w: b.w, h: b.h - this.HEAD }; },
  payRect(b, scroll) { const v = this.view(b); const p = this.cols(v); return { x: p.x, y: v.y - scroll + 604, w: p.w, h: 46 }; },
  cols(v) { const pad = Math.max(28, v.w * .055), gap = Math.max(26, v.w * .05), right = Math.max(230, v.w * .33); return { x: v.x + pad, w: v.w - pad * 2 - gap - right, rx: v.x + v.w - pad - right, rw: right, pad }; },

  // ------------------------------------------------------------ painting
  txt(c, s, x, y, { size = 13, weight = 400, color = "#1d2529", align = "left", max, mono, tag } = {}) {
    c.font = mono ? `${weight} ${size}px ui-monospace, "SF Mono", Menlo, monospace` : this.font(size, weight);
    c.fillStyle = color; c.textBaseline = "alphabetic"; c.textAlign = "left";
    let w = c.measureText(s).width;
    if (max && w > max) { while (s.length > 1 && c.measureText(s + "…").width > max) s = s.slice(0, -1); s += "…"; w = c.measureText(s).width; }
    if (align === "right") x -= w; else if (align === "center") x -= w / 2;
    c.fillText(s, x, y);
    if (this.collect) this.collect.push({ s, win: this._win, x, y: y - size * .95, w, h: size * 1.25, tag });
    return w;
  },
  rr(c, x, y, w, hh, r, fill, stroke, lw = 1) {
    c.beginPath(); c.roundRect(x, y, w, hh, r);
    if (fill) { c.fillStyle = fill; c.fill(); }
    if (stroke) { c.strokeStyle = stroke; c.lineWidth = lw; c.stroke(); }
  },

  wall(W, H, px) {
    const key = W + "x" + H + "@" + px; if (this._wall?.key === key) return this._wall.c;
    const c = document.createElement("canvas"); c.width = W * px; c.height = H * px; const g = c.getContext("2d"); g.scale(px, px);
    const sky = g.createLinearGradient(0, 0, 0, H);
    [[0, "#0d3a45"], [.3, "#1f6a6e"], [.52, "#6fae9f"], [.66, "#e9c79a"], [.72, "#f4d7ae"]].forEach(([o, k]) => sky.addColorStop(o, k));
    g.fillStyle = sky; g.fillRect(0, 0, W, H);
    const sx = W * .73, sy = H * .6, sun = g.createRadialGradient(sx, sy, 0, sx, sy, H * .55);
    sun.addColorStop(0, "rgba(255,238,205,.95)"); sun.addColorStop(.09, "rgba(255,226,178,.75)"); sun.addColorStop(.4, "rgba(255,206,150,.18)"); sun.addColorStop(1, "rgba(255,206,150,0)");
    g.fillStyle = sun; g.fillRect(0, 0, W, H);
    const ridge = (base, amp, seed, fill) => {
      g.beginPath(); g.moveTo(0, H);
      for (let x = 0; x <= W + 8; x += 8) { const u = x / W * 6 + seed; g.lineTo(x, base - amp * (.5 + .32 * Math.sin(u) + .2 * Math.sin(u * 2.3 + 1) + .09 * Math.sin(u * 5.1 + 2) + .03 * Math.sin(u * 13))); }
      g.lineTo(W, H); g.closePath(); g.fillStyle = fill; g.fill();
    };
    ridge(H * .69, H * .17, .4, "rgba(94,146,138,.75)"); ridge(H * .715, H * .13, 2.2, "rgba(52,112,112,.88)"); ridge(H * .735, H * .085, 4.4, "#23686b");
    const lake = g.createLinearGradient(0, H * .73, 0, H);
    [[0, "#d9bd96"], [.12, "#86ab9c"], [.45, "#23686c"], [1, "#0a2f3a"]].forEach(([o, k]) => lake.addColorStop(o, k));
    g.fillStyle = lake; g.fillRect(0, H * .735, W, H * .265);
    let r = 7; const rnd = () => (r = (r * 16807) % 2147483647) / 2147483647;
    for (let i = 0; i < 90; i++) { const y = H * .74 + Math.pow(rnd(), 1.6) * H * .25, near = (y - H * .74) / (H * .26); const w = (20 + rnd() * 120) * (.4 + near), x = i % 3 ? sx + (rnd() - .5) * W * (.12 + near * .3) : rnd() * W; g.fillStyle = `rgba(255,232,196,${(.26 * (1 - near * .8)).toFixed(3)})`; g.beginPath(); g.ellipse(x, y, w / 2, .7 + near * 1.3, 0, 0, 7); g.fill(); }
    ridge(H * 1.06, H * .15, 5.6, "#07252e");
    for (let i = 0; i < 46; i++) { const x = rnd() * W * .34, b = H * (.985 - rnd() * .02), hh = H * (.05 + rnd() * .1); g.strokeStyle = "#07252e"; g.lineWidth = 1.4 + rnd() * 1.4; g.beginPath(); g.moveTo(x, H); g.quadraticCurveTo(x + 3, b - hh * .5, x + (rnd() - .3) * 26, b - hh); g.stroke(); }
    this._wall = { key, c }; return c;
  },

  /** only: draw one window by itself. left: the windows to leave out. */
  draw(c, { W, H, t = performance.now(), log = this.log, only, left, px = 2, hover }) {
    const s = this.state(log, t), wins = this.layout(W, H);
    if (!only) c.drawImage(this.wall(W, H, Math.min(px, 2)), 0, 0, W, H);
    for (const w of wins) if ((!only || only === w.id) && !left?.includes(w.id)) {
      this._win = w.id;
      c.save();
      if (!only) { c.shadowColor = "rgba(4,22,28,.42)"; c.shadowBlur = 44 * px * .8; c.shadowOffsetY = 18 * px * .8; this.rr(c, w.x, w.y, w.w, w.h, w.r, "#fff"); c.shadowColor = "transparent"; }
      c.beginPath(); c.roundRect(w.x, w.y, w.w, w.h, w.r); c.clip();
      w.id === "browser" ? this.browser(c, w, s, t) : this.chat(c, w, s, t, hover);
      c.restore();
      if (!only) this.rr(c, w.x - .25, w.y - .25, w.w + .5, w.h + .5, w.r, null, "rgba(5,25,30,.28)", .5);
    }
    return s;
  },

  lights(c, x, y) { ["#ff5f57", "#febc2e", "#28c840"].forEach((k, i) => { c.beginPath(); c.arc(x + i * 23, y, 7, 0, 7); c.fillStyle = k; c.fill(); c.strokeStyle = "rgba(0,0,0,.12)"; c.lineWidth = .5; c.stroke(); }); },

  browser(c, w, s, t) {
    c.fillStyle = "#fff"; c.fillRect(w.x, w.y, w.w, w.h);
    const v = this.view(w);
    c.save(); c.beginPath(); c.rect(v.x, v.y, v.w, v.h); c.clip();
    this.page(c, v, s.scroll, s, t); c.restore();
    c.fillStyle = "#fff"; c.fillRect(w.x, w.y, w.w, 52); c.fillStyle = "rgba(0,0,0,.1)"; c.fillRect(w.x, w.y + 51.5, w.w, .5);
    this.lights(c, w.x + 26, w.y + 26);
    const bw = Math.min(420, w.w * .5), bx = Math.max(w.x + 188, w.x + w.w / 2 - bw / 2); this.rr(c, bx, w.y + 8, bw, 36, 18, "#f4f4f4", "rgba(0,0,0,.1)", .5);
    this.txt(c, "marlow.test/checkout", w.x + w.w / 2, w.y + 30.5, { size: 13, color: "#46525a", align: "center" });
    c.strokeStyle = "#7b868c"; c.lineWidth = 1.6; c.lineCap = "round"; c.lineJoin = "round";
    this.rr(c, w.x + 100, w.y + 8, 78, 36, 18, "#f8f8f8", "rgba(0,0,0,.1)", .5); [[w.x + 120, 1], [w.x + 158, -1]].forEach(([x, d]) => { c.strokeStyle = "rgba(0,0,0,.6)"; c.lineWidth = 1.6; c.globalAlpha = d > 0 ? 1 : .5; c.beginPath(); c.moveTo(x + 3 * d, w.y + 21); c.lineTo(x - 2 * d, w.y + 26); c.lineTo(x + 3 * d, w.y + 31); c.stroke(); c.globalAlpha = 1; });
    // The scroll bar.
    const len = v.h * v.h / this.PAGE, at = s.scroll / (this.PAGE - v.h) * (v.h - len - 8) + 4;
    this.rr(c, v.x + v.w - 9, v.y + at, 5, len, 3, "rgba(20,35,40,.2)");
  },

  field(c, x, y, w, label, value, o = {}) {
    this.txt(c, label, x, y, { size: 12, weight: 500, color: "#5b686f" });
    this.rr(c, x + .5, y + 8.5, w - 1, 39, 8, "#fff", o.bad ? "#d5414e" : "#d4dadb");
    this.txt(c, value, x + 13, y + 33, { size: 14, color: "#1b2428", max: w - 24, tag: o.tag });
  },
  lamp(c, x, y, w, hh, kind, tint) {
    this.rr(c, x, y, w, hh, 10, tint); const cx = x + w / 2, k = Math.min(w, hh) / 100;
    c.save(); c.translate(cx, y + hh / 2); c.scale(k, k); c.lineCap = "round"; c.strokeStyle = "#20343a"; c.fillStyle = "#20343a"; c.lineWidth = 3.4;
    if (kind === 0) { c.beginPath(); c.moveTo(-16, 34); c.lineTo(-16, 4); c.quadraticCurveTo(-16, -30, 14, -30); c.stroke(); c.beginPath(); c.ellipse(-16, 35, 15, 3.6, 0, 0, 7); c.fill(); c.beginPath(); c.moveTo(4, -18); c.quadraticCurveTo(16, -40, 30, -18); c.closePath(); c.fillStyle = "#e4873c"; c.fill(); const g = c.createRadialGradient(17, -14, 0, 17, -10, 34); g.addColorStop(0, "rgba(255,214,140,.7)"); g.addColorStop(1, "rgba(255,214,140,0)"); c.fillStyle = g; c.beginPath(); c.moveTo(4, -17); c.lineTo(30, -17); c.lineTo(44, 24); c.lineTo(-10, 24); c.fill(); }
    if (kind === 1) { c.beginPath(); c.moveTo(0, 34); c.lineTo(0, 0); c.stroke(); c.beginPath(); c.ellipse(0, 35, 16, 3.6, 0, 0, 7); c.fill(); c.beginPath(); c.moveTo(-14, -32); c.lineTo(14, -32); c.lineTo(25, 2); c.lineTo(-25, 2); c.closePath(); c.fillStyle = "#f7e6c8"; c.fill(); c.strokeStyle = "#cfb78d"; c.lineWidth = 1.4; c.stroke(); }
    if (kind === 2) { c.beginPath(); c.moveTo(0, -48); c.lineTo(0, -16); c.stroke(); c.beginPath(); c.arc(0, 4, 21, 0, 7); c.fillStyle = "#fbf2df"; c.fill(); c.strokeStyle = "#d8c49b"; c.lineWidth = 1.4; c.stroke(); }
    if (kind === 3) { c.beginPath(); c.moveTo(0, 36); c.lineTo(0, -10); c.stroke(); c.beginPath(); c.moveTo(-13, 36); c.lineTo(13, 36); c.stroke(); c.beginPath(); c.arc(0, -12, 17, Math.PI, 0); c.closePath(); c.fillStyle = "#1c7f78"; c.fill(); }
    c.restore();
  },

  page(c, v, scroll, s, t) {
    const p = this.cols(v), y0 = v.y - scroll, X = p.x, T = this.txt.bind(this);
    c.fillStyle = "#fff"; c.fillRect(v.x, y0, v.w, this.PAGE);
    T(c, "Marlow", X, y0 + 44, { size: 21, weight: 700, color: "#16282d" });
    ["Lamps", "Shades", "Journal"].forEach((n, i) => T(c, n, v.x + v.w - p.pad - 170 + i * 62, y0 + 43, { size: 13, color: "#5b686f" }));
    c.fillStyle = "#e9eded"; c.fillRect(X, y0 + 66, v.w - p.pad * 2, 1);
    T(c, "Checkout", X, y0 + 116, { size: 28, weight: 700, color: "#16282d" });
    T(c, "Contact", X, y0 + 156, { size: 15, weight: 600 });
    this.field(c, X, y0 + 180, p.w, "Email", "june.okafor@example.com", { tag: "email" });
    this.field(c, X, y0 + 250, p.w, "Phone", "+1 (555) 013-2264", { tag: "phone" });
    T(c, "Delivery", X, y0 + 334, { size: 15, weight: 600 });
    this.field(c, X, y0 + 358, p.w, "Address", "18 Harbour Lane, Flat 4, Bristol", { tag: "address" });
    T(c, "Payment", X, y0 + 442, { size: 15, weight: 600 });
    const cw = p.w * .58, half = (p.w - cw - 20) / 2;
    this.field(c, X, y0 + 466, cw, "Card number", "4242 4242 4242 4242", { tag: "card" });
    this.field(c, X + cw + 10, y0 + 466, half, "Expires", "08/29"); this.field(c, X + cw + 20 + half, y0 + 466, half, "Code", "•••");
    const since = s.pay == null ? null : t - s.pay, busy = since != null && since < 1500, bad = since != null && since >= 1500;
    if (bad) {
      const k = clamp((since - 1500) / 220, 0, 1); c.globalAlpha = k;
      this.rr(c, X, y0 + 534, p.w, 52, 9, "#fdeced", "#f3c3c8"); c.beginPath(); c.arc(X + 24, y0 + 560, 9, 0, 7); c.fillStyle = "#cf3040"; c.fill(); T(c, "!", X + 24, y0 + 564.5, { size: 13, weight: 700, color: "#fff", align: "center" });
      T(c, "Payment failed", X + 44, y0 + 556, { size: 13, weight: 600, color: "#8f1d2a" }); T(c, "Error 0x5F: total is not a number", X + 44, y0 + 573, { size: 12, color: "#a5434e", max: p.w - 60 }); c.globalAlpha = 1;
    }
    const b = { x: X, y: y0 + 604, w: p.w, h: 46 }; this.rr(c, b.x, b.y, b.w, b.h, 10, busy ? "#2d5a60" : "#12343b");
    if (busy) { const a = since / 160; c.strokeStyle = "rgba(255,255,255,.3)"; c.lineWidth = 2.4; c.beginPath(); c.arc(b.x + b.w / 2, b.y + 23, 9, 0, 7); c.stroke(); c.strokeStyle = "#fff"; c.beginPath(); c.arc(b.x + b.w / 2, b.y + 23, 9, a, a + 1.6); c.stroke(); }
    else T(c, "Pay now", b.x + b.w / 2, b.y + 28.5, { size: 15, weight: 600, color: "#fff", align: "center" });
    // The order.
    const R = p.rx, rw = p.rw; this.rr(c, R, y0 + 92, rw, 366, 14, "#f5f7f6");
    T(c, "Your order", R + 20, y0 + 124, { size: 15, weight: 600 });
    [["Arc desk lamp", "Brass", "$148.00", 0, "#e3ecea"], ["Linen shade", "Two, oat", "$64.00", 1, "#efe9df"]].forEach(([n, d, m, k, tint], i) => {
      const y = y0 + 142 + i * 78; this.lamp(c, R + 20, y, 62, 62, k, tint); T(c, n, R + 94, y + 26, { size: 13.5, weight: 600, max: rw - 114 }); T(c, d, R + 94, y + 45, { size: 12, color: "#6a767c", max: rw - 180 }); T(c, m, R + rw - 20, y + 45, { size: 12.5, align: "right" });
    });
    c.fillStyle = "#dde3e2"; c.fillRect(R + 20, y0 + 312, rw - 40, 1);
    [["Subtotal", "$212.00"], ["Shipping", "$9.00"], ["Discount", "$NaN"]].forEach(([a, m], i) => { const y = y0 + 338 + i * 24; T(c, a, R + 20, y, { size: 13, color: "#5b686f" }); T(c, m, R + rw - 20, y, { size: 13, align: "right", color: m.includes("NaN") ? "#c22f3e" : "#1d2529", weight: m.includes("NaN") ? 600 : 400 }); });
    c.fillStyle = "#dde3e2"; c.fillRect(R + 20, y0 + 402, rw - 40, 1);
    T(c, "Total", R + 20, y0 + 434, { size: 16, weight: 700 }); T(c, "$NaN", R + rw - 20, y0 + 434, { size: 16, weight: 700, align: "right" });
    // Further down the page.
    T(c, "Goes well with these", X, y0 + 736, { size: 20, weight: 700, color: "#16282d" });
    const all = v.w - p.pad * 2, n = 3, gw = (all - 18 * (n - 1)) / n;
    [["Globe pendant", "$96.00", 2, "#e6ecef"], ["Field lamp", "$118.00", 3, "#dfeae7"], ["Oat shade", "$32.00", 1, "#efe9df"], ["Arc floor lamp", "$240.00", 0, "#ece6e0"], ["Glass pendant", "$132.00", 2, "#e3ecea"], ["Reading lamp", "$88.00", 3, "#eceaf0"]].forEach(([a, m, k, tint], i) => {
      const x = X + (i % n) * (gw + 18), y = y0 + 760 + Math.floor(i / n) * 254; this.lamp(c, x, y, gw, 184, k, tint); T(c, a, x + 2, y + 206, { size: 13.5, weight: 600, max: gw }); T(c, m, x + 2, y + 225, { size: 13, color: "#6a767c" });
    });
    this.rr(c, X, y0 + 1290, all, 190, 14, "#12343b"); T(c, "Light for long evenings", X + 34, y0 + 1364, { size: 24, weight: 700, color: "#fff", max: all - 60 }); T(c, "Every lamp ships with a warm bulb and a ten year promise.", X + 34, y0 + 1394, { size: 14, color: "#b9d2d3", max: all - 60 });
    this.rr(c, X + 34, y0 + 1416, 128, 36, 9, "#fff"); T(c, "Read the journal", X + 98, y0 + 1438.5, { size: 13, weight: 600, align: "center" });
    c.fillStyle = "#e9eded"; c.fillRect(X, y0 + 1540, all, 1);
    ["Marlow Lighting, Bristol", "Returns", "Shipping", "Contact"].forEach((a, i) => T(c, a, X + [0, 190, 260, 335][i], y0 + 1574, { size: 12.5, color: "#7a868c" }));
    T(c, "hello@marlow.test", X, y0 + 1602, { size: 12.5, color: "#7a868c", tag: "email" });
  },

  chat(c, w, s, t, hover) {
    c.fillStyle = "#fff"; c.fillRect(w.x, w.y, w.w, w.h);
    c.fillStyle = "rgba(0,0,0,.07)"; c.fillRect(w.x, w.y + 52, w.w, .5); this.lights(c, w.x + 26, w.y + 26);
    const T = this.txt.bind(this);
    T(c, "# checkout-bugs", w.x + 100, w.y + 24, { size: 13, weight: 600 }); T(c, "4 people", w.x + 100, w.y + 39, { size: 11, color: "#7a868c" });
    const top = w.y + 53, foot = 66, bottom = w.y + w.h - foot;
    const base = [{ who: "Maya", tint: "#d9774a", at: "10:42", text: "Can someone reproduce the bug?" }, { who: "Theo", tint: "#4b7fc4", at: "10:43", text: "Works on my machine" }, { who: "Maya", tint: "#d9774a", at: "10:44", text: "A short recording would help a lot." }];
    const items = [...base, ...s.msgs.map(m => ({ who: "You", tint: "#0d857b", at: "now", ...m, born: m.t }))];
    const size = m => m.img ? (() => { const mw = Math.min(w.w - 92, 250), k = Math.min(mw / m.img.width, 170 / m.img.height); return [m.img.width * k, m.img.height * k]; })() : null;
    const tall = m => 24 + (m.text ? 20 : 0) + (m.img ? size(m)[1] + 12 : 0) + 14;
    let sum = items.reduce((a, m) => a + tall(m), 0), y = Math.min(top + 14, bottom - 8 - sum);
    c.save(); c.beginPath(); c.rect(w.x, top, w.w, bottom - top); c.clip();
    for (const m of items) {
      const k = m.born ? clamp((t - m.born) / 240, 0, 1) : 1, e = 1 - Math.pow(1 - k, 3); c.globalAlpha = e; const oy = (1 - e) * 14;
      c.beginPath(); c.arc(w.x + 32, y + 20 + oy, 15, 0, 7); c.fillStyle = m.tint; c.fill(); T(c, m.who[0], w.x + 32, y + 25 + oy, { size: 13, weight: 600, color: "#fff", align: "center" });
      const nw = T(c, m.who, w.x + 58, y + 17 + oy, { size: 13, weight: 600 }); T(c, m.at, w.x + 58 + nw + 8, y + 17 + oy, { size: 11, color: "#97a1a6" });
      if (m.text) T(c, m.text, w.x + 58, y + 36 + oy, { size: 13.5, color: "#2b363b", max: w.w - 74 });
      if (m.img) { const [iw, ih] = size(m), iy = y + (m.text ? 48 : 28) + oy; c.save(); c.beginPath(); c.roundRect(w.x + 58, iy, iw, ih, 9); c.clip(); c.drawImage(m.img, w.x + 58, iy, iw, ih); c.restore(); this.rr(c, w.x + 58, iy, iw, ih, 9, null, "rgba(0,0,0,.14)", .5);
        if (m.video) { c.beginPath(); c.arc(w.x + 58 + iw / 2, iy + ih / 2, 19, 0, 7); c.fillStyle = "rgba(10,20,24,.72)"; c.fill(); c.beginPath(); c.moveTo(w.x + 53 + iw / 2, iy + ih / 2 - 8); c.lineTo(w.x + 67 + iw / 2, iy + ih / 2); c.lineTo(w.x + 53 + iw / 2, iy + ih / 2 + 8); c.closePath(); c.fillStyle = "#fff"; c.fill(); } }
      c.globalAlpha = 1; y += tall(m);
    }
    c.restore();
    this.rr(c, w.x + 14.5, bottom + 6.5, w.w - 29, 43, 11, "#fff", hover ? "#0d857b" : "#d4dadb", hover ? 2 : 1);
    if (hover) { this.rr(c, w.x + 14.5, bottom + 6.5, w.w - 29, 43, 11, "rgba(13,133,123,.08)"); T(c, "Drop to share", w.x + w.w / 2, bottom + 33, { size: 13.5, weight: 600, color: "#0b736b", align: "center" }); }
    else { T(c, "Message #checkout-bugs", w.x + 30, bottom + 33, { size: 13.5, color: "#97a1a6" }); if (Math.floor(t / 550) % 2) { c.fillStyle = "#1d2529"; c.fillRect(w.x + 28, bottom + 20, 1.2, 17); } }
  },

  /** Every piece of text with its place. Stands in for text recognition. */
  words(opts) {
    const c = this._probe ??= document.createElement("canvas").getContext("2d"); this.collect = [];
    if (opts.long) { c.save(); this.page(c, { x: 0, y: 0, w: opts.w, h: opts.h }, 0, this.state(opts.log || this.log, opts.t ?? performance.now()), opts.t ?? performance.now()); c.restore(); }
    else this.draw(c, { ...opts, px: 1 });
    const out = this.collect; this.collect = null; if (opts.long) return out;
    // Only what is really in sight: not scrolled away, not under another window.
    const [b, ch] = this.layout(opts.W, opts.H), v = this.view(b);
    return out.filter(w => w.win !== "browser" || w.y < b.y + 52 && w.y + w.h < b.y + 52 && w.y > b.y || (w.y >= v.y - 2 && w.y + w.h <= v.y + v.h + 2)).filter(w => opts.only || opts.left?.includes("chat") || w.win !== "browser" || !(w.x < ch.x + ch.w && w.x + w.w > ch.x && w.y < ch.y + ch.h && w.y + w.h > ch.y));
  },
};

// The live desktop behind everything.
const Desk = {
  init() {
    this.el = $("#desk"); this.c = this.el.getContext("2d", { willReadFrequently: false });
    const loop = () => { requestAnimationFrame(loop); const t = performance.now(), s = Scene.state(Scene.log, t);
      const busy = this.busy || (s.pay && t - s.pay < 2200) || s.msgs.some(m => t - m.t < 500);
      const beat = Math.floor(t / 550); if (Scene.dirty || busy || beat !== this.beat) { this.beat = beat; Scene.dirty = false; this.paint(t); } };
    this.size(); loop();
    this.el.addEventListener("wheel", e => { const [b] = Scene.layout(Stage.W, Stage.H); if (!inside(Stage.pt(e), b)) return; e.preventDefault(); this.scrollBy(e.deltaY); }, { passive: false });
    this.el.addEventListener("pointerdown", e => this.press(Stage.pt(e)));
    this.el.addEventListener("pointermove", e => { const p = Stage.pt(e), [b] = Scene.layout(Stage.W, Stage.H); this.el.style.cursor = inside(p, Scene.payRect(b, this.scroll)) && inside(p, Scene.view(b)) ? "pointer" : "default"; });
  },
  get scroll() { return Scene.state(Scene.log, performance.now()).scroll; },
  scrollBy(d) { const [b] = Scene.layout(Stage.W, Stage.H), max = Scene.PAGE - Scene.view(b).h; const y = clamp(this.scroll + d, 0, max); if (y !== this.scroll) Scene.add({ type: "scroll", y }); return y < max; },
  press(p) {
    const [b, c] = Scene.layout(Stage.W, Stage.H);
    if (!inside(p, c) && inside(p, Scene.view(b)) && inside(p, Scene.payRect(b, this.scroll))) { const s = Scene.state(Scene.log, performance.now()); if (!s.pay || performance.now() - s.pay > 1500) Scene.add({ type: "pay" }); }
  },
  size() { const d = Stage.dpr; this.el.width = Math.round(Stage.W * d); this.el.height = Math.round(Stage.H * d); this.el.style.width = Stage.W + "px"; this.el.style.height = Stage.H + "px"; this.d = d; Scene.dirty = true; },
  paint(t) { const c = this.c; c.setTransform(this.d, 0, 0, this.d, 0, 0); Scene.draw(c, { W: Stage.W, H: Stage.H, t, px: this.d, hover: this.hover }); },
  windowAt(p) { return [...Scene.layout(Stage.W, Stage.H)].reverse().find(w => inside(p, w)); },
};
