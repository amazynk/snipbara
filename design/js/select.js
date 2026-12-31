// Choosing what to capture, straight on the screen.
"use strict";

const TARGETS = {
  area: { icon: "area", label: "Area", key: "A" }, window: { icon: "window", label: "Window", key: "W" }, screen: { icon: "screen", label: "Screen", key: "F" },
  scroll: { icon: "scroll", label: "Scrolling", key: "L", pic: true }, text: { icon: "copytext", label: "Text", key: "T", pic: true },
};

const Select = {
  /** The windows that stay out of the next recording. */
  left: new Set(),
  init() {
    const hs = ["nw", "n", "ne", "e", "se", "s", "sw", "w"].map(d => h(`i.hd.${d}`, { "data-d": d }));
    this.el = h("div#select", {}, this.veil = h("div.veil"), this.covers = h("div.covers"), this.lastEl = h("div.last", {}, h("span", {}, "Last area")), this.box = h("div.sel", {}, h("div.sel-edge"), hs), this.words = h("div.words"),
      this.gx = h("div.guide.v"), this.gy = h("div.guide.h"), this.cx = h("div.cross.v"), this.cy = h("div.cross.h"), this.chip = h("button.chip", { type: "button", "data-tip": "Type an Exact Size" }), this.loupe = h("div.loupe", {}, this.lc = h("canvas"), this.ll = h("div.loupe-l")),
      this.hideB = h("button.leave-b", { type: "button", tabIndex: -1, onpointerdown: e => e.stopPropagation(), onclick: () => this.leave() }, this.hideL = h("span"), h("kbd", {}, "H")));
    $("#select-slot").append(this.el);
    this.body = new Body({ x: 0, y: 0, w: 0, h: 0, o: 0 }, v => { const s = this.box.style; s.transform = `translate(${v.x}px,${v.y}px)`; s.width = Math.max(0, v.w) + "px"; s.height = Math.max(0, v.h) + "px"; s.opacity = clamp(v.o, 0, 1); this.label(v); });
    this.el.addEventListener("pointermove", e => this.hover(Stage.pt(e), e)); this.el.addEventListener("pointerdown", e => this.down(e)); this.el.addEventListener("contextmenu", e => { e.preventDefault(); this.step(); }); this.el.addEventListener("pointerleave", () => { this.loupe.classList.remove("on"); this.el.classList.remove("crossed"); this.offer(null); });
    addEventListener("resize", () => requestAnimationFrame(() => { const s = this.sel; if (this.on) { this.cover(); this.offer(null); } if (!this.on || !s) return; const w = Math.min(s.w, Stage.W), hh = Math.min(s.h, Stage.H); this.put({ x: clamp(s.x, 0, Stage.W - w), y: clamp(s.y, 0, Stage.H - hh), w, h: hh }); Bar.clear(this.sel); }));
    this.chip.addEventListener("pointerdown", e => e.stopPropagation()); this.chip.addEventListener("click", () => this.type(this.sel ? `${Math.round(this.sel.w * 2)} × ${Math.round(this.sel.h * 2)}` : "", true));
  },

  /** The bar by itself. Nothing dims, the pointer stays a pointer and everything behind it still works. */
  rest(keyed = true) { if (Rec.on || Scroller.on || this.on) return; Pop.close(); this.phase = "aim"; this.sel = null; this.keyed = keyed; const quiet = Bar.name; this.paintBar(true, true); if (!quiet) { Bar.peek(true, "watch"); setTimeout(() => Bar.name === "rest" && Bar.peek(false), 1700); } else Bar.peek(false); },
  /** Letters work until you click into another app. */
  restKey(k) {
    if (!this.keyed || k.m || k.typing) return false; if (k.k === "Esc") { Bar.hide(); return true; } if (k.k === "R") { Recents.open({ back: true }); return true; } if (k.k === "Tab") { this.mode(Prefs.mode === "pic" ? "rec" : "pic"); return true; }
    const id = Object.keys(TARGETS).find(i => TARGETS[i].key === k.k); if (id && !(Prefs.mode === "rec" && TARGETS[id].pic)) { this.open({ target: id }); return true; }
    const o = Prefs.mode === "rec" && { M: "mic", U: "sound", C: "camera", K: "keys" }[k.k]; if (o) { this.flip(o); return true; } if (k.k === "D") { this.timerMenu(); return true; } return false;
  },
  /** An area already chosen survives the switch between a picture and a recording. */
  mode(v) {
    Prefs.mode = v; this.cover(); this.offer(); const changes = v === "rec" && TARGETS[Prefs.target].pic; if (changes) Prefs.target = "area"; this.paintBar(false, undefined, true); if (!this.on) return;
    if (this.phase === "set" && !changes) { Rec.preview(v === "rec" && Prefs.camera ? this.sel : null); if (v === "pic") Bar.peek(false); this.hints(); } else this.setTarget(Prefs.target);
  },

  open({ mode, target } = {}) {
    if (Rec.on) return; this.rested = Bar.name === "rest" || (this.on && this.rested); Pop.close(); if (this.on) { this.setTarget(target || Prefs.target); return; }
    Prefs.mode = mode || Prefs.mode; Prefs.target = target || Prefs.target; if (Prefs.mode === "rec" && TARGETS[Prefs.target].pic) Prefs.target = "area";
    this.on = true; this.phase = "aim"; this.sel = null; this.only = null; this.left = new Set(); this.cover(); this.offer(null); Win.hideAll(); Shelf.dim(true); this.el.className = "on"; document.body.classList.add("picking");
    this.body.set({ x: Stage.W * .3, y: Stage.H * .3, w: Stage.W * .4, h: Stage.H * .4, o: 0 });
    this.off = Keys.push(k => this.key(k)); this.offUp = e => { if (e.key === " ") this.space = false; }; addEventListener("keyup", this.offUp);
    this.paintBar(true); this.setTarget(Prefs.target, true); Bar.peek(true, "watch"); setTimeout(() => this.on && this.phase === "aim" && Bar.peek(false), 1700);
  },
  /** Esc steps back to the resting bar if that is where you started. The cross puts everything away. */
  close(silent, all) {
    if (!this.on) { if (all) Bar.hide(); return; } this.on = false; this.off(); Bar.avoid = null; removeEventListener("keyup", this.offUp); this.el.className = ""; document.body.classList.remove("picking"); this.words.replaceChildren(); this.input?.remove(); this.input = null;
    Shelf.dim(false); if (!silent) { Win.showAll(); if (this.rested && !all) this.rest(); else Bar.hide(); }
  },

  // ------------------------------------------------------------ the bar while choosing
  paintBar(first, rest = Bar.name === "rest" && !this.on, fresh) {
    const rec = Prefs.mode === "rec", node = h("div.pick"), last = Caps.shown[0];
    if (last) node.append(h("button.lastshot", { type: "button", "aria-label": "Recent Captures", "data-tip": "Recent Captures", "data-key": "R", onclick: () => Recents.open({ back: true }) }, thumb(last, 42, 30)));
    node.append(segmented([["pic", "Picture", "camera", "Picture", "Tab"], ["rec", "Recording", "dot", "Recording", "Tab"]], Prefs.mode, v => this.mode(v)), h("hr"));
    const row = h("div.targets"); for (const [id, t] of Object.entries(TARGETS)) if (!rec || !t.pic) row.append(h(`button.target${id === Prefs.target && !rest ? ".on" : ""}`, { type: "button", "data-id": id, "data-tip": { area: "Drag over any part", window: "One window by itself", screen: "Everything on this display", scroll: "A whole page, longer than the screen", text: "Copy words you can’t select" }[id], "data-key": t.key, "aria-pressed": rest ? null : String(id === Prefs.target), onclick: () => rest ? this.open({ target: id }) : this.setTarget(id) }, icon(t.icon, 20), h("span", {}, t.label)));
    node.append(row, h("hr"));
    const opts = h("div.opts");
    if (rec) for (const [id, ic, off, tip, key] of [["mic", "mic", "micoff", "Microphone", "M"], ["sound", "sound", "soundoff", "Sound from This Mac", "U"], ["camera", "webcam", "webcam", "Your Camera", "C"], ["keys", "keyboard", "keyboard", "Show Shortcuts, Not What You Type", "K"]])
      opts.append(h(`button.opt${Prefs[id] ? ".on" : ""}`, { type: "button", "data-id": id, "data-tip": tip, "data-key": key, "aria-label": tip, "aria-pressed": String(Prefs[id]), onclick: () => this.flip(id) }, icon(Prefs[id] ? ic : off, 18)));
    const wait = `Wait Before ${rec ? "Recording" : "Capturing"}`;
    this.timerBtn = h(`button.opt.timer${Prefs.timer ? ".on" : ""}`, { type: "button", "data-id": "timer", "data-tip": wait, "data-key": "D", "aria-label": Prefs.timer ? `${wait}, ${Prefs.timer} seconds` : wait, "aria-haspopup": "menu", "aria-expanded": "false", onclick: () => this.timerMenu() }, icon("timer", 18), Prefs.timer ? h("b", {}, Prefs.timer + " s") : null);
    opts.append(this.timerBtn); node.append(opts);
    this.goBtn = h(`button.btn.go${rec ? ".rec" : ".ink"}`, { type: "button", onclick: () => this.go() }, rec ? h("i.reddot") : icon("camera", 16), h("span", {}, rec ? "Record" : Prefs.target === "scroll" ? "Start" : "Take Picture"), h("kbd", {}, "⏎"));
    if (this.phase === "set") node.append(this.goBtn);
    node.append(iconBtn("close", rest ? "Put Away" : "Cancel", () => this.close(false, true), { key: "Esc", size: 16, kind: "round" }));
    Bar.show(rest ? "rest" : "pick", node, { fresh }); rest ? Bar.hint() : this.hints();
  },
  timerMenu() {
    const byKey = !this.timerBtn.matches(":hover"), p = Pop.open(this.timerBtn, menu([{ title: "Start After" }, ...[[0, "No Wait"], [3, "3 Seconds"], [5, "5 Seconds"], [10, "10 Seconds"]].map(([n, l]) => ({ label: l, on: Prefs.timer === n, go: () => { Prefs.timer = n; this.paintBar(); } }))], true), { side: "above", gap: 14 });
    if (p && byKey) $("[aria-checked=true]", p)?.focus();
  },
  flip(id) { Prefs[id] = !Prefs[id]; this.paintBar(); if (id === "camera") Rec.preview(Prefs.camera && this.sel ? this.sel : null); },
  hints() {
    const t = Prefs.target, set = this.phase === "set";
    if (set) return Bar.hint("Drag to adjust.", "|⏎", Prefs.mode === "rec" ? "starts," : "takes it,", "|Esc", "goes back");
    Bar.hint(...({ area: ["Drag over an area.", "|Space", "picks a window,", "|⏎", Prefs.lastArea ? "uses the last area" : "uses the whole screen"], window: ["Click a window.", "|Space", "goes back to an area"], screen: ["Click anywhere, or press", "|⏎"], scroll: ["Click the part that scrolls, or drag over it"], text: ["Drag over any words, even in a picture or a video"] }[t]));
  },
  setTarget(id, first) {
    Prefs.target = id; if (Prefs.mode === "rec" && TARGETS[id].pic) { Prefs.mode = "pic"; this.phase = "aim"; this.paintBar(); }
    if (this.phase === "set") { this.phase = "aim"; Rec.preview(null); Bar.peek(false); } Bar.avoid = null; this.sel = null; this.only = null; this.input?.remove(); this.input = null;
    if (!first) this.paintBar(); this.el.dataset.target = id; this.el.dataset.phase = this.phase; this.loupe.classList.remove("on"); this.el.classList.remove("crossed"); this.words.replaceChildren(); this.lines = null;
    const l = Prefs.lastArea, last = id === "area" && l && l.x + l.w <= Stage.W && l.y + l.h <= Stage.H; this.lastEl.classList.toggle("on", !!last); if (last) Object.assign(this.lastEl.style, { left: l.x + "px", top: l.y + "px", width: l.w + "px", height: l.h + "px" });
    if (id === "screen") this.body.to({ x: 0, y: 0, w: Stage.W, h: Stage.H, o: 1 }, "settle"); else if (id === "area" || id === "text") this.body.to({ o: 0 }, "quick"); else this.pickWindow(this.p || { x: Stage.W * .3, y: Stage.H * .5 });
    if (id === "text") this.lines = Scene.words({ W: Stage.W, H: Stage.H, t: performance.now() }); this.hints(); this.cover(); this.offer();
  },
  pickWindow(p) {
    const w = Prefs.target === "scroll" ? Scene.layout(Stage.W, Stage.H)[0] : Desk.windowAt(p); this.over = w;
    if (!w) return this.body.to({ o: 0 }, "quick"); const r = Prefs.target === "scroll" ? Scene.view(w) : w;
    if (this.body.v.o < .1) this.body.set({ x: r.x + 14, y: r.y + 14, w: r.w - 28, h: r.h - 28 }); this.box.style.setProperty("--r", (Prefs.target === "scroll" ? 2 : w.r) + "px"); this.body.to({ x: r.x, y: r.y, w: r.w, h: r.h, o: 1 }, "settle");
  },

  // ------------------------------------------------------------ leaving a window out of a recording
  /** One window by itself has nothing to leave out, and a picture shows what stands still. */
  get leaves() { return this.on && Prefs.mode === "rec" && !this.only && (this.phase === "set" || Prefs.target === "area" || Prefs.target === "screen"); },
  /** The button sits on the window it is about, inside the chosen area and never under another window. */
  offer(p = this.p) {
    const all = Scene.layout(Stage.W, Stage.H), s = this.phase === "set" && this.sel, w = p && this.leaves && this.phase !== "drag" ? Desk.windowAt(p) : null, meets = w && !(s && (s.x >= w.x + w.w || s.x + s.w <= w.x || s.y >= w.y + w.h || s.y + s.h <= w.y));
    this.near = meets ? w : null; this.hideB.classList.toggle("on", !!meets); if (!meets) return; const out = this.left.has(w.id); this.hideL.textContent = out ? "Show Window" : "Hide Window";
    const W = this.hideB.offsetWidth, H = 28, y = Math.max(w.y, s ? s.y : 0) + 16; let x = Math.min(w.x + w.w, s ? s.x + s.w : Stage.W) - 16 - W;
    for (const o of all.slice(all.findIndex(q => q.id === w.id) + 1)) if (o.x < x + W + 8 && o.x + o.w > x && o.y < y + H + 8 && o.y + o.h > y) x = o.x - W - 8; this.hideB.style.transform = `translate(${Math.max(w.x + 16, x)}px,${y}px)`;
  },
  /** A window that stays out is covered, because nobody knows yet what is behind it. */
  cover(fresh) {
    const all = Scene.layout(Stage.W, Stage.H), round = (x, y, w, hh, r) => `M${x + r} ${y}h${w - 2 * r}a${r} ${r} 0 0 1 ${r} ${r}v${hh - 2 * r}a${r} ${r} 0 0 1 ${-r} ${r}h${2 * r - w}a${r} ${r} 0 0 1 ${-r} ${-r}v${2 * r - hh}a${r} ${r} 0 0 1 ${r} ${-r}Z`; this.covers.replaceChildren(...(this.leaves ? all : []).filter(w => this.left.has(w.id)).map(w => {
      const el = h("div.cover", { style: `left:${w.x}px;top:${w.y}px;width:${w.w}px;height:${w.h}px;border-radius:${w.r}px` }, icon("eyeoff", 18), "Not in the recording"), over = all.slice(all.indexOf(w) + 1).map(o => round(o.x - w.x, o.y - w.y, o.w, o.h, o.r)).join("");
      if (over) el.style.clipPath = `path(evenodd, "M0 0H${w.w}V${w.h}H0Z${over}")`; if (w.id === fresh) fade(el, 0, 1, 140); return el; }));
  },
  /** The button and its key. The key always answers, or people think it is broken. */
  leave() {
    const w = this.near, say2 = (...parts) => { Bar.hint(...parts); clearTimeout(this.sayT); this.sayT = setTimeout(() => this.on && this.hints(), 3200); };
    if (Prefs.mode !== "rec") return say2("Only a recording can leave a window out.", "|Tab", "switches to one"); if (!this.leaves) return say2("This records one window and nothing else"); if (!w) return say2("Point at a window, then press", "|H", "to hide it");
    const out = !this.left.has(w.id); out ? this.left.add(w.id) : this.left.delete(w.id); this.cover(w.id); this.offer(); say(out ? `${w.app} stays out of the recording` : `${w.app} is in the recording again`);
  },

  // ------------------------------------------------------------ pointer
  hover(p, e) {
    this.p = p; const t = Prefs.target, aim = this.phase === "aim", free = t === "area" || t === "text"; if (e && e.target.closest(".leave-b")) { this.loupe.classList.remove("on"); this.el.classList.remove("crossed"); return; } if (e && e.target.closest(".chip,.loupe")) return; this.offer(p);
    const show = free && (aim || this.phase === "drag"); this.el.classList.toggle("crossed", show && aim);
    if (show) { this.cx.style.transform = `translateX(${p.x}px)`; this.cy.style.transform = `translateY(${p.y}px)`; this.magnify(p); } this.loupe.classList.toggle("on", show && t === "area");
    if (aim && (t === "window" || t === "scroll")) this.pickWindow(p);
  },
  magnify(p) {
    const n = 15, m = 11, z = 8, c = this.lc, d = Desk.d, g = c.getContext("2d"); if (c.width !== n * z * 2) { c.width = n * z * 2; c.height = m * z * 2; } g.imageSmoothingEnabled = false; g.fillStyle = "#1e1e1e"; g.fillRect(0, 0, c.width, c.height);
    const px = Math.floor(p.x * d), py = Math.floor(p.y * d); g.drawImage(Desk.el, px - (n >> 1), py - (m >> 1), n, m, 0, 0, c.width, c.height);
    g.strokeStyle = "rgba(110,130,138,.28)"; g.lineWidth = 1; g.beginPath(); for (let i = 1; i < n; i++) { g.moveTo(i * z * 2, 0); g.lineTo(i * z * 2, c.height); } for (let i = 1; i < m; i++) { g.moveTo(0, i * z * 2); g.lineTo(c.width, i * z * 2); } g.stroke();
    let hex = ""; try { const q = g.getImageData((n >> 1) * z * 2 + 8, (m >> 1) * z * 2 + 8, 1, 1).data; hex = "#" + [q[0], q[1], q[2]].map(v => v.toString(16).padStart(2, "0")).join(""); } catch {}
    for (const [k, w] of [["#1e1e1e", 5], ["#fff", 2.5]]) { g.strokeStyle = k; g.lineWidth = w; g.strokeRect((n >> 1) * z * 2, (m >> 1) * z * 2, z * 2, z * 2); }
    this.ll.replaceChildren(h("i.sw", { style: `background:${hex}` }), hex.toUpperCase()); const w = 122, hh = 114, x = p.x + 22 + w > Stage.W ? p.x - w - 22 : p.x + 22, y = p.y + 22 + hh > Stage.H - 110 ? p.y - hh - 22 : p.y + 22; this.loupe.style.transform = `translate(${x}px,${y}px)`;
  },
  snap(v, axis) { let best = null; for (const w of Scene.layout(Stage.W, Stage.H)) for (const q of axis === "x" ? [w.x, w.x + w.w] : [w.y, w.y + w.h, w.y + 52]) if (Math.abs(q - v) < 6 && (best == null || Math.abs(q - v) < Math.abs(best - v))) best = q; return best; },
  guides(x, y) { this.gx.classList.toggle("on", x != null); this.gy.classList.toggle("on", y != null); if (x != null) this.gx.style.transform = `translateX(${x}px)`; if (y != null) this.gy.style.transform = `translateY(${y}px)`; },

  down(e) {
    if (e.button) return; const p = Stage.pt(e), t = Prefs.target; e.preventDefault(); this.input?.remove(); this.input = null;
    let before = null;
    if (this.phase === "set") {
      const d = e.target.dataset?.d; if (d) return this.resize(e, d); if (inside(p, this.sel)) return this.shift(e); if (t !== "area" && t !== "window") return; before = [this.sel, this.only]; this.phase = "aim"; this.paintBar();
    }
    if (t === "screen") return this.chosen({ x: 0, y: 0, w: Stage.W, h: Stage.H }, null);
    if (t === "window") { const w = Desk.windowAt(p); if (w) this.chosen({ x: w.x, y: w.y, w: w.w, h: w.h }, w.id); else if (before) this.settle(...before); return; }
    let a = { ...p }; const sx = this.snap(p.x, "x"), sy = this.snap(p.y, "y"); if (t === "area") { if (sx != null) a.x = sx; if (sy != null) a.y = sy; } let last = p, r = null;
    this.phase = "drag"; this.offer(null); this.el.dataset.phase = "drag"; this.lastEl.classList.remove("on"); this.box.style.setProperty("--r", "2px"); Bar.b.to({ o: .0, y: Bar.rest.y + 20 }, "quick"); Bar.hintEl.classList.remove("on"); Bar.peek(false);
    drag(e, (q, { e: ev }) => {
      if (this.space) { a.x += q.x - last.x; a.y += q.y - last.y; } last = q; let bx = q.x, by = q.y, gx = null, gy = null;
      if (t === "area" && !ev.metaKey) { gx = this.snap(bx, "x"); gy = this.snap(by, "y"); if (gx != null) bx = gx; if (gy != null) by = gy; }
      let dx = bx - a.x, dy = by - a.y; if (ev.shiftKey && !this.space) { const m = Math.max(Math.abs(dx), Math.abs(dy)); dx = Math.sign(dx || 1) * m; dy = Math.sign(dy || 1) * m; gx = gy = null; }
      r = ev.altKey ? { x: a.x - Math.abs(dx), y: a.y - Math.abs(dy), w: Math.abs(dx) * 2, h: Math.abs(dy) * 2 } : { x: Math.min(a.x, a.x + dx), y: Math.min(a.y, a.y + dy), w: Math.abs(dx), h: Math.abs(dy) };
      r.x = Math.round(clamp(r.x, 0, Stage.W)); r.y = Math.round(clamp(r.y, 0, Stage.H)); r.w = Math.round(Math.min(r.w, Stage.W - r.x)); r.h = Math.round(Math.min(r.h, Stage.H - r.y)); this.guides(gx, gy); this.body.set({ ...r, o: 1 }); if (t === "text") this.light(r);
    }, (q, { moved, cancelled }) => {
      this.guides(); this.loupe.classList.remove("on"); Bar.b.to({ ...Bar.rest, o: 1 }, "settle");
      // Esc, a plain click or a sliver leave things as they were.
      if ((cancelled || !r || r.w < 8 || r.h < 8) && before) { this.words.replaceChildren(); return this.settle(...before); }
      if (cancelled || !r || !moved || r.w < 8 || r.h < 8) { this.words.replaceChildren(); this.phase = "aim"; this.el.dataset.phase = "aim"; this.body.to({ o: 0 }, "quick"); if (t === "scroll" && this.over && !cancelled) return this.chosen(Scene.view(this.over), null); this.hints(); return; }
      this.chosen(r, null);
    });
  },
  /** The chosen area changes: by dragging, by the arrows or because the screen did. */
  put(r, only = null) { this.sel = r; this.only = only; this.body.set({ ...r, o: 1 }); Rec.preview(Prefs.camera && Prefs.mode === "rec" ? r : null); },
  shift(e) { const o = { ...this.sel }, only = this.only; drag(e, (q, { dx, dy, moved, cancelled }) => { if (!moved) return; this.put({ x: Math.round(clamp(o.x + dx, 0, Stage.W - o.w)), y: Math.round(clamp(o.y + dy, 0, Stage.H - o.h)), w: o.w, h: o.h }, cancelled ? only : null); }, () => Bar.clear(this.sel)); },
  resize(e, d) {
    const o = { ...this.sel }, only = this.only, ratio = o.w / o.h;
    drag(e, (q, { dx, dy, e: ev, moved, cancelled }) => {
      if (!moved) return; if (cancelled) return this.put(o, only);
      let { x, y, w, h: hh } = o; if (d.includes("e")) w += dx; if (d.includes("s")) hh += dy; if (d.includes("w")) { w -= dx; x += dx; } if (d.includes("n")) { hh -= dy; y += dy; }
      if (ev.shiftKey && d.length === 2) { hh = w / ratio; if (d.includes("n")) y = o.y + o.h - hh; } if (ev.altKey) { const ex = w - o.w, ey = hh - o.h; w = o.w + ex * 2; hh = o.h + ey * 2; x = o.x - ex; y = o.y - ey; }
      if (w < 20) { w = 20; x = Math.min(x, o.x + o.w - 20); } if (hh < 20) { hh = 20; y = Math.min(y, o.y + o.h - 20); }
      const x2 = Math.min(x + w, Stage.W), y2 = Math.min(y + hh, Stage.H); x = Math.max(0, x); y = Math.max(0, y);
      this.put({ x: Math.round(x), y: Math.round(y), w: Math.round(x2 - x), h: Math.round(y2 - y) });
    }, () => Bar.clear(this.sel));
  },
  light(r) { const hit = this.lines.filter(l => l.x < r.x + r.w && l.x + l.w > r.x && l.y + l.h * .75 > r.y && l.y + l.h * .25 < r.y + r.h); this.found = hit; this.words.replaceChildren(...hit.map(l => h("i", { style: `left:${l.x - 3}px;top:${l.y - 1}px;width:${l.w + 6}px;height:${l.h + 2}px` }))); },

  // ------------------------------------------------------------ what happens next
  chosen(r, only) {
    this.sel = r; this.only = only; const t = Prefs.target; if (t === "area") Prefs.lastArea = r;
    if (t === "text") return this.grab();
    if (Prefs.mode === "pic" && !(Prefs.adjust && t === "area") && t !== "scroll" && !this.typed) return this.go();
    if (t === "scroll") return this.go();
    this.settle(r, only); say(`${Math.round(r.w * 2)} by ${Math.round(r.h * 2)} chosen. Return ${Prefs.mode === "rec" ? "starts recording" : "takes the picture"}.`);
  },
  /** An area is chosen and waits for Return. */
  settle(r, only) {
    this.sel = r; this.only = only; this.phase = "set"; this.el.dataset.phase = "set"; this.typed = false; this.lastEl.classList.remove("on"); this.loupe.classList.remove("on"); this.el.classList.remove("crossed"); this.body.to({ ...r, o: 1 }, "settle"); Bar.avoid = r; this.paintBar(); this.cover(); this.offer();
    if (Prefs.mode === "rec") { Rec.preview(Prefs.camera ? r : null); Bar.peek(true, "watch"); }
  },
  /** One step back from the countdown or from scrolling: the choosing, as it was. */
  back({ r, only, set, rested, left }) { this.open({}); this.rested = rested; this.left = new Set(left); this.cover(); if (set) this.settle(r, only); },
  async go() {
    const r = this.sel || (Prefs.target === "area" && Prefs.lastArea) || { x: 0, y: 0, w: Stage.W, h: Stage.H }, only = this.only, t = Prefs.target, rec = Prefs.mode === "rec", left = this.leaves ? [...this.left] : [], was = { r, only, set: this.phase === "set", rested: this.rested, left }; if (!only && t === "area") Prefs.lastArea = r; this.close(true);
    if (Prefs.timer) { const ok = await Count.run(Prefs.timer, r); if (ok === null) return; if (!ok) { Rec.preview(null); Win.showAll(); return this.back(was); } }
    if (t === "scroll") return Scroller.begin(r, was); if (rec) Rec.begin(r, only, [], left); else { Bar.hide(); Snap.take(r, only); }
  },
  grab() {
    const words = [...(this.found || [])].sort((a, b) => Math.abs(a.y - b.y) < 6 ? a.x - b.x : a.y - b.y); if (!words.length) { this.phase = "aim"; this.body.to({ o: 0 }, "quick"); Toast.show("info", "No words there. Try a larger part."); return; }
    let text = "", y = null; for (const w of words) { text += y == null ? "" : Math.abs(w.y - y) < 6 ? "  " : "\n"; text += w.s; y = w.y; } this.words.classList.add("got"); this.body.to({ o: 0 }, "quick"); Bar.hide(); this.el.classList.add("leaving"); Clip.text(text);
    setTimeout(() => { this.words.classList.remove("got"); this.close(true); Win.showAll(true); const lines = text.split("\n").length; Toast.show("check", h("span", {}, h("b", {}, lines === 1 ? "Copied" : `Copied ${lines} lines`), h("q", {}, text.replace(/\n/g, " ").slice(0, 46) + (text.length > 46 ? "…" : ""))), { ms: 3600 }); }, calm() ? 10 : 420);
  },

  label(v) { const s = this.box.classList, set = this.phase === "set"; s.toggle("at-l", v.x < 13); s.toggle("at-t", v.y < 13); s.toggle("at-r", v.x + v.w > Stage.W - 13); s.toggle("at-b", v.y + v.h > Stage.H - 13); s.toggle("tiny", set && (v.w < 56 || v.h < 56));
    const on = this.on && v.o > .4 && Prefs.target !== "text" && (v.w > 30 || set); this.chip.classList.toggle("on", on); if (!on) return; if (!this.input) this.chip.textContent = `${Math.round(v.w * 2)} × ${Math.round(v.h * 2)}`; const y = v.y > 66 ? v.y - 34 : v.y + v.h < Stage.H - 40 ? v.y + v.h + 10 : v.y + 40; this.chip.style.transform = `translate(${clamp(v.x + (v.y > 66 ? 0 : 10), 8, Stage.W - 130)}px,${y}px)`; },
  type(start, all) {
    this.input?.remove(); const apply = () => {
      const s = inp.value.trim(), size = s.match(/^(\d+)\s*[x×* ]\s*(\d+)$/i), shape = s.match(/^(\d+(?:\.\d+)?)\s*:\s*(\d+(?:\.\d+)?)$/); if (!size && !shape) { const box = inp.closest("div"); box.classList.remove("bad"); void box.offsetWidth; box.classList.add("bad"); inp.setAttribute("aria-invalid", "true"); return say("Type a size like 1280 × 720, or a shape like 16:9"); }
      const c = this.sel || { x: Stage.W / 2, y: Stage.H * .45, w: 0, h: 0 }, mx = c.x + c.w / 2, my = c.y + c.h / 2; let w, hh; if (size) { w = size[1] / 2; hh = size[2] / 2; } else { w = c.w || 640; hh = w * shape[2] / shape[1]; } w = clamp(w || 0, 20, Stage.W); hh = clamp(hh || 0, 20, Stage.H);
      this.input.remove(); this.input = null; this.typed = true; Prefs.target = "area"; this.el.dataset.target = "area"; this.chosen({ x: Math.round(clamp(mx - w / 2, 0, Stage.W - w)), y: Math.round(clamp(my - hh / 2, 0, Stage.H - hh)), w: Math.round(w), h: Math.round(hh) }, null);
    };
    const inp = h("input", { value: start, placeholder: "1280 × 720 or 16:9", "aria-label": "Size", spellcheck: false, onkeydown: e => { if (e.key === "Enter") apply(); else if (e.key === "Escape") { this.input.remove(); this.input = null; } else return; e.preventDefault(); e.stopPropagation(); } });
    this.input = h("div.size-in", { onpointerdown: e => e.stopPropagation() }, inp, h("kbd", {}, "⏎")); this.el.append(this.input); inp.focus(); all ? inp.select() : inp.setSelectionRange(99, 99);
  },
  /** Esc goes back exactly one step. */
  step() { if (this.input) { this.input.remove(); this.input = null; } else if (this.phase === "set") { this.setTarget(Prefs.target); Rec.preview(null); } else this.close(); },
  key(k) {
    if (k.typing) return false; const on = k.e.target.closest?.("button:focus-visible, #cam"), arrow = /^[←→↑↓]$/.test(k.k);
    if (this.phase === "drag") { if (k.k === "Space") this.space = true; return true; }
    if (k.k === "Esc") { this.step(); return true; }
    // Space presses the button the keyboard is on, and arrows stay in the group or on the camera that has them.
    if (on && (k.k === "Space" || (arrow && on.closest(".seg, #cam")))) return false;
    if (k.k === "Space") { this.setTarget(Prefs.target === "window" ? "area" : "window"); return true; }
    if (k.k === "Tab") { this.mode(Prefs.mode === "pic" ? "rec" : "pic"); return true; }
    if (k.k === "Return") { if (Prefs.target === "window" && !this.sel) { if (this.over) this.chosen({ x: this.over.x, y: this.over.y, w: this.over.w, h: this.over.h }, this.over.id); } else if (Prefs.target === "scroll") this.chosen(Scene.view(Scene.layout(Stage.W, Stage.H)[0]), null); else if (this.phase === "set" || Prefs.mode === "pic") this.go(); else this.chosen(Prefs.lastArea && Prefs.target === "area" ? Prefs.lastArea : { x: 0, y: 0, w: Stage.W, h: Stage.H }, null); return true; }
    if (/^\d$/.test(k.k) && !k.m) { this.type(k.k); return true; }
    if (arrow && this.phase === "aim" && Prefs.target === "window") { const l = Scene.layout(Stage.W, Stage.H), w = l[(l.findIndex(q => q.id === this.over?.id) + (k.k === "←" || k.k === "↑" ? l.length - 1 : 1)) % l.length]; this.pickWindow({ x: w.x + w.w - 8, y: w.y + 8 }); say({ browser: "Browser", chat: "Harbor" }[this.over?.id] || "Window"); return true; }
    if (this.phase === "set" && arrow) { const s = { ...this.sel }, n = k.e.shiftKey ? 10 : 1, dx = k.k === "←" ? -n : k.k === "→" ? n : 0, dy = k.k === "↑" ? -n : k.k === "↓" ? n : 0; if (k.e.altKey) { s.w = clamp(s.w + dx, 20, Stage.W - s.x); s.h = clamp(s.h + dy, 20, Stage.H - s.y); } else { s.x = clamp(s.x + dx, 0, Stage.W - s.w); s.y = clamp(s.y + dy, 0, Stage.H - s.h); } this.put(s); Bar.clear(s); return true; }
    if (k.m) return false; if (k.k === "R") { Recents.open({ back: true }); return true; } const id = Object.keys(TARGETS).find(i => TARGETS[i].key === k.k); if (id) { this.setTarget(id); return true; } if (k.k === "D") { this.timerMenu(); return true; } if (k.k === "H") { this.leave(); return true; }
    if (Prefs.mode === "rec") { const o = { M: "mic", U: "sound", C: "camera", K: "keys" }[k.k]; if (o) { this.flip(o); return true; } } return false;
  },
};

