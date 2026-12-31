// The editor. Tools in the toolbar, the picture has the rest.
"use strict";

const TOOLS = {
  select: { icon: "select", label: "Select", key: "V", of: ["select"] }, arrow: { icon: "arrow", label: "Arrow", key: "A", of: ["arrow"] },
  shape: { icon: "rectangle", label: "Shapes", key: "R", of: ["rect", "oval", "line"] }, draw: { icon: "pen", label: "Draw", key: "P", of: ["pen", "marker"] }, text: { icon: "text", label: "Text", key: "T", of: ["text"] }, step: { icon: "counter", label: "Numbers", key: "N", of: ["step"] },
  image: { icon: "image", label: "Add Picture", key: "I", of: ["image"] },
  hide: { icon: "blur", label: "Blur or Hide", key: "B", of: ["blur", "pixel", "redact"] }, focus: { icon: "spotlight", label: "Spotlight or Magnify", key: "S", of: ["spot", "lens"] }, crop: { icon: "crop", label: "Crop", key: "C", of: ["crop"] },
};
const KIND = { rect: ["rectangle", "Rectangle"], oval: ["ellipse", "Ellipse"], line: ["minus", "Line"], pen: ["pen", "Pen"], marker: ["highlighter", "Highlighter"], blur: ["blur", "Blur"], pixel: ["pixelate", "Pixelate"], redact: ["redact", "Black Out"], spot: ["spotlight", "Spotlight"], lens: ["search", "Magnifier"], image: ["image", "Picture"] };
const TOOLKEY = { V: "select", A: "arrow", R: "rect", O: "oval", L: "line", P: "pen", H: "marker", T: "text", N: "step", B: "blur", X: "pixel", S: "spot", G: "lens", C: "crop", I: "image" };
const SAVE_TIP = "Choose the type and size";
const hasColor = t => ["arrow", "line", "rect", "oval", "pen", "marker", "text", "step"].includes(t);

const Find = {
  words(c, t = 0) { const at = c.kind === "pic" ? c.t : c.t0 + t; const l = c.long ? Scene.words({ long: true, w: c.area.w, h: (c.from || 0) + c.area.h, log: c.log, t: at }).map(w => ({ ...w, y: w.y - (c.from || 0) })) : Scene.words({ W: c.W, H: c.H, log: c.log, t: at, only: c.only, left: c.left }).map(w => ({ ...w, x: w.x - c.area.x, y: w.y - c.area.y })); return l.filter(w => w.x + w.w * .6 > 0 && w.y + w.h * .5 > 0 && w.x + w.w * .4 < c.area.w && w.y + w.h * .5 < c.area.h); },
};