/** 3, 2, 1. There is time to open a menu. */
const Count = {
  /** `null` means something else took over, so there is nothing to go back to. */
  cancel() { this.end?.(null); },
  run(n, r) {
    return new Promise(done => {
      const num = h("b", { "aria-hidden": "true" }), ring = h("div.count", { style: `left:${clamp(r.x + r.w / 2, 70, Stage.W - 70)}px;top:${clamp(r.y + r.h / 2, 100, Stage.H - 70)}px` }, h("svg"), num); ring.firstChild.outerHTML = `<svg viewBox="0 0 120 120" aria-hidden="true"><circle cx="60" cy="60" r="54"/><circle class="go" cx="60" cy="60" r="54" pathLength="1" style="animation-duration:${n}s"/></svg>`; $("#root").append(ring); Rec.brackets(r); let left = n, off, timer; const end = this.end = ok => { if (!this.end) return; this.end = null; clearInterval(timer); off(); fade(ring, 1, 0, 120).then(() => ring.remove()); if (!ok) Rec.brackets(null); else if (Prefs.mode === "pic") Rec.brackets(null); if (ok === false) say("Countdown cancelled"); done(ok); };
      const tick = () => { num.textContent = left; if (left) say(left === n ? `Starting in ${n}` : String(left)); num.animate([{ transform: "scale(1.35)", opacity: 0 }, { transform: "none", opacity: 1 }], { duration: calm() ? 1 : 260, easing: "ease-out" }); if (left-- <= 0) end(true); }; tick(); timer = setInterval(tick, 1000);
      // Nothing else starts while it counts.
      off = Keys.push(k => { const s = Prefs.shortcuts, z = k.all.replace("⌃", "⌘"); if (k.k === "Esc" || z === s.stop) { end(false); return true; } if (k.k === "Return") { end(true); return true; } return [s.capture, s.text, s.last].includes(z); });
      const node = h("div.pick.tight", {}, h("span.say", {}, "Get ready"), h("button.btn", { type: "button", onclick: () => end(true) }, "Start Now", h("kbd", {}, "⏎")), h("button.btn.bare", { type: "button", "data-tip": "Cancel", "data-key": "Esc", onclick: () => end(false) }, "Cancel")); Bar.avoid = r; Bar.show("count", node); Bar.hint(); if (Prefs.mode === "rec") Bar.peek(true, "watch"); else Bar.peek(false);
    });
  },
};