const Editor = {
  /** Someone only had a look. Esc closes that, and work takes ⌘W, because Esc is easily pressed once too often. */
  get untouched() { const c = this.c; return !c.busy && !c.next.length && JSON.stringify(c.edit) === this.opened; },
  style: { arrow: { color: 0, size: 1 }, line: { color: 0, size: 1 }, rect: { color: 0, size: 1 }, oval: { color: 0, size: 1 }, pen: { color: 0, size: 1 }, marker: { color: 2, size: 1 }, text: { color: 0, size: 1, fill: true }, step: { color: 0, size: 1 } },
  member: { shape: "rect", draw: "pen", hide: "blur", focus: "spot" },

  open(c, from) {
    this.typing?.(); this.forget(); this.camSel = false; this.capsel = null; c.busy = null; this.stop(); const again = this.win; this.c = c; this.opened = JSON.stringify(c.edit); this.t = c.kind === "rec" ? c.edit.trim[0] : 0; this.sel = null; this.part = null; this.zsel = null; this.scan = null; this.hits = null; this.q = ""; if (c.kind === "pic" && this.tab === "sound") this.tab = "look"; this.tz = 1; this.pan = 0;
    this.stage = h("div.stage", { role: "application", tabIndex: 0, "aria-label": c.kind === "rec" ? "Recording. Tab goes through the marks, arrows move them." : "Picture. Tab goes through the marks, arrows move them." }, this.cv = h("canvas.ed-canvas"), this.over = h("div.over"), this.pill = h("div.optpill.glass")); this.dock = h("div.tbg.tools", { role: "toolbar", "aria-label": "Tools" }); this.lineEl = h("div.timeline"); this.insp = h("aside.insp", { "aria-label": "Inspector" });
    const side = { side: "below" }; const bar = h("div.tb.ed-bar", {}, h("div.win-title.ed-lead", {}, this.nameEl = h("input", { value: c.name, spellcheck: false, "aria-label": "Name", "data-side": "below", onfocus: e => setTimeout(() => e.target.select()), onkeydown: e => { if (e.key === "Enter" || e.key === "Escape") { if (e.key === "Escape") e.target.value = c.name; e.preventDefault(); e.stopPropagation(); e.target.blur(); } }, onblur: e => { e.target.value = c.name = e.target.value.trim() || c.name; e.target.scrollLeft = 0; this.win?.el.setAttribute("aria-label", c.name); Recents.refresh(); this.draw(); } }), this.dimEl = h("small")), this.dock, h("div.ed-trail", {},
      this.histEl = h("div.tbg.quiet", {}, this.undoB = iconBtn("undo", "Undo", () => this.undo(), { key: "⌘Z", ...side }), this.redoB = iconBtn("redo", "Redo", () => this.redo(), { key: "⇧⌘Z", ...side })),
      h("div.tbg", {}, this.inspB = iconBtn("inspector", "Inspector", () => this.inspector(!Prefs.inspector), { key: "⌥⌘I", ...side }), this.shareB = iconBtn("share", "Share", e => Act.share(c, e.currentTarget), side)),
      this.saveB = h("button.btn.tb-prom.save", { type: "button", "data-tip": SAVE_TIP, "data-key": "⇧⌘S", "data-side": "below", onclick: e => this.busySave && this.busyB === e.currentTarget ? this.stopSaving() : this.exportPop(e.currentTarget) }, "Save…"),
      this.copyB = h("button.btn.ink.tb-prom", { type: "button", "data-tip": "Copy the finished " + (c.kind === "rec" ? "recording" : "picture"), "data-key": "⌘C", "data-side": "below", onclick: () => this.copy() }, "Copy")));
    this.shareB.setAttribute("aria-haspopup", "dialog"); this.saveB.setAttribute("aria-haspopup", "dialog");
    const body = h("div.ed", {}, h("div.ed-main", {}, h("div.ed-mid", {}, this.stage, this.insp), c.kind === "rec" ? this.lineEl : null));
    const W = Math.min(1280, Stage.W - 56), H = Math.min(Stage.H - 62, c.kind === "rec" ? 920 : 860); if (again) { again.el.querySelector(".ed-bar").replaceWith(bar); again.el.querySelector(".ed").replaceWith(body); this.win = again; Win.front(again); } else { this.win = Win.make({ id: "editor", w: W, h: H, y: 42, min: [984, 460], title: c.name, cls: "editor", body, bar, onclose: () => { this.stop(); this.leave(); Shelf.refresh(this.c); Recents.refresh(); this.win = null; } }); Win.enter(this.win, from);
      // As on a Mac, a click does not give a button the keyboard, so Space, Return and the arrows stay with the picture.
      this.win.el.addEventListener("mousedown", e => { const b = e.target.closest("button"); if (!b) return; e.preventDefault(); const f = document.activeElement; if (this.typingMark && b.closest(".optpill")) return; if (f && f !== b && f !== document.body) f.blur(); }); }
    this.win.el.setAttribute("aria-label", c.name);
    this.ro?.disconnect(); this.ro = new ResizeObserver(() => { this.draw(); this.timeline?.(); }); this.ro.observe(this.stage); this.stage.addEventListener("pointerdown", e => this.down(e)); this.stage.addEventListener("pointermove", e => this.hover(e)); this.stage.addEventListener("wheel", e => { if (!this.maxPan) return; e.preventDefault(); this.pan = clamp((this.pan || 0) + e.deltaY, 0, this.maxPan); this.draw(); }, { passive: false }); this.stage.addEventListener("dblclick", e => { if (this.flat || e.target.closest(".optpill,.textbox,.scanbox")) return; const p = this.toArea(Stage.pt(e)), m = this.hit(p); if (m?.type !== "text") return; if (this.typingMark !== m) this.type(m, null, p); setTimeout(() => { const ta = $(".textbox", this.stage); if (!ta) return; const v = ta.value, i = ta.selectionStart; ta.setSelectionRange(i - v.slice(0, i).match(/\S*$/)[0].length, i + v.slice(i).match(/^\S*/)[0].length); }); });
    // The handles must not take the keyboard away from the text.
    this.stage.addEventListener("mousedown", e => { if (this.typingMark && e.target.dataset?.d) e.preventDefault(); });
    this.stage.addEventListener("contextmenu", e => { if (e.target.closest(".textbox")) return; e.preventDefault(); if (this.flat || e.target.closest(".optpill")) return; const mouse = e.button === 2, m = mouse ? this.hit(this.toArea(Stage.pt(e))) : this.mark; if (!m) return; this.select(m); const r = !mouse && this.place(bounds(m)), b = !mouse && Stage.box(this.stage), p = mouse ? Stage.pt(e) : { x: b.x + r.x + r.w / 2, y: b.y + r.y + r.h / 2 }; Pop.open(p, this.markMenu(m), { align: "start", gap: 2 }); if (!mouse) $(".menu-item:not(:disabled)", Pop.cur.el)?.focus(); });
    { const k = Shelf.of(c); if (k) setTimeout(() => Shelf.drop(k, "in"), 30); setTimeout(() => Shelf.tuck(), 40); } this.setTool("select", true); this.inspector(Prefs.inspector); this.draw(); MenuBar.sync(); if (c.kind === "rec") { this.timeline(); if (!calm()) setTimeout(() => this.win && this.c === c && !this.playing && this.t === c.edit.trim[0] && this.play(), 700); }
  },
  leave() { this.typing?.(); this.forget(); Pop.close(); },
  get e() { return this.c.edit; },

  // ------------------------------------------------------------ geometry
  get whole() { return this.tool === "crop"; },
  get flat() { return this.whole || !!this.zsel; },
  withView(fn) { const e = this.e; if (this.whole) { const k = e.crop, b = e.bg, cm = e.cam; e.crop = { x: 0, y: 0, w: this.c.area.w, h: this.c.area.h }; e.bg = null; e.cam = null; try { return fn(); } finally { e.crop = k; e.bg = b; e.cam = cm; } } if (this.zsel) { const z = e.zooms; e.zooms = []; try { return fn(); } finally { e.zooms = z; } } return fn(); },
  fit() { const b = { w: this.stage.clientWidth, h: this.stage.clientHeight }, top = 58, f = this.withView(() => frameOf(this.e)), k = Math.min((b.w - 56) / f.w, (b.h - top - 24) / f.h, this.c.long ? 1 : 1.5); let kk = k; if (this.c.long) kk = Math.min((b.w - 56) / f.w, Math.max(k, .5), 1); this.k = kk; this.f = f; this.ox = Math.round((b.w - f.w * kk) / 2); const free = b.h - top - f.h * kk; this.oy = Math.round(free > 23 ? top + Math.max(0, free / 2 - 12) : top - clamp(this.pan || 0, 0, Math.max(0, 24 - free))); this.maxPan = Math.max(0, Math.round(24 - free)); this.v = this.withView(() => viewAt(this.c, this.t)); this.z = (this.whole ? this.c.area.w : this.e.crop.w) / this.v.w; },
  toStage(x, y) { return { x: this.ox + (this.f.x + (x - this.v.x) * this.z) * this.k, y: this.oy + (this.f.y + (y - this.v.y) * this.z) * this.k }; },
  toArea(p) { const b = Stage.box(this.stage); return { x: ((p.x - b.x - this.ox) / this.k - this.f.x) / this.z + this.v.x, y: ((p.y - b.y - this.oy) / this.k - this.f.y) / this.z + this.v.y }; },
  place(r) { const p = this.toStage(r.x, r.y), s = this.k * this.z; return { x: p.x, y: p.y, w: r.w * s, h: r.h * s }; },

  // ------------------------------------------------------------ painting
  draw() { if (this.want) return; this.want = true; requestAnimationFrame(() => { this.want = false; if (this.win) this.render(); }); },
  render() {
    if (!this.stage.clientWidth) return; this.fit(); const c = this.c, px = this.k * Stage.dpr, w = Math.round(this.f.w * px), hh = Math.round(this.f.h * px); if (this.cv.width !== w || this.cv.height !== hh) { this.cv.width = w; this.cv.height = hh; } const s = this.cv.style; s.width = this.f.w * this.k + "px"; s.height = this.f.h * this.k + "px"; s.left = this.ox + "px"; s.top = this.oy + "px"; const g = this.cv.getContext("2d"); g.setTransform(1, 0, 0, 1, 0, 0); g.clearRect(0, 0, w, hh); g.setTransform(px, 0, 0, px, 0, 0); this.withView(() => paint(g, c, this.t, px, { skip: this.typingMark })); this.cv.classList.toggle("bare", !this.e.bg);
    this.handles(); this.placeText?.(); this.inspB.setAttribute("aria-pressed", String(!!Prefs.inspector)); const n = this.nameEl; if (n.scrollWidth > n.clientWidth + 1) n.dataset.tip = c.name; else delete n.dataset.tip; this.dimEl.textContent = `${dims(c, 1)}${c.kind === "rec" ? `, ${stamp(Time.total(c))}` : ""}`; this.undoB.disabled = !c.past.length; this.redoB.disabled = !c.next.length; this.histEl.classList.toggle("quiet", !c.past.length && !c.next.length);
  },
  handles() {
    const o = this.over, at = [...o.children].indexOf(document.activeElement); this.paintHandles(); if (at >= 0) o.children[at]?.focus({ preventScroll: true });
  },
  paintHandles() {
    const o = this.over, m = this.mark; o.replaceChildren(); if (this.playing) return; const H = (x, y, d, cls = "") => h(`i.hd${cls}`, { "data-d": d, style: `left:${x}px;top:${y}px` });
    if (this.whole || this.zsel) { const r = this.place(this.whole ? this.e.crop : this.zsel), box = h(`div.croprect${this.zsel ? ".zoom" : ""}`, { style: `left:${r.x}px;top:${r.y}px;width:${r.w}px;height:${r.h}px` }, h("i.th.v1"), h("i.th.v2"), h("i.th.h1"), h("i.th.h2"), ["nw", "n", "ne", "e", "se", "s", "sw", "w"].filter(d => !this.zsel || d.length === 2).map(d => h(`i.grab.${d}`, { "data-d": d }))); const lim = { l: this.ox, t: this.oy, w: this.f.w * this.k, h: this.f.h * this.k }; o.append(h("div.cropclip", { style: `left:${lim.l}px;top:${lim.t}px;width:${lim.w}px;height:${lim.h}px` }, h("i", { style: `left:${r.x - lim.l}px;top:${r.y - lim.t}px;width:${r.w}px;height:${r.h}px` })), box); return; }
    for (const b of this.scan?.found || []) if (!b.t || Math.abs(b.t - this.t) < 1e9) { const r = this.place(b); const what = `Cover ${({ email: "Email", phone: "Phone Number", card: "Card Number", address: "Address" })[b.tag]}`; o.append(h(`button.scanbox${b.on ? ".on" : ""}`, { type: "button", role: "checkbox", "aria-checked": String(b.on), "aria-label": what, "data-tip": what, style: `left:${r.x}px;top:${r.y}px;width:${r.w}px;height:${r.h}px`, onpointerdown: e => e.stopPropagation(), onclick: () => { b.on = !b.on; this.draw(); this.paintPanel(); } })); } if (this.scan?.busy) { o.append(h("div.sweep", { style: `left:${this.ox}px;top:${this.oy}px;width:${this.f.w * this.k}px;height:${this.f.h * this.k}px` }, h("i"))); }
    for (const w of this.hits || []) { const r = this.place(w); o.append(h("i.hitbox", { style: `left:${r.x - 2}px;top:${r.y}px;width:${r.w + 4}px;height:${r.h}px` })); }
    const cam = this.camSel && this.camBox(); if (cam) { const r = this.place(cam); o.append(h("div.selbox", { style: `left:${r.x - 4}px;top:${r.y - 4}px;width:${r.w + 8}px;height:${r.h + 8}px` })); }
    if (!m) return; const q = followed(this.c, m, this.t), live = !!this.typingMark;
    if (m.type === "text") {
      const b = live ? this.typedBox() : textBox(q), r = this.place({ ...b, x: q.x, y: q.y }), l = r.x - 4, t = r.y - 4, w = r.w + 8, hh = r.h + 8; o.append(h(`div.selbox${live ? ".live" : ""}`, { "data-d": live ? "move" : null, style: `left:${l}px;top:${t}px;width:${w}px;height:${hh}px` }));
      for (const [d, x, y] of [["w", 0, .5], ["e", 1, .5], ["nw", 0, 0], ["ne", 1, 0], ["se", 1, 1], ["sw", 0, 1]]) o.append(H(l + x * w, t + y * hh, d, d.length === 1 ? ".side" : "")); return;
    }
    if (isLine(q)) { const b = bendAt(q), mid = this.toStage(...Object.values(curve(q, .5))), a = this.toStage(q.x1, q.y1), z = this.toStage(q.x2, q.y2); o.append(H(a.x, a.y, "1"), H(mid.x, mid.y, "bend", ".soft"), H(z.x, z.y, "2")); return; }
    const r = this.place(bounds(q)); o.append(h("div.selbox", { style: `left:${r.x - 4}px;top:${r.y - 4}px;width:${r.w + 8}px;height:${r.h + 8}px` })); if (isBox(q)) for (const [d, x, y] of [["nw", 0, 0], ["ne", 1, 0], ["se", 1, 1], ["sw", 0, 1]]) o.append(H(r.x - 4 + x * (r.w + 8), r.y - 4 + y * (r.h + 8), d));
  },

  // ------------------------------------------------------------ tools
  get mark() { return this.sel && this.e.marks.find(m => m.id === this.sel); },
  group: t => Object.keys(TOOLS).find(g => TOOLS[g].of.includes(t)),
  /** Another capture, or any file, placed on this one. */
  addPicture(at) { const list = Caps.shown.filter(c => c !== this.c && !c.long).slice(0, 6), put = c => { Pop.close(); const f = frameOf(c.edit), k = this.e.crop, w = k.w * .34, m = { id: uid(), type: "image", cap: c.id, x: k.x + k.w * .6, y: k.y + k.h * .08, w, h: w * f.h / f.w }; if (this.c.kind === "rec") Object.assign(m, { a: this.t, b: Math.min(this.c.dur, this.t + 3000), born: this.t }); this.stop(); this.setTool("select"); Edits.mark(this.c); this.e.marks.push(m); this.select(m); this.timeline?.(); this.stage.focus({ preventScroll: true }); }; const grid = list.length ? h("div.addpic-g", { role: "group", "aria-label": "Recent Captures" }, list.map(c => h("button", { type: "button", "aria-label": c.name, "data-tip": c.name, onclick: () => put(c) }, thumb(c, 82, 54)))) : null; if (grid) rove(grid, () => $$("button", grid), () => {}); Pop.open(at, h("div.addpic", {}, grid && h("div.menu-title", {}, "Recent Captures"), grid, h("button.menu-item", { type: "button", onclick: () => { if (list[0]) return put(list[0]); Pop.close(); Toast.show("folder", "Finder would open here"); } }, h("span.grow", {}, "Choose File…"))), { gap: 10 }); },
  setTool(t, first) { if (t === "image") return this.addPicture($("[data-key=I]", this.dock)); if (TOOLS[t] && !TOOLS[t].of.includes(t)) t = this.member[t]; const was = this.tool, had = this.zsel || this.part; this.typing?.(); this.tool = t; this.zsel = this.part = null; this.camSel = false; this.stage.style.cursor = ""; const g = this.group(t); if (this.member[g]) this.member[g] = t; if (t !== "select" && t !== this.mark?.type) this.sel = null; if (t === "crop" && was !== "crop") { this.stop(); this.cropWas = { edit: JSON.stringify(this.e), past: this.c.past.slice(), next: this.c.next }; } this.stage.dataset.tool = t === "select" ? "select" : "draw"; this.paintDock(); this.paintPill(); if (!first) { this.draw(); if (was === "crop" || t === "crop") this.timeline?.(); else if (had) this.lanes?.(); } },
  /** Leaving crop with Esc: the frame goes back, and so does the history if cropping was all that happened. */
  cancelCrop() { const w = this.cropWas, c = this.c, was = JSON.parse(w.edit), only = JSON.stringify({ ...c.edit, crop: was.crop, ratio: was.ratio }) === w.edit; if (only) { c.edit.crop = was.crop; c.edit.ratio = was.ratio; c.past = w.past; c.next = w.next; } else if (JSON.stringify([c.edit.crop, c.edit.ratio]) !== JSON.stringify([was.crop, was.ratio])) { Edits.mark(c); c.edit.crop = was.crop; c.edit.ratio = was.ratio; } this.setTool("select"); },
  paintDock() { const g = this.group(this.tool); keep(this.dock, () => this.dock.replaceChildren(...Object.entries(TOOLS).flatMap(([id, t]) => { const ic = this.member[id] ? KIND[this.member[id]][0] : t.icon; const b = iconBtn(ic, t.label, () => this.setTool(id === g && id !== "select" ? "select" : id), { key: t.key, on: id === g, size: 18, side: "below" }); if (id === "image") b.setAttribute("aria-haspopup", "dialog"); return ["arrow", "hide", "crop"].includes(id) ? [h("hr"), b] : [b]; }))); },
  select(m) { this.sel = m?.id || null; this.camSel = false; if (m) this.zsel = this.part = null; this.paintPill(); this.draw(); this.lanes?.(); },
  paintPill() {
    const m = this.mark, t = m?.type || (this.tool !== "select" ? this.tool : null), p = this.pill; if (!t) { p.classList.remove("on"); return; } const kids = []; const S = this.style[t], cur = m || S;
    const set = (k, v) => { const sized = k === "size" && t === "text"; if (m && (m[k] !== v || sized && m.s)) { if (!this.typingMark) Edits.mark(this.c); if (sized) { if (m.wide) m.wide *= SIZES.text[v] / textSize(m); delete m.s; } m[k] = v; } if (sized) delete S.s; if (S) S[k] = k === "color" && typeof v === "string" ? COLORS.indexOf(v) : v; this.paintPill(); this.draw(); this.lanes?.(); };
    const named = (el, name) => { el.setAttribute("aria-label", name); return el; };
    /** A row of dots where one is chosen: radios, with arrows inside. */
    const dots = (cls, name, list) => { const el = h(`div.${cls}`, { role: "radiogroup", "aria-label": name }, list.map(([label, on, props, key, ...inner]) => h(`button.${props.cls}${on ? ".on" : ""}`, { type: "button", role: "radio", "aria-checked": String(on), "data-id": label, "data-tip": label, "data-key": key, "aria-label": label, style: props.style, onclick: props.onclick }, inner))); rove(el, () => $$("button", el), b => b.click()); return el; };
    const lit = (label, on, onclick, tip) => h(`button.btn${on ? ".lit" : ""}`, { type: "button", "aria-pressed": String(!!on), "data-tip": tip, onclick }, label);
    if (t === "crop") {
      const area = this.c.area, shape = r => { Edits.mark(this.c); let w = area.w, hh = area.h; if (r) { if (w / hh > r) w = hh * r; else hh = w / r; } this.e.crop = { x: (area.w - w) / 2, y: (area.h - hh) / 2, w, h: hh }; this.e.ratio = r; this.draw(); this.paintPill(); };
      const reset = button("Reset", { onclick: () => shape(0) }); reset.disabled = this.uncropped();
      kids.push(named(segmented([[0, "Free"], [1, "1:1"], [4 / 3, "4:3"], [16 / 9, "16:9"], [9 / 16, "9:16"]], this.e.ratio || 0, shape, { small: true }), "Shape"), reset, h("button.btn.ink", { type: "button", onclick: () => this.setTool("select") }, "Done"));
    }
    else {
      const g = this.group(t), of = TOOLS[g].of.filter(k => !m || !isLine(m) && k !== "line");
      if (of.length > 1) kids.push(named(segmented(of.map(k => [k, null, KIND[k][0], KIND[k][1]]), t, v => { this.member[g] = v; if (!m) return this.setTool(v); if (this.group(this.tool) === g) { this.tool = v; this.paintDock(); } set("type", v); }, { small: true }), "Kind"));
      if (hasColor(t)) { const now = m ? m.color : COLORS[S.color]; kids.push(dots("colors", "Color", COLORS.map((k, i) => [COLOR_NAMES[i], k === now, { cls: "color", style: `--c:${k}`, onclick: () => set("color", m ? k : i) }, String(i + 1)]))); kids.push(dots("sizes", "Size", [0, 1, 2].map(i => [["Small", "Medium", "Large"][i], cur.size === i && !cur.s, { cls: "size", onclick: () => set("size", i) }, null, h("i", { style: `--s:${[5, 8, 12][i]}px` })]))); }
      if (["rect", "oval", "text"].includes(t)) kids.push(lit(t === "text" ? "Label" : "Fill", cur.fill, () => set("fill", !cur.fill)));
      if (m && this.c.kind === "rec") kids.push(lit("Follow Page", m.follow, () => set("follow", !m.follow), "Moves along when the page scrolls"));
      if (m) kids.push(h("hr"), iconBtn("duplicate", "Duplicate", () => this.duplicate(), { key: "⌘D", size: 15 }), iconBtn("trash", "Delete", () => this.removeMark(), { key: "⌫", size: 15 })); else if (!hasColor(t)) kids.push(h("span.tipline", {}, { blur: "Drag over what nobody should read", pixel: "Drag over what nobody should read", redact: "Drag over it. Gone for good in the copy.", spot: "Drag over what matters", lens: "Drag to magnify" }[t]));
    }
    const fresh = !p.classList.contains("on") || p.dataset.t !== t; keep(p, () => p.replaceChildren(...kids)); p.classList.add("on"); if (fresh && !calm()) p.animate([{ opacity: .2, transform: "translate(-50%, -6px)" }, { opacity: 1, transform: "translate(-50%, 0)" }], { duration: 180, easing: "ease-out" }); p.dataset.t = t;
  },
  uncropped() { const k = this.e.crop, a = this.c.area; return !this.e.ratio && !k.x && !k.y && k.w === a.w && k.h === a.h; },
  order(to) { const m = this.mark; if (!m) return; this.typing?.(); const l = this.e.marks, x = l.findIndex(q => q.id === m.id); if (x === (to ? l.length - 1 : 0)) return; Edits.mark(this.c); l.splice(to ? l.length : 0, 0, l.splice(x, 1)[0]); this.draw(); this.lanes?.(); },
  markMenu(m) { const M = this.e.marks, i = M.indexOf(m); return menu([...(m.type === "text" ? [{ label: "Edit Text", key: "⏎", go: () => this.type(m) }, "-"] : []), { label: "Duplicate", key: "⌘D", go: () => this.duplicate() }, { label: "Bring to Front", key: "⌘]", off: i === M.length - 1, go: () => this.order(true) }, { label: "Send to Back", key: "⌘[", off: !i, go: () => this.order(false) }, "-", { label: "Delete", key: "⌫", go: () => this.removeMark() }]); },
  duplicate() { this.typing?.(); const m = this.mark; if (!m) return; Edits.mark(this.c); const q = { ...clone(m), id: uid() }; shift(q, 16, 16); if (q.type === "step") q.n = this.steps + 1; this.e.marks.push(q); this.select(q); },
  removeMark() { this.typing?.(); const m = this.mark; if (!m) return; Edits.mark(this.c); this.e.marks = this.e.marks.filter(q => q !== m); if (m.type === "step") this.e.marks.filter(q => q.type === "step").sort((a, b) => a.n - b.n).forEach((q, i) => q.n = i + 1); this.select(null); this.timeline?.(); say("Deleted"); },
  get steps() { return this.e.marks.filter(m => m.type === "step").length; },
  visible(m) { return this.c.kind === "pic" || this.t >= m.a && this.t <= m.b; },
  hit(p) { return [...this.e.marks].reverse().find(m => this.visible(m) && touches(followed(this.c, m, this.t), p, 6 / this.k)); },
  hover(e) { if (e.buttons || this.flat) return; const p = this.toArea(Stage.pt(e)), sel = this.tool === "select", m = this.hit(p); this.stage.style.cursor = e.target.closest(".optpill,.textbox,.scanbox,.hd,.selbox") ? "" : m?.type === "text" && (m.id === this.sel || this.tool === "text") ? "text" : m && (sel || m.id === this.sel) || sel && this.camHit(p) ? "grab" : sel && this.maxPan ? "grab" : ""; },
  camHit(p) { const q = this.e.cam?.on && !within(this.c.unseen, this.t) && this.c.kind === "rec" && !this.flat && faceBox(this.e.cam, { x: 0, y: 0, w: this.e.crop.w, h: this.e.crop.h }); return q && inside({ x: (p.x - this.v.x) * this.z, y: (p.y - this.v.y) * this.z }, q) && q; },
  /** The camera's face, in the picture's own measure. */
  camBox() { const q = this.e.cam?.on && !within(this.c.unseen, this.t) && this.c.kind === "rec" && !this.flat && faceBox(this.e.cam, { x: 0, y: 0, w: this.e.crop.w, h: this.e.crop.h }); return q && { x: q.x / this.z + this.v.x, y: q.y / this.z + this.v.y, w: q.w / this.z, h: q.h / this.z }; },
  moveCam(x, y) { const q = this.camBox(), K = this.e.crop; if (!q) return; const w = q.w * this.z, hh = q.h * this.z; this.e.cam.x = clamp(x / Math.max(1, K.w - w), 0, 1); this.e.cam.y = clamp(y / Math.max(1, K.h - hh), 0, 1); },
  /** A drag that changes something is one step of history. Esc takes the step back out, with what was there before. */
  step() {
    const c = this.c; let was = null;
    return { save: () => { if (was) return; was = { past: c.past.slice(), next: c.next }; Edits.mark(c); }, cancel: () => { if (!was) return; const z = c.edit.zooms.indexOf(this.zsel); c.edit = c.past.pop(); c.past = was.past; c.next = was.next; if (z >= 0) this.zsel = c.edit.zooms[z]; was = null; } };
  },
  /** Follow a drag on the picture, with the hand closed while it is a move. */
  pull(e, hand, onmove, onend) { if (hand) this.stage.dataset.held = ""; drag(e, (q, o) => { if (!o.cancelled) onmove(q, o); }, (q, o) => { delete this.stage.dataset.held; onend?.(q, o); this.paintPill(); this.draw(); this.lanes?.(); }); },

  down(e) {
    if (e.button || e.target.closest(".optpill,.textbox,.scanbox")) return; if (this.typing) { if (e.target.dataset?.d) return this.dragHandle(e, e.target.dataset.d); this.typing(); if (!this.hit(this.toArea(Stage.pt(e)))) return; } e.preventDefault(); document.activeElement?.blur?.(); const c = this.c, p = this.toArea(Stage.pt(e)), d = e.target.dataset?.d; Pop.close(); if (this.playing) this.stop(); this.camSel = false;
    if (this.flat) return this.dragCrop(e, d); if (d && this.mark) return this.dragHandle(e, d);
    const m = this.hit(p), t = this.tool, H = this.step(), redo = c.next;
    if (t === "text" && m?.type === "text" && m.id !== this.sel) return this.type(m, null, p); const chosen = m && m.id === this.sel;
    if (t === "select" || (m && (m.id === this.sel || t === "step" && m.type === "step"))) {
      if (m) { this.select(m); let mk = null; const o = clone(m); this.pull(e, true, (q, { e: ev, moved }) => { if (!moved) return; if (!mk) { H.save(); mk = this.mark; if (ev.altKey) { mk = { ...clone(mk), id: uid() }; if (mk.type === "step") mk.n = this.steps + 1; this.e.marks.push(mk); this.sel = mk.id; } } const n = this.toArea(q), z = clone(o); let dx = n.x - p.x, dy = n.y - p.y; if (ev.shiftKey) Math.abs(dx) > Math.abs(dy) ? dy = 0 : dx = 0; shift(z, dx, dy); if (mk.type === "step") z.n = mk.n; Object.assign(mk, z, { id: mk.id }); this.draw(); }, (q, { moved, cancelled }) => { if (cancelled) { H.cancel(); this.sel = m.id; } else if (!moved && chosen && m.type === "text") this.type(this.mark, null, p); }); return; }
      const cam = this.camHit(p); if (cam) { const o = { ...cam }; if (Prefs.inspector) this.openPanel("camera"); this.pull(e, true, (q, { dx, dy, moved }) => { if (!moved) return; H.save(); this.moveCam(o.x + dx / this.k, o.y + dy / this.k); this.draw(); }, (q, { cancelled }) => { if (cancelled) { H.cancel(); this.paintPanel(); } }); return; }
      this.select(null); if (this.maxPan) { const o = this.pan || 0; this.pull(e, true, (q, { dy }) => { this.pan = clamp(o - dy, 0, this.maxPan); this.draw(); }, (q, { cancelled }) => { if (cancelled) this.pan = o; }); } return;
    }
    const S = this.style[t] || {}, now = c.kind === "rec" ? { a: this.t, b: Math.min(c.dur, this.t + 3000), born: this.t } : {}, n = { id: uid(), type: t, color: S.color != null ? COLORS[S.color] : null, size: S.size, fill: S.fill, ...(S.s && { s: S.s }), ...now }; if (n.b - n.a < 800) n.a = Math.max(0, n.b - 800);
    if (t === "step") { H.save(); Object.assign(n, { x: p.x, y: p.y, n: this.steps + 1 }); this.e.marks.push(n); this.select(n); this.pull(e, false, (q, { moved }) => { if (!moved) return; const a = this.toArea(q); n.x = a.x; n.y = a.y; this.draw(); }, (q, { cancelled }) => { if (cancelled) { H.cancel(); this.sel = null; } }); return; }
    if (t === "text") { H.save(); Object.assign(n, { x: Math.max(4, Math.min(p.x - 6, this.e.crop.x + this.e.crop.w - textSize(n) * 5)), y: p.y - textSize(n) * .8, text: "" }); this.e.marks.push(n); this.select(n); this.type(n, redo); return; }
    const isPts = t === "pen" || t === "marker", before = this.sel; let made = false; this.pull(e, false, (q, { e: ev, moved }) => {
      if (!moved) return; const a = this.toArea(q); if (!made) { made = true; H.save(); if (isPts) n.pts = [[p.x, p.y]]; else if (isLine(n)) Object.assign(n, { x1: p.x, y1: p.y, x2: a.x, y2: a.y, bend: 0 }); else Object.assign(n, { x: p.x, y: p.y, w: 0, h: 0 }); this.e.marks.push(n); this.sel = null; }
      if (isPts) { if (ev.shiftKey) n.pts = [n.pts[0], [a.x, Math.abs(a.y - p.y) < Math.abs(a.x - p.x) ? p.y : a.y]]; else n.pts.push([a.x, a.y]); } else if (isLine(n)) { n.x2 = a.x; n.y2 = a.y; if (ev.shiftKey) { const L = Math.hypot(a.x - p.x, a.y - p.y), r = Math.round(Math.atan2(a.y - p.y, a.x - p.x) / (Math.PI / 4)) * Math.PI / 4; n.x2 = p.x + Math.cos(r) * L; n.y2 = p.y + Math.sin(r) * L; } } else { n.w = a.x - p.x; n.h = a.y - p.y; if (ev.shiftKey || t === "lens") { const L = Math.max(Math.abs(n.w), Math.abs(n.h)); n.w = L * Math.sign(n.w || 1); n.h = L * Math.sign(n.h || 1); } } this.draw();
    }, (q, { cancelled }) => { if (!made) { if (m) this.select(m); return; } if (cancelled) { H.cancel(); this.sel = before; return; } if (!isPts && !isLine(n)) Object.assign(n, bounds(n)); this.select(isPts ? null : n); this.timeline?.(); Tips.covered(this.c); });
  },
  dragHandle(e, d) { if (this.mark.type === "text") return this.dragText(e, d); let m = this.mark, o = clone(m), H = this.step(), on = false; this.pull(e, d === "1" || d === "2" || d === "bend", (q, { e: ev, moved }) => { if (!moved) return; if (!on) { on = true; H.save(); } const a = this.toArea(q); if (isLine(m)) { if (d === "bend") { const b = bendAt(m); let v = ((a.x - b.mx) * b.nx + (a.y - b.my) * b.ny); m.bend = Math.abs(v) < 5 ? 0 : v; } else { m["x" + d] = a.x; m["y" + d] = a.y; } } else { let x1 = o.x, y1 = o.y, x2 = o.x + o.w, y2 = o.y + o.h; d.includes("w") ? x1 = a.x : x2 = a.x; d.includes("n") ? y1 = a.y : y2 = a.y; if (m.type === "image") { const hh = Math.abs(x2 - x1) * o.h / o.w; d.includes("n") ? y1 = y2 - hh : y2 = y1 + hh; } else if (ev.shiftKey || m.type === "lens") { const L = Math.max(Math.abs(x2 - x1), Math.abs(y2 - y1)); d.includes("w") ? x1 = x2 - L : x2 = x1 + L; d.includes("n") ? y1 = y2 - L : y2 = y1 + L; } Object.assign(m, { x: Math.min(x1, x2), y: Math.min(y1, y2), w: Math.abs(x2 - x1), h: Math.abs(y2 - y1) }); } this.draw(); }, (q, { cancelled }) => { if (cancelled) H.cancel(); }); },
  dragCrop(e, d) {
    const A = this.c.area, r = this.whole ? this.e.crop : this.zsel, o = { ...r }, p = this.toArea(Stage.pt(e)), ratio = this.zsel ? this.e.crop.w / this.e.crop.h : this.e.ratio, body = inside(p, o); if (!d && !body) { if (this.zsel) { this.zsel = null; this.lanes(); this.draw(); this.actions?.(); } return; } const H = this.step(); let on = false;
    this.pull(e, !d, (q, { e: ev, moved }) => { if (!moved) return; if (!on) { on = true; H.save(); } const t = this.whole ? this.e.crop : this.zsel, a = this.toArea(q), dx = a.x - p.x, dy = a.y - p.y; if (!d) { t.x = clamp(o.x + dx, 0, A.w - o.w); t.y = clamp(o.y + dy, 0, A.h - o.h); return this.draw(); } let x1 = o.x, y1 = o.y, x2 = o.x + o.w, y2 = o.y + o.h; if (d.includes("w")) x1 = clamp(x1 + dx, 0, x2 - 24); if (d.includes("e")) x2 = clamp(x2 + dx, x1 + 24, A.w); if (d.includes("n")) y1 = clamp(y1 + dy, 0, y2 - 24); if (d.includes("s")) y2 = clamp(y2 + dy, y1 + 24, A.h); const R = ratio || (ev.shiftKey ? o.w / o.h : 0); if (R) { let w = x2 - x1, hh = y2 - y1; if (d === "n" || d === "s") w = hh * R; else hh = w / R; const maxW = d.includes("w") ? x2 : A.w - x1, maxH = d.includes("n") ? y2 : A.h - y1, s = Math.min(1, maxW / w, maxH / hh); w *= s; hh *= s; d.includes("w") ? x1 = x2 - w : x2 = x1 + w; d.includes("n") ? y1 = y2 - hh : y2 = y1 + hh; } Object.assign(t, { x: x1, y: y1, w: x2 - x1, h: y2 - y1 }); this.draw(); }, (q, { cancelled }) => { if (cancelled) H.cancel(); });
  },
  /** Typing happens right on the picture, and the handles keep working. Everything until you finish is one step.
      `redo` is what could be redone before a new text was begun; leaving it empty puts that back. `at` is where the text was clicked. Without it, all of the text is selected. */
  type(m, redo, at) {
    this.typing?.(); const c = this.c, fresh = !!redo, before = clone(c.edit), was = textBox(m).max, K = c.edit.crop; this.typingMark = m; this.sel = m.id; this.loose = false;
    // Words go on to the next line before they would leave the picture.
    const limit = () => this.loose ? 0 : Math.max(textSize(m) * 3, K.x + K.w - m.x - (m.fill ? textSize(m) * 1.04 : 0) - 8, fresh ? 0 : was);
    this.typedBox = () => textBox({ ...m, text: ta.value || "Text" }, limit());
    const S = () => { const b = this.typedBox(), q = followed(c, m, this.t), r = this.place({ ...b, x: q.x, y: q.y }), s = this.k * this.z; Object.assign(ta.style, { left: r.x + "px", top: r.y + "px", width: r.w + 2 + "px", height: r.h + "px", font: Scene.font(b.s * s, 650), lineHeight: 1.24, padding: `${b.py * s}px ${b.px * s}px`, borderRadius: b.s * .42 * s + "px", whiteSpace: b.soft || m.wide ? "pre-wrap" : "pre", color: m.fill ? readable(m.color) : m.color, background: m.fill ? m.color : "transparent" }); };
    const ta = h("textarea.textbox", { spellcheck: false, placeholder: "Text", "aria-label": "Text on the picture", oninput: () => { S(); this.draw(); }, onpointerdown: e => e.stopPropagation(), onkeydown: e => { if (e.key === "Escape" || e.key === "Enter" && (e.metaKey || !e.shiftKey)) { e.preventDefault(); e.stopPropagation(); this.typing(); this.stage.focus({ preventScroll: true, focusVisible: false }); } } }); ta.value = m.text;
    this.stage.append(ta); this.placeText = S; S(); this.paintPill(); this.draw(); const q = followed(c, m, this.t), i = at && caretAt({ ...this.typedBox(), x: q.x, y: q.y }, at); setTimeout(() => { ta.focus({ preventScroll: true }); at ? ta.setSelectionRange(i, i) : ta.select(); });
    this.typing = () => {
      const v = ta.value.trimEnd(), b = textBox({ ...m, text: v }, limit()); this.typing = this.placeText = this.typingMark = this.typedBox = null; ta.remove();
      if (v) { m.text = v; if (b.soft && !m.wide) m.wide = b.max; if (!fresh) this.settle(before); }
      else { this.e.marks = this.e.marks.filter(q => q !== m); this.sel = null; if (fresh) { c.past.pop(); c.next = redo; } else this.settle(before); }
      // One text at a time: what you do next is move it, size it or go on.
      if (fresh && v && this.tool === "text") this.setTool("select"); this.paintPill(); this.draw(); this.lanes?.();
    }; ta.addEventListener("blur", () => this.typing?.());
  },
  /** A corner makes text bigger or smaller, a side makes it wider or narrower, and its frame moves it while you type. */
  dragText(e, d) {
    e.preventDefault(); const m = this.mark, o = clone(m), live = !!this.typingMark, H = this.step(), box = () => live ? this.typedBox() : textBox(m), b = box(), from = this.toArea(Stage.pt(e)), side = d === "e" || d === "w"; let on = false; if (!live) document.activeElement?.blur?.();
    const put = v => { for (const k of ["x", "y", "s", "wide"]) if (v[k] === undefined) delete m[k]; else m[k] = v[k]; };
    this.pull(e, d === "move", (q, { moved }) => {
      if (!moved) return; if (!on) { on = true; if (!live) H.save(); else if (b.soft && !m.wide) o.wide = b.max; else this.loose = true; } const a = this.toArea(q), dx = a.x - from.x, dy = a.y - from.y; put(o);
      if (d === "move") shift(m, dx, dy);
      else if (side) { m.wide = Math.max(b.s * 1.5, b.w - b.px * 2 + (d === "e" ? dx : -dx)); if (d === "w") m.x = b.x + b.w - m.wide - b.px * 2; }
      else { const X = d.includes("w") ? -1 : 1, Y = d.includes("n") ? -1 : 1; m.s = clamp(b.s * (1 + (dx * X * b.w + dy * Y * b.h) / (b.w ** 2 + b.h ** 2)), 8, 400); if (o.wide) m.wide = o.wide * m.s / b.s; const n = box(); if (X < 0) m.x = b.x + b.w - n.w; if (Y < 0) m.y = b.y + b.h - n.h; }
      this.draw();
    }, (q, { cancelled }) => {
      if (cancelled) { if (live) put(o); else H.cancel(); return; } if (!on) return; if (m.s) this.style.text.s = m.s;
      // It ends up as wide as its longest line, and without a width when nothing has to break.
      if (side) { const n = box(), end = n.x + n.w; if (n.soft) m.wide = n.max; else { delete m.wide; if (live) this.loose = true; } if (d === "w") m.x = end - box().w; }
    });
  },

  // ------------------------------------------------------------ time
  play() { const c = this.c; if (c.kind !== "rec") return; if (this.playing) return this.stop(); this.typing?.(); this.sel = null; if (this.zsel) { this.zsel = null; this.lanes(); } this.paintPill();
    // Right after changing a part, playing starts a little before it, to hear and see the join.
    { const k = this.picked; if (k && (this.t === k.a || this.t === k.b)) this.t = Math.max(this.e.trim[0], k.a - 1000); }
    if (this.t >= this.e.trim[1] - 40) this.t = this.e.trim[0]; this.playing = true; let last = performance.now(); this.paintPlay(); const run = now => { if (!this.playing) return; let o = Time.shown(c, this.t) + (now - last); last = now; const T = Time.total(c); if (o >= T) { if (this.loop) o = 0; else { this.t = this.e.trim[1]; this.stop(); this.head(); return; } } this.t = Time.source(c, o); this.render(); this.head(); requestAnimationFrame(run); }; requestAnimationFrame(run); },
  stop() { if (!this.playing) return; this.playing = false; this.paintPlay?.(); this.draw(); },
  seek(t) { this.t = clamp(t, 0, this.c.dur); if (this.playing) this.stop(); this.draw(); this.head(); },

  undo() { this.typing?.(); if (Edits.undo(this.c)) this.after(); }, redo() { if (Edits.redo(this.c)) this.after(); },
  after() { if (!this.mark) this.sel = null; if (!this.picked) this.part = null; this.zsel = null; this.camSel = false; this.paintPill(); this.draw(); this.timeline?.(); this.paintPanel(); },
  change(fn, key) { if (!key || this.lastKey !== key || this.lastLen !== this.c.past.length || performance.now() - this.lastAt > 700) Edits.mark(this.c); this.lastLen = this.c.past.length; this.lastKey = key; this.lastAt = performance.now(); fn(this.e); this.draw(); },

  copy() { this.typing?.(); Clip.cap(this.c); this.c.copied = true; Shelf.refresh(this.c); const b = this.copyB; b.classList.add("did"); b.textContent = "Copied"; say("Copied"); clearTimeout(this.ct); this.ct = setTimeout(() => { b.classList.remove("did"); b.textContent = "Copy"; }, 1600); },
  exportPop(at) {
    const c = this.c, o = this.e.out, rec = c.kind === "rec"; const pick = (name, list, v, set) => { const el = segmented(list, v, q => { set(q); keep(box, fill); }, { small: true, wide: true }); el.setAttribute("aria-label", name); return h("div.xp-row", {}, h("span", {}, name), el); }; const fill = () => { const est = weight(c), lim = 10, f = est > lim && rec; box.replaceChildren(pick("Type", rec ? [["MP4", "MP4"], ["GIF", "GIF"]] : [["PNG", "PNG"], ["JPG", "JPG"]], o.type, v => o.type = v), pick("Size", [[1, "Full"], [.75, "¾"], [.5, "Half"]], o.scale, v => o.scale = v), rec ? h("div.xp-row", {}, h("span", {}, "Smaller file"), toggle(o.small, v => { o.small = v; keep(box, fill); }, "Smaller file")) : null, h("div.xp-sum", {}, h("div", {}, h("b", {}, `${dims(c)}`), h("small", {}, rec ? `${stamp(Time.total(c))}, ${Prefs.fps} frames a second` : "Exactly what you see")), h("span.est", { role: "status" }, h("i", {}, "about "), mb(est))), f ? h("p.xp-note", {}, icon("info", 14), "Many chats stop at 10 MB. Try Half or Smaller file.") : null, h("button.btn.ink.full", { type: "button", onclick: () => { Pop.close(); this.saving(); } }, `Save to ${Prefs.folder}`), rec && (c.mic || c.sys) ? h("button.btn.full", { type: "button", onclick: () => { Pop.close(); Toast.show("check", "Saved the sound as separate files") } }, "Save Only Sound") : null); }; const box = h("div.xp"); fill(); Pop.open(at, box, { align: "end" });
  },
  saving() { const c = this.c, b = this.saveB; if (c.kind === "pic") { Act.save(c); return; } if (this.busySave) return; let p = 0; const ring = h("i.mini"), pc = h("span", {}, "0%"); this.busyB = b; b.replaceChildren(ring, pc); b.dataset.tip = "Cancel Saving"; b.setAttribute("aria-label", "Cancel Saving"); say("Saving…"); this.busySave = setInterval(() => { p = Math.min(1, p + .06 + Math.random() * .05); ring.style.setProperty("--p", p); pc.textContent = Math.round(p * 100) + "%"; if (p >= 1) { this.stopSaving(); Act.save(c); } }, calm() ? 10 : 70); },
  stopSaving() { clearInterval(this.busySave); this.busySave = null; const b = this.busyB; b.replaceChildren("Save…"); b.dataset.tip = SAVE_TIP; b.removeAttribute("aria-label"); },

  /** Tab on the picture goes from mark to mark, then to the camera, then on. */
  walk(back) {
    const l = [...this.e.marks.filter(m => this.visible(m)), ...(this.camBox() ? ["cam"] : [])]; const at = l.indexOf(this.camSel ? "cam" : this.mark), to = at < 0 ? (back ? l.length - 1 : 0) : at + (back ? -1 : 1), m = l[to];
    if (m === undefined) { if (at >= 0) this.select(null); return false; }
    if (m === "cam") { this.select(null); this.camSel = true; say("Camera"); } else { this.select(m); say(m.type === "text" ? `Text, ${m.text}` : m.type === "step" ? `Number ${m.n}` : KIND[m.type]?.[1] || "Arrow"); const r = this.place(bounds(followed(this.c, m, this.t))); if (this.maxPan && (r.y < 58 || r.y + r.h > this.stage.clientHeight)) this.pan = clamp((this.pan || 0) + r.y - this.stage.clientHeight / 3, 0, this.maxPan); }
    this.draw(); return true;
  },
  /** Arrows move what is chosen on the picture; with ⌥ they change its size. */
  nudge(dx, dy, size) {
    const A = this.c.area, box = this.whole ? this.e.crop : this.zsel;
    if (box) return this.change(() => { const b = this.whole ? this.e.crop : this.zsel; if (size) { const R = this.zsel ? this.e.crop.w / this.e.crop.h : this.e.ratio; let w = clamp(b.w + dx, 24, A.w - b.x), hh = clamp(b.h + dy, 24, A.h - b.y); if (R) { if (dx) hh = w / R; else w = hh * R; const k = Math.min(1, (A.w - b.x) / w, (A.h - b.y) / hh); w *= k; hh *= k; } b.w = w; b.h = hh; } else { b.x = clamp(b.x + dx, 0, A.w - b.w); b.y = clamp(b.y + dy, 0, A.h - b.h); } if (this.whole) this.paintPill(); }, "frame");
    if (this.camSel) return this.change(() => { const q = this.camBox(); this.moveCam((q.x - this.v.x) * this.z + dx, (q.y - this.v.y) * this.z + dy); }, "cam");
    const m = this.mark; this.change(() => { if (!size) shift(m, dx, dy); else if (isLine(m)) { m.x2 += dx; m.y2 += dy; } else if (m.type === "text") { const s = textSize(m); m.s = clamp(s + dx + dy, 8, 400); if (m.wide) m.wide *= m.s / s; } else if (isBox(m)) { if (m.type === "image") { const w = Math.max(8, m.w + dx + dy); m.h *= w / m.w; m.w = w; } else if (m.type === "lens") m.w = m.h = Math.max(8, m.w + dx + dy); else { m.w = Math.max(4, m.w + dx); m.h = Math.max(4, m.h + dy); } } }, "nudge" + m.id); if (size) this.paintPill();
  },

  key(k) {
    const c = this.c, z = k.all.replace("⌃", "⌘");
    const win = { "⌘S": () => this.saving(), "⇧⌘S": () => this.exportPop(this.saveB), "⌥⌘I": () => this.inspector(!Prefs.inspector), "⌘W": () => Win.close(this.win) }[z];
    // These are not typing, so they work from a text field too. Everything else there belongs to the text.
    if (k.typing) { if (!win) return false; document.activeElement.blur(); win(); return true; }
    const go = win || { "⌘Z": () => this.undo(), "⇧⌘Z": () => this.redo(), "⌘C": () => this.copy(), "⌘Return": () => this.copy(), "⌘D": () => this.duplicate(), "⌘]": () => this.order(true), "⌘[": () => this.order(false), "⌘F": () => this.openPanel("find"), "⌘X": c.kind === "rec" && !this.mark && (() => this.cut()) }[z]; if (go) { go(); return true; }
    // A control that has the keyboard keeps the keys that work it.
    const f = document.activeElement, held = f && ![document.body, this.stage, this.win?.el].includes(f); if (held && !/[⌘⌃]/.test(k.m) && (/^([←→↑↓]|Home|End)$/.test(k.k) || /^(Space|Return)$/.test(k.k) && !f.matches("[role=slider]") || k.k === "Delete" && f.matches(".tl-item,.part-b,.part-end"))) return false;
    if (k.k === "Tab") return f === this.stage && !this.flat && this.walk(k.e.shiftKey);
    if (this.capsel && (k.k === "Esc" || k.k === "Delete")) { const w = this.e.caps?.find(q => q.id === this.capsel); if (k.k === "Delete" && w) this.dropItem(w, "cap"); else { this.capsel = null; this.marked(); } return true; }
    if (k.k === "Esc") { if (this.tool === "crop") this.cancelCrop(); else if (this.sel || this.zsel || this.part || this.camSel) { const id = f?.matches?.(".part-end") && this.part; this.zsel = null; this.part = null; this.select(null); this.timeline?.(); if (id) $(`.part-b[data-id="${id}"]`, this.covers)?.focus(); } else if (this.tool !== "select") this.setTool("select"); else if (this.untouched) Win.close(this.win); else Toast.show("info", "⌘W closes the editor"); return true; }
    if (k.k === "Return") { if (this.tool === "crop") this.setTool("select"); else if (this.mark?.type === "text") this.type(this.mark); else this.copy(); return true; } if (k.k === "Delete") { if (this.sel) this.removeMark(); else if (this.zsel) this.removeZoom(); else if (this.picked) this.dropPart(); return true; }
    if (/^[←→↑↓]$/.test(k.k) && !/[⌘⌃]/.test(k.m)) {
      const n = k.e.shiftKey ? 10 : 1, dx = k.k === "←" ? -n : k.k === "→" ? n : 0, dy = k.k === "↑" ? -n : k.k === "↓" ? n : 0;
      if (this.mark || this.camSel || this.flat) { this.nudge(dx, dy, k.e.altKey); return true; }
      if (this.maxPan && dy) { this.pan = clamp((this.pan || 0) + dy * 40, 0, this.maxPan); this.draw(); return true; }
    }
    if (c.kind === "rec") { if (k.k === "Space") { this.play(); return true; } if (k.k === "←" || k.k === "→") { this.along((k.k === "←" ? -1 : 1) * (k.e.shiftKey ? 1000 : 1000 / 60)); return true; } if (!k.m && (k.k === "Home" || k.k === "End")) { this.seek(this.e.trim[k.k === "Home" ? 0 : 1]); return true; } if (!k.m && (k.k === "[" || k.k === "]")) { const i = k.k === "[" ? 0 : 1; this.stop(); this.change(() => this.trimTo(i, this.t), "trim" + i); this.actions(); return true; } }
    if (k.m) return false; if (/^[1-7]$/.test(k.k)) { const i = +k.k - 1, t = this.mark?.type || this.tool; if (!hasColor(t)) return false; if (this.mark && this.mark.color !== COLORS[i]) this.change(() => this.mark.color = COLORS[i]); this.style[t].color = i; this.paintPill(); this.draw(); return true; } if (TOOLKEY[k.k]) { this.setTool(TOOLKEY[k.k]); return true; } return false;
  },
};
