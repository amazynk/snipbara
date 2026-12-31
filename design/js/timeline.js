// Time for recordings: trim at the ends. Cut, Speed and Zoom In put a part where
// the playhead is, and its ends are dragged to fit. The original stays underneath.
"use strict";

const mixin = (to, from) => Object.defineProperties(to, Object.getOwnPropertyDescriptors(from));
mixin(Editor, {
  timeline() {
    const c = this.c, el = this.lineEl; if (c.kind !== "rec" || !el) return; const keptX = this.scroller?.scrollLeft || 0, keptY = this.laneEl?.scrollTop || 0;
    keep(el, () => {
      this.playB = iconBtn(this.playing ? "pause" : "play", "Play", () => this.play(), { key: "␣", kind: "play", size: 16 }); this.timeL = h("span.tl-time"); this.actB = h("div.tl-act"); this.paintPlay();
      const zoom = h("div.tl-zoom", { "data-tip": "Timeline Zoom" }, icon("minus", 13), slider(this.tz, v => { const s = this.scroller, mid = (s.scrollLeft + s.clientWidth / 2) / this.w; this.tz = v; this.sizeLine(); s.scrollLeft = mid * this.w - s.clientWidth / 2; }, { min: 1, max: 8, label: "Timeline Zoom", text: v => (+v).toFixed(1) + "×" }), icon("plus", 13));
      el.replaceChildren(h("div.tl-bar", {}, this.playB, this.timeL, this.actB, h("span.grow"), iconBtn("loop", "Repeat", e => { this.loop = !this.loop; e.currentTarget.classList.toggle("on", this.loop); e.currentTarget.setAttribute("aria-pressed", String(this.loop)); }, { on: !!this.loop, size: 16 }), zoom), this.scroller = h("div.tl-scroll", {}, this.track = h("div.tl-track"))); this.sizeLine(); this.scroller.scrollLeft = keptX; this.laneEl.scrollTop = keptY;
    });
  },
  get w() { return Math.max(100, (this.scroller?.clientWidth || 800) - 48) * this.tz; }, X(t) { return 24 + t / this.c.dur * this.w; }, T(x) { return clamp((x - 24) / this.w, 0, 1) * this.c.dur; },
  at(e) { const b = Stage.box(this.track); return this.T(Stage.pt(e).x - b.x); },
  /** A time the way a viewer meets it, after cuts and speed changes. */
  when(t) { return stamp(Time.shown(this.c, t), true); },
  /** How much of the original is left. Some of it always has to be. */
  left(cut) { return Time.segs(this.c).reduce((n, g) => n + g.b - g.a - (cut ? Math.max(0, Math.min(g.b, cut.b) - Math.max(g.a, cut.a)) : 0), 0); },
  /** A whole gesture is one step in the history, and none if it ends where it began. */
  settle(before) { const c = this.c; if (JSON.stringify(before) === JSON.stringify(c.edit)) return; c.past.push(before); if (c.past.length > 80) c.past.shift(); c.next = []; this.lastKey = null; this.draw(); },
  /** One frame or one second along, over the parts that were cut out. */
  along(d) { let t = clamp(this.t + d, 0, this.c.dur); const k = this.e.cuts.find(k => t > k.a && t < k.b); if (k) t = d > 0 ? k.b : k.a; this.seek(t); },
  trimTo(k, t) { const q = this.e.trim, was = q[k]; q[k] = k ? clamp(t, q[0] + 300, this.c.dur) : clamp(t, 0, q[1] - 300); if (this.left() < 300) q[k] = was; this.t = q[k]; this.draw(); this.covering(); this.head(); },
  unpick() { if (!this.part && !this.zsel && !this.capsel) return; this.part = null; this.zsel = null; this.capsel = null; this.draw(); this.marked(); this.covering(); this.actions(); },
  sizeLine() {
    const c = this.c, T = this.track; if (!T) return; T.style.width = this.w + 48 + "px"; const step = [250, 500, 1000, 2000, 5000, 10000].find(s => s / c.dur * this.w > 92) || 20000, rule = h("div.tl-rule"); for (let t = 0; t <= c.dur + 1; t += step) rule.append(h("span", { style: `left:${this.X(t)}px` }, stamp(t, step < 1000)));
    const range = (cls, name, max, props) => h(cls, { role: "slider", tabindex: "0", "aria-label": name, "aria-valuemin": "0", "aria-valuemax": String(max), ...props });
    this.strip = h("div.tl-strip", { style: `left:24px;width:${this.w}px` }, this.film = h("canvas")); this.wave = h("canvas.tl-wave", { style: "left:24px" }); this.laneEl = h("div.tl-lanes"); this.headEl = range("div.tl-head", "Playhead", c.dur / 1000); this.headEl.append(h("i")); this.covers = h("div.tl-covers"); this.bub = h("div.tl-bub", { "aria-hidden": "true" });
    this.trimA = range("i.tl-trim.a", "Trim Start", c.dur / 1000, { "data-tip": "Trim Start", "data-key": "[" }); this.trimB = range("i.tl-trim.b", "Trim End", c.dur / 1000, { "data-tip": "Trim End", "data-key": "]" });
    T.classList.toggle("waved", c.mic || c.sys); T.replaceChildren(rule, this.strip, c.mic || c.sys ? this.wave : "", this.headEl, this.trimA, this.trimB, this.covers, this.bub, this.laneEl); this.paintFilm(); this.lanes(); this.head();
    const scrub = e => { if (e.button) return; e.preventDefault(); this.stop(); this.unpick(); const t0 = this.t; this.seek(this.at(e)); document.body.classList.add("tl-ew"); drag(e, (p, { e: ev, cancelled }) => this.seek(cancelled ? t0 : this.at(ev)), () => document.body.classList.remove("tl-ew")); };
    for (const el of [rule, this.strip, this.wave]) el.addEventListener("pointerdown", scrub); this.headEl.addEventListener("pointerdown", scrub); this.laneEl.addEventListener("pointerdown", e => { if (e.target.matches(".tl-lane,.tl-lanes")) scrub(e); });
    this.headEl.addEventListener("keydown", e => {
      const d = { ArrowLeft: -1, ArrowDown: -1, ArrowRight: 1, ArrowUp: 1 }[e.key], far = { PageDown: -1000, PageUp: 1000, Home: -c.dur, End: c.dur }[e.key]; if (e.metaKey || e.ctrlKey || !d && !far) return; e.preventDefault(); e.stopPropagation();
      if (far) return this.seek(e.key === "Home" ? this.e.trim[0] : e.key === "End" ? this.e.trim[1] : this.t + far);
      this.along(d * (e.shiftKey ? 1000 : 1000 / 60));
    });
    for (const [k, el] of [[0, this.trimA], [1, this.trimB]]) {
      el.addEventListener("pointerdown", e => { if (e.button) return; e.preventDefault(); e.stopPropagation(); this.stop(); const before = clone(c.edit), was = this.e.trim[k], t0 = this.t, grab = this.at(e) - was; el.classList.add("held"); document.body.classList.add("tl-ew"); drag(e, (p, { e: ev, moved, cancelled }) => { if (!moved) return; if (cancelled) { this.e.trim[k] = was; this.t = t0; this.draw(); this.covering(); this.head(); } else { this.trimTo(k, this.at(ev) - grab); this.tell(this.e.trim[k], `${stamp(Time.total(c), true)} left`); } }, () => { this.tell(); el.classList.remove("held"); document.body.classList.remove("tl-ew"); this.settle(before); this.actions(); }); });
      el.addEventListener("keydown", e => { const d = { ArrowLeft: -100, ArrowDown: -100, ArrowRight: 100, ArrowUp: 100, PageDown: -1000, PageUp: 1000, Home: -c.dur, End: c.dur }[e.key]; if (!d || e.metaKey || e.ctrlKey) return; e.preventDefault(); e.stopPropagation(); this.stop(); const q = this.e.trim, to = clamp(q[k] + (e.shiftKey ? Math.sign(d) * 1000 : d), k ? q[0] + 300 : 0, k ? c.dur : q[1] - 300); if (to === q[k]) return; this.change(() => this.trimTo(k, to), "trim" + k); this.actions(); });
    }
  },
  paintFilm() {
    const c = this.c, W = this.w, H = 50, d = 2; const f = frameOf(this.e), tw = clamp(H * f.w / f.h, 34, 130), n = Math.ceil(W / tw), cv = this.film; cv.width = Math.min(W * d, 16000); cv.height = H * d; cv.style.width = W + "px"; cv.style.height = H + "px"; const g = cv.getContext("2d"); g.scale(cv.width / W, d); const id = this.filmId = uid(); let i = 0; const tmp = canvas(1, 1);
    const some = () => { if (this.filmId !== id) return; const t0 = performance.now(); while (i < n && performance.now() - t0 < 9) { thumb(c, tw, H, { t: (i + .5) * tw / W * c.dur, into: tmp, px: 1.5 }); g.drawImage(tmp, i * tw, 0, tw + .5, H); i++; } if (i < n) requestAnimationFrame(some); }; some();
    if (this.wave.isConnected || c.mic || c.sys) { const v = this.wave, HH = 26; v.width = Math.min(W * d, 16000); v.height = HH * d; v.style.width = W + "px"; const q = v.getContext("2d"); q.scale(v.width / W, d); const ink = getComputedStyle(document.documentElement).getPropertyValue("--wave"); q.fillStyle = ink; for (let x = 0; x < W; x += 3) { const t = x / W * c.dur; let a = 0; if (c.mic && this.e.vol.micOn) a = Math.max(a, loud(c, t, "mic") * this.e.vol.mic); if (c.sys && this.e.vol.sysOn) a = Math.max(a, loud(c, t, "sys") * this.e.vol.sys * .7); const y = Math.max(1.4, a * (HH - 4)); q.beginPath(); q.roundRect(x, (HH - y) / 2, 1.8, y, 1); q.fill(); } }
  },
  lanes() {
    const c = this.c, e = this.e, L = this.laneEl; if (!L) return; const had = L.contains(document.activeElement) && document.activeElement.dataset.id, top = L.scrollTop;
    if (this.sel || this.zsel) this.capsel = null;
    const item = (o, kind, label, ic, name, tip) => {
      o.id ||= uid(); const el = h(`div.tl-item.${kind}`, { role: "button", tabindex: "0", "data-id": o.id, "data-tip": tip || label }, h("i.end.a"), ic && icon(ic, 12, 2), h("span", {}, label), h("i.end.b"));
      const put = () => { const w = Math.max(24, this.X(o.b) - this.X(o.a)); el.style.left = this.X(o.a) + "px"; el.style.width = w + "px"; el.classList.toggle("short", w < 44); el.setAttribute("aria-label", `${name}, ${this.when(o.a)} to ${this.when(o.b)}`); }; put();
      const after = () => { put(); if (kind === "cap") this.paintPanel(); };
      el.addEventListener("pointerdown", ev => {
        if (ev.button) return; ev.preventDefault(); ev.stopPropagation(); this.stop(); this.pickItem(o, kind); el.focus({ preventScroll: true });
        const before = clone(c.edit), a0 = o.a, b0 = o.b, t0 = this.at(ev), side = ev.target.classList.contains("end") ? (ev.target.classList.contains("a") ? 1 : 2) : 0, cur = side ? "tl-ew" : "tl-grab";
        drag(ev, (p, { e: q, moved, cancelled }) => { if (!moved) return; document.body.classList.add(cur); const d = this.at(q) - t0; if (cancelled) { o.a = a0; o.b = b0; } else if (side === 1) o.a = clamp(a0 + d, 0, Math.max(0, o.b - 250)); else if (side === 2) o.b = clamp(b0 + d, Math.min(c.dur, o.a + 250), c.dur); else { const s = clamp(d, -a0, c.dur - b0); o.a = a0 + s; o.b = b0 + s; } put(); this.draw(); }, () => { document.body.classList.remove(cur); this.settle(before); after(); });
      });
      el.addEventListener("keydown", ev => {
        if (ev.metaKey || ev.ctrlKey) return; const k = ev.key, d = { ArrowLeft: -100, ArrowRight: 100 }[k], stop = () => { ev.preventDefault(); ev.stopPropagation(); };
        if (d) { stop(); this.stop(); let a = o.a, b = o.b; if (ev.shiftKey) b = clamp(b + d, Math.min(c.dur, a + 250), c.dur); else if (ev.altKey) a = clamp(a + d, 0, Math.max(0, b - 250)); else { const s = clamp(d, -a, c.dur - b); a += s; b += s; } if (a === o.a && b === o.b) return; this.change(() => { o.a = a; o.b = b; }, "item" + o.id); after(); say(`${this.when(o.a)} to ${this.when(o.b)}`); }
        else if (k === "Delete" || k === "Backspace") { stop(); this.dropItem(o, kind); }
        else if (k === "Enter" || k === " ") { stop(); this.pickItem(o, kind); if (kind === "cap" && k === "Enter") { this.openPanel("captions"); $(`[data-line="${o.id}"]`, this.insp)?.focus(); } }
      });
      return el;
    };
    // Things that happen at the same time get a row each, so none hides another.
    const rows = (list, make, cls = "") => { const lay = []; for (const o of list) { let r = lay.find(l => l.every(q => q.b <= o.a || q.a >= o.b)); if (!r) lay.push(r = []); r.push(o); } return lay.map(r => h(`div.tl-lane${cls}`, {}, r.sort((a, b) => a.a - b.a).map(make))); };
    L.replaceChildren(...rows(e.zooms, z => item(z, "zoom", "Zoom", "zoomin", "Zoom", "Drag the ends. The frame on the picture says where.")),
      ...rows(e.marks, m => { const type = KIND[m.type]?.[1] || TOOLS[this.group(m.type)].label, b = item(m, "mk", m.type === "text" ? m.text : type, KIND[m.type]?.[0] || TOOLS[this.group(m.type)].icon, m.type === "text" ? `Text “${m.text}”` : m.type === "step" ? `Number ${m.n}` : type); if (m.color) b.style.setProperty("--c", m.color); return b; }),
      ...rows(e.caps || [], w => item(w, "cap", w.text, null, `Caption “${w.text}”`), ".caps"));
    L.scrollTop = top; this.marked(); if (had) $(`[data-id="${had}"]`, L)?.focus({ preventScroll: true }); this.covering(); this.actions();
  },
  /** Which timeline item is chosen. */
  marked() { if (this.laneEl) for (const el of $$(".tl-item", this.laneEl)) { const id = el.dataset.id, on = this.sel === id || this.capsel === id || this.zsel?.id === id; el.classList.toggle("on", on); el.setAttribute("aria-pressed", String(on)); } },
  pickItem(o, kind) { this.zsel = kind === "zoom" ? o : null; this.sel = kind === "mk" ? o.id : null; this.capsel = kind === "cap" ? o.id : null; this.part = null; if (kind === "zoom") this.t = (o.a + o.b) / 2; else if (this.t < o.a || this.t > o.b) this.t = Math.min(o.a + 130, o.b); this.paintPill(); this.draw(); this.head(); this.marked(); this.covering(); this.actions(); },
  dropItem(o, kind) {
    const l = $$(".tl-item", this.laneEl), i = l.findIndex(el => el.dataset.id === o.id), next = (l[i + 1] || l[i - 1])?.dataset.id;
    if (kind === "mk") { this.sel = o.id; this.removeMark(); } else { this.change(e => { if (kind === "zoom") e.zooms = e.zooms.filter(q => q.id !== o.id); else { e.caps = e.caps.filter(q => q.id !== o.id); if (!e.caps.length) e.caps = null; } }); this.zsel = null; this.capsel = null; if (kind === "cap") this.paintPanel(); }
    this.timeline(); (next && $(`[data-id="${next}"]`, this.laneEl) || this.headEl).focus(); say("Deleted");
  },
  covering() {
    const e = this.e, [a, b] = e.trim, x = t => this.X(t); if (!this.covers) return;
    keep(this.covers, () => {
      const kids = [h("i.tl-keep", { style: `left:${x(a)}px;width:${x(b) - x(a)}px` }), h("i.off", { style: `left:24px;width:${x(a) - 24}px` }), h("i.off", { style: `left:${x(b)}px;width:${x(this.c.dur) - x(b)}px` })];
      for (const k of [...e.speeds, ...e.cuts]) kids.push(this.partEl(k));
      for (const f of e.flags) kids.push(h("button.flagpin", { type: "button", "data-tip": f.note || `Note at ${this.when(f.t)}`, "aria-label": `Note at ${this.when(f.t)}${f.note ? ": " + f.note : ""}`, style: `left:${x(f.t)}px`, onclick: () => { this.seek(f.t); this.openPanel("review"); } }, icon("flag", 11, 2.2)));
      this.covers.replaceChildren(...kids);
    });
    Object.assign(this.trimA.style, { left: x(a) + "px" }); Object.assign(this.trimB.style, { left: x(b) + "px" });
    for (const [el, t, word] of [[this.trimA, a, "Starts"], [this.trimB, b, "Ends"]]) { el.setAttribute("aria-valuenow", +(t / 1000).toFixed(2)); el.setAttribute("aria-valuetext", `${word} at ${stamp(t, true)}`); }
  },
  // ------------------------------------------------------------ parts of the strip: cut out, or at another speed
  get picked() { return this.part && [...this.e.cuts, ...this.e.speeds].find(k => k.id === this.part); },
  lasts: k => `${((k.b - k.a) / 1000).toFixed(1)} s`,
  partEl(k) {
    k.id ||= uid(); const x = this.X(k.a), w = this.X(k.b) - x, on = this.part === k.id, cut = !k.s, name = cut ? "Cut" : "Speed", what = cut ? "Cut Out" : SPEED(k.s) + " Speed";
    const end = (i, cls, word) => h(`i.part-end.${cls}`, { role: "slider", tabindex: "0", "aria-label": `${name} ${word}`, "data-tip": `${name} ${word}`, "aria-valuemin": "0", "aria-valuemax": String(this.c.dur / 1000), "aria-valuenow": String(+((i ? k.b : k.a) / 1000).toFixed(2)), "aria-valuetext": `${word === "Start" ? "Starts" : "Ends"} at ${stamp(i ? k.b : k.a, true)}, ${this.lasts(k)}`, onpointerdown: ev => this.slide(ev, k, i + 1), onkeydown: ev => this.slideKey(ev, k, i + 1) });
    return h(`div.part.${cut ? "cut" : "speed"}${on ? ".on" : ""}${w < 44 ? ".thin" : w > 104 ? ".roomy" : ""}`, { style: `left:${x}px;width:${w}px` },
      h("button.part-b", { type: "button", "data-id": k.id, "data-tip": what, "aria-pressed": String(on), "aria-label": `${what}, ${this.lasts(k)} at ${this.when(k.a)}`, onpointerdown: ev => this.slide(ev, k, 0), onkeydown: ev => this.slideKey(ev, k, 0), onclick: ev => { if (!ev.detail) this.pickPart(k); } }, cut ? icon("cut", 14) : h("b", {}, SPEED(k.s)), h("small", {}, this.lasts(k))),
      on ? [end(0, "a", "Start"), end(1, "b", "End")] : null);
  },
  pickPart(k) { this.part = k.id; this.zsel = null; this.sel = null; this.capsel = null; this.stop(); if (this.t < k.a || this.t > k.b) this.t = k.a; this.paintPill(); this.draw(); this.head(); this.marked(); this.covering(); this.actions(); },
  /** It stops at its neighbors and at the trimmed ends, and some of the recording always stays. */
  fitPart(k, a, b, side) {
    const near = (k.s ? this.e.speeds : this.e.cuts).filter(q => q !== k), [t0, t1] = this.e.trim, lo = Math.max(Math.min(k.a, t0), ...near.filter(q => q.b <= k.a + 1).map(q => q.b)), hi = Math.min(Math.max(k.b, t1), ...near.filter(q => q.a >= k.b - 1).map(q => q.a)), was = [k.a, k.b], L = k.b - k.a;
    if (side === 1) k.a = clamp(a, lo, k.b - 100); else if (side === 2) k.b = clamp(b, k.a + 100, hi); else { k.a = clamp(a, lo, hi - L); k.b = k.a + L; } if (!k.s && this.left() < 300) [k.a, k.b] = was; this.t = side === 2 ? k.b : k.a;
  },
  slide(ev, k, side) {
    if (ev.button) return; ev.preventDefault(); ev.stopPropagation(); if (this.part !== k.id) this.pickPart(k); this.stop(); const before = clone(this.e), o = { a: k.a, b: k.b }, t0 = this.t, from = this.at(ev), cur = side ? "tl-ew" : "tl-grab";
    drag(ev, (p, { e, moved, cancelled }) => { if (!moved) return; document.body.classList.add(cur); if (cancelled) { Object.assign(k, o); this.t = t0; } else { const d = this.at(e) - from; this.fitPart(k, o.a + d, o.b + d, side); this.tell(side === 2 ? k.b : side ? k.a : (k.a + k.b) / 2, this.lasts(k)); this.long.textContent = this.lasts(k) + (k.s ? "" : " cut out"); } this.draw(); this.covering(); this.head(); }, () => { this.tell(); document.body.classList.remove(cur); this.settle(before); this.actions(); });
  },
  slideKey(ev, k, side) {
    if (ev.metaKey || ev.ctrlKey) return; const d = { ArrowLeft: -100, ArrowDown: -100, ArrowRight: 100, ArrowUp: 100, PageDown: -1000, PageUp: 1000, Home: -this.c.dur, End: this.c.dur }[ev.key], out = ev.key === "Delete" || ev.key === "Backspace"; if (!d && !out) return; ev.preventDefault(); ev.stopPropagation(); this.stop(); if (this.part !== k.id) this.pickPart(k); if (out) return this.dropPart();
    const by = ev.shiftKey ? Math.sign(d) * 1000 : d; this.change(() => this.fitPart(k, k.a + by, k.b + by, side), "part" + k.id + side); this.covering(); this.head(); this.actions(); if (!side) say(`${this.when(k.a)}, ${this.lasts(k)}`);
  },
  /** What a drag changes, right where the pointer is. */
  tell(t, text) { const b = this.bub, s = this.scroller; if (!b) return; b.classList.toggle("on", !!text); if (!text) return; b.textContent = text; const half = b.offsetWidth / 2 + 4; b.style.left = clamp(this.X(t), s.scrollLeft + half, s.scrollLeft + s.clientWidth - half) + "px"; },
  /** Where a new part goes: at the playhead, or in the middle while the playhead waits at either end. If one is there already, that one. */
  room(list, least) {
    const [a, b] = this.e.trim, d = Math.min((b - a) / 2, Math.max(least, 120 / this.w * this.c.dur)), t = this.t < a + 60 || this.t > b - 60 ? (a + b - d) / 2 : this.t, on = list.find(k => t >= k.a - 1 && t < k.b - 1); if (on) return on;
    const to = Math.min(b, t + d, ...list.filter(k => k.a > t).map(k => k.a)); return { a: Math.max(a, Math.min(t, to - d), ...list.filter(k => k.b <= t + 1).map(k => k.b)), b: to };
  },
  addPart(list, r) { const k = { id: uid(), ...r }; this.change(e => e[list].push(k)); this.madeAt = performance.now(); this.pickPart(k); if (lastKey) $(".part-end.b", this.covers)?.focus({ focusVisible: true }); },
  /** Pressing the button again while its part is still chosen lets go of it, as if to say done. */
  done(cut) { const k = this.picked; if (!k || !k.s !== cut || this.t < k.a || this.t > k.b) return false; if (performance.now() - this.madeAt > 500) this.unpick(); return true; },
  cut() {
    if (this.done(true)) return; const r = this.room(this.e.cuts, 600); if (r.id) return this.pickPart(r); while (r.b - r.a > 120 && this.left(r) < 300) r.b = (r.a + r.b) / 2; if (this.left(r) < 300) return Toast.show("info", "Some of the recording has to stay");
    this.addPart("cuts", r); say(`Cut out ${this.lasts(r)}. Move its ends to change it.`);
  },
  faster() { if (this.done(false)) return; const r = this.room(this.e.speeds, 1000); if (r.id) return this.pickPart(r); this.addPart("speeds", { ...r, s: 2 }); say(`2× speed for ${this.lasts(r)}. Move its ends to change it.`); },
  zoomIn() {
    const r = this.room(this.e.zooms, 1800); if (r.id) return this.pickItem(r, "zoom"); const p = pointerAt(this.c, (r.a + r.b) / 2) || { x: this.c.area.w / 2, y: this.c.area.h / 2 }; this.stop(); this.change(e => e.zooms.push({ id: uid(), a: Math.max(0, Math.min(r.a, r.b - 700)), b: r.b, ...this.zoomAt(p.x, p.y) })); this.pickItem(this.e.zooms.at(-1), "zoom"); this.lanes(); say("Zoomed in. Move the frame over what to show.");
  },
  /** A cut comes back, and another speed goes back to normal. */
  dropPart() { const k = this.picked; if (!k) return; this.change(e => { e.cuts = e.cuts.filter(q => q !== k); e.speeds = e.speeds.filter(q => q !== k); }); this.part = null; this.t = k.a; this.covering(); this.head(); this.actions(); say(k.s ? "Normal speed" : "Brought back"); },

  /** The same three buttons, always in the same place. What is chosen explains itself beside them. */
  actions() {
    const el = this.actB; if (!el) return; const e = this.e, k = this.picked, tip = t => h("span.tl-tip", { "data-tip": t }, t);
    keep(el, () => el.replaceChildren(
      button("Cut", { icon: "cut", key: "⌘X", tip: "Take a part out", onclick: () => this.cut() }), button("Speed", { icon: "gauge", tip: "Make a part faster or slower", onclick: () => this.faster() }), button("Zoom In", { icon: "zoomin", tip: "Look closer for a while", onclick: () => this.zoomIn() }),
      this.zsel ? [h("hr"), tip("Move the frame over what to show"), button("Delete", { onclick: () => this.removeZoom() }), button("Done", { onclick: () => { this.zsel = null; this.draw(); this.marked(); this.actions(); } })]
      : k?.s ? [h("hr"), this.long = h("span.tl-pick", {}, this.lasts(k)), (() => { const s = segmented([.5, 1.5, 2, 4, 8].map(v => [v, SPEED(v)]), k.s, v => { this.change(() => k.s = v); this.covering(); this.head(); }, { small: true }); s.setAttribute("aria-label", "Speed"); return s; })(), button("Normal Speed", { onclick: () => this.dropPart() })]
      : k ? [h("hr"), this.long = h("span.tl-pick", {}, `${this.lasts(k)} cut out`), tip("Drag its ends to fit"), button("Bring Back", { key: "⌫", tip: "Bring Back", onclick: () => this.dropPart() })]
      : !e.zooms.length && this.c.clicks.length ? [h("hr"), button("Zoom In on Clicks", { icon: "sparkle", tip: "Adds a zoom around every click. Undo brings it back.", onclick: () => this.autoZoom() })] : []));
  },
  zoomAt(x, y, k = 1.9) { const q = this.e.crop, w = q.w / k, hh = q.h / k; return { x: clamp(x - w / 2, q.x, q.x + q.w - w), y: clamp(y - hh / 2, q.y, q.y + q.h - hh), w, h: hh }; },
  removeZoom() { const z = this.zsel; this.change(e => e.zooms = e.zooms.filter(q => q !== z)); this.zsel = null; this.timeline(); },
  autoZoom() { const c = this.c, out = []; for (const k of c.clicks) { const l = out.at(-1); if (l && k.t < l.b + 300) { l.b = Math.min(c.dur, k.t + 2400); continue; } out.push({ a: Math.max(0, k.t - 700), b: Math.min(c.dur, k.t + 2400), ...this.zoomAt(k.x, k.y, 1.7) }); } this.change(e => e.zooms = out); this.timeline(); this.t = this.e.trim[0]; this.play(); },
  head() {
    if (!this.headEl || this.c.kind !== "rec") return; const x = this.X(this.t), now = this.when(this.t), all = stamp(Time.total(this.c), true); this.headEl.style.transform = `translateX(${x}px)`; this.timeL.replaceChildren(h("b", {}, now), " / " + all); this.headEl.setAttribute("aria-valuenow", +(this.t / 1000).toFixed(2)); this.headEl.setAttribute("aria-valuetext", `${now} of ${all}`);
    const moved = this.t !== this.headAt; this.headAt = this.t;
    if (this.tz > 1 && (this.playing || moved)) { const s = this.scroller; if (this.playing) { if (x > s.scrollLeft + s.clientWidth - 60 || x < s.scrollLeft) s.scrollLeft = x - 60; } else if (x > s.scrollLeft + s.clientWidth - 24) s.scrollLeft = x - s.clientWidth + 24; else if (x < s.scrollLeft + 24) s.scrollLeft = x - 24; }
    // Boxes around found words stay on the words.
    if (moved && this.hits && this.q) { this.hits = this.found(this.t); this.draw(); }
    this.nowLine();
  },
  nowLine() { if (Prefs.inspector && this.tab === "sound") for (const r of $$(".cap-row", this.insp)) r.classList.toggle("now", this.t >= +r.dataset.a && this.t <= +r.dataset.b); },
  found(t) { const q = (this.q || "").trim().toLowerCase(); return q ? Find.words(this.c, t).filter(w => w.s.toLowerCase().includes(q)) : null; },
  paintPlay() { const b = this.playB, name = this.playing ? "Pause" : "Play"; if (!b) return; b.replaceChildren(icon(name.toLowerCase(), 16)); b.dataset.tip = name; b.setAttribute("aria-label", name); },
});
const SPEED = s => ({ .5: "½×", 1.5: "1½×" })[s] || s + "×";

// ---------------------------------------------------------------- the inspector
const TABS = { look: ["Look", ["background", "camera", "pointer"]], sound: ["Sound", ["sound", "captions"]], review: ["Review", ["find", "private", "review"]] };
const SECTION = { background: "Backdrop", camera: "Camera", pointer: "Pointer", sound: "Volume", captions: "Captions", find: "Find Words", private: "Private Details", review: "Notes" };
mixin(Editor, {
  tab: "look",
  /** Open or closed is remembered for the next capture. */
  inspector(on) { const had = !on && this.insp.contains(document.activeElement); Prefs.inspector = on; this.insp.classList.toggle("on", on); this.inspB.classList.toggle("on", on); this.inspB.setAttribute("aria-pressed", String(on)); if (!on) this.forget(); this.paintPanel(); this.draw(); if (had) this.inspB.focus(); },
  /** Closing a tool stops its work and lets go of its results. */
  forget() { this.hits = null; if (this.scan) { clearTimeout(this.scan.timer); this.scan = null; } if (this.writing) { clearInterval(this.writing); this.writing = null; } },
  openTab(id) { if (id !== this.tab) this.forget(); this.tab = id; this.inspector(true); },
  openPanel(id) { const t = Object.keys(TABS).find(k => TABS[k][1].includes(id)); if (t !== this.tab || !Prefs.inspector) this.openTab(t); const el = $(`[data-s=${id}]`, this.insp); el?.scrollIntoView({ block: "nearest" }); if (id === "find") setTimeout(() => $("input", el)?.focus(), 60); },
  paintPanel() {
    if (!Prefs.inspector) return this.insp.replaceChildren(); const rec = this.c.kind === "rec", tabs = Object.entries(TABS).filter(([id]) => rec || id !== "sound"), at = this.insp.scrollTop, same = this.insp.dataset.tab === this.tab; this.insp.dataset.tab = this.tab;
    keep(this.insp, () => this.insp.replaceChildren(h("div.insp-tabs", {}, segmented(tabs.map(([id, t]) => [id, t[0]]), this.tab, id => this.openTab(id), { wide: true, tabs: true })), TABS[this.tab][1].filter(id => rec || !["camera", "pointer"].includes(id)).map(id => this.section(id)))); this.insp.scrollTop = same ? at : 0; this.nowLine();
  },
  section(id) {
    const c = this.c, e = this.e, el = h("section.sec", { "data-s": id }, h("h3", {}, SECTION[id])), note = t => h("p.pn", {}, t), pct = q => Math.round(q * 100) + "%", R = (l, x) => h("div.pr", {}, h("span", {}, l), x), re = fn => { this.change(fn); this.paintPanel(); this.timeline?.(); };
    const seg = (name, ...a) => { const s = segmented(...a); s.setAttribute("aria-label", name); return s; };
    const S = (l, v, fn, o = {}) => { const fmt = o.fmt || pct, name = o.name || l, out = h("output", {}, fmt(v)); return h("div.ps", {}, h("label", {}, h("span", {}, l), out), slider(v, q => { this.change(x => fn(x, q), name); out.textContent = fmt(q); }, { ...o, label: name, text: fmt, wide: true, ondone: () => { if (JSON.stringify(c.past.at(-1)) === JSON.stringify(c.edit)) { c.past.pop(); this.lastKey = null; this.draw(); } } })); };
    // A line of text you can change in place. Typing in it is one step in the history.
    const field = (o, key, name, props, changed, done) => { let marked; return h("span", { contentEditable: "true", role: "textbox", "aria-label": name, spellcheck: false, ...props, onfocus: () => marked = false, oninput: ev => { if (!marked) { marked = true; Edits.mark(c); this.lastKey = null; } o[key] = ev.target.textContent; this.draw(); changed?.(); }, onblur: () => done?.(), onkeydown: ev => { if (ev.key === "Enter" || ev.key === "Escape") { ev.preventDefault(); ev.stopPropagation(); (ev.target.previousElementSibling?.matches("button") ? ev.target.previousElementSibling : ev.target.nextElementSibling || ev.target).focus(); if (document.activeElement === ev.target) ev.target.blur(); } } }, o[key]); };
    ({
      background: () => { const b = e.bg, now = b ? b.fill : "none", on = f => re(x => x.bg = x.bg ? { ...x.bg, fill: f } : { fill: f, pad: .06, radius: 12, shadow: .6, ratio: 0 });
        const swatch = (fill, name, cls, go, kid, style) => h(`button.fill${cls}${now === fill ? ".on" : ""}`, { type: "button", role: "radio", "aria-checked": String(now === fill), "data-id": "fill-" + fill, "data-tip": name, "aria-label": name, style, onclick: go }, kid);
        const fills = h("div.fills", { role: "radiogroup", "aria-label": "Backdrop" }, swatch("none", "None", ".plain", () => re(x => x.bg = null), icon("close", 14)), swatch("blur", "From the Picture", ".pic", () => on("blur"), thumb({ ...c, edit: { ...e, bg: null } }, 48, 34)), Object.entries(FILLS).map(([k, [p, q]]) => swatch(k, k[0].toUpperCase() + k.slice(1), "", () => on(k), null, `background:linear-gradient(135deg,${p},${q})`))); rove(fills, () => $$("button", fills), x => x.click()); el.append(fills);
        if (b) el.append(S("Padding", b.pad, (x, v) => x.bg.pad = v, { min: 0, max: .2, fmt: v => Math.round(v * 500) + "%" }), S("Corners", b.radius, (x, v) => x.bg.radius = v, { min: 0, max: 40, fmt: v => Math.round(v) + " px" }), S("Shadow", b.shadow, (x, v) => x.bg.shadow = v), h("div.pl", {}, "Shape"), seg("Shape", [[0, "Auto"], [1, "1:1"], [4 / 3, "4:3"], [16 / 9, "16:9"], [9 / 16, "9:16"]], b.ratio, v => re(x => x.bg.ratio = v), { small: true, wide: true })); },
      camera: () => { const k = e.cam; if (!k) return el.append(note("Recorded without a camera.")); el.append(R("Show camera", toggle(k.on, v => re(x => x.cam.on = v), "Show camera"))); if (k.on) el.append(seg("Camera shape", [["circle", "Round"], ["square", "Square"], ["wide", "Wide"]], k.shape, v => re(x => x.cam.shape = v), { small: true, wide: true }), S("Size", k.size, (x, v) => x.cam.size = v, { min: .14, max: .6, name: "Camera size" }), R("Mirror", toggle(k.mirror, v => re(x => x.cam.mirror = v), "Mirror"))); },
      pointer: () => { const p = e.ptr; el.append(R("Show pointer", toggle(p.show, v => re(x => x.ptr.show = v), "Show pointer"))); if (p.show) el.append(S("Size", p.size, (x, v) => x.ptr.size = v, { min: .7, max: 3, fmt: v => v.toFixed(1) + "×", name: "Pointer size" }), R("Smooth movement", toggle(p.smooth, v => re(x => x.ptr.smooth = v), "Smooth movement")), R("Ring on clicks", toggle(p.clicks, v => re(x => x.ptr.clicks = v), "Ring on clicks"))); if (c.keys.length) el.append(R("Show shortcuts", toggle(p.keys, v => re(x => x.ptr.keys = v), "Show shortcuts"))); },
      sound: () => { const v = e.vol, one = (k, on, label) => h("div.snd", {}, iconBtn(v[on] ? (k === "mic" ? "mic" : "sound") : (k === "mic" ? "micoff" : "soundoff"), "Mute " + label, () => re(x => x.vol[on] = !x.vol[on]), { size: 17, on: !v[on] }), h("div.grow", {}, S(label, v[k], (x, q) => { x.vol[k] = q; clearTimeout(this.wt); this.wt = setTimeout(() => this.paintFilm(), 120); }, { max: 1.5 }))); if (!c.mic && !c.sys) return el.append(note("Recorded without sound.")); el.append(c.mic ? one("mic", "micOn", "Your voice") : null, c.sys ? one("sys", "sysOn", "This Mac") : null, button("Save Only Sound", { onclick: () => Toast.show("check", "Saved the sound as separate files") })); },
      captions: () => { if (this.writing) return el.append(h("div.busy", {}, h("i.mini", { role: "progressbar", "aria-label": "Listening", style: "--p:0" }), h("span.grow", {}, "Listening…"), button("Cancel", { onclick: () => { clearInterval(this.writing); this.writing = null; this.paintPanel(); } }))); if (!e.caps) return el.append(note(c.mic ? "Snipbara listens on this Mac and writes them for you. You can fix any word." : "Captions need the microphone."), c.mic ? button("Write Captions", { onclick: () => this.listen() }) : "");
        el.append(R("Show captions", toggle(e.capsOn, v => re(x => x.capsOn = v), "Show captions")), h("div.cap-list", {}, e.caps.map(w => h("div.cap-row", { "data-a": w.a, "data-b": w.b }, h("button.cap-t", { type: "button", "aria-label": `Go to ${stamp(Time.shown(c, w.a))}`, onclick: () => this.seek(w.a + 10) }, stamp(Time.shown(c, w.a))), field(w, "text", `Caption at ${stamp(Time.shown(c, w.a))}`, { "data-line": w.id }, () => this.lanes(), () => setTimeout(() => { if (w.text.trim() || !this.e.caps?.includes(w)) return; this.e.caps = this.e.caps.filter(q => q !== w); if (!this.e.caps.length) this.e.caps = null; this.paintPanel(); this.timeline(); this.draw(); }))))), button("Delete Captions", { onclick: () => re(x => x.caps = null) })); },
      find: () => {
        const inp = h("input", { placeholder: c.kind === "rec" ? "On screen or spoken" : "Words in the picture", "aria-label": "Find Words", value: this.q || "", spellcheck: false, oninput: () => { this.q = inp.value; run(true); }, onkeydown: ev => { if (ev.key === "Escape") { ev.preventDefault(); ev.stopPropagation(); if (!inp.value) return inp.blur(); inp.value = this.q = ""; run(); } if (ev.key === "Enter") { ev.preventDefault(); ev.stopPropagation(); const l = $$(".find-row", list), i = l.findIndex(r => r.hasAttribute("aria-current")); l[i < 0 ? (ev.shiftKey ? l.length - 1 : 0) : (i + (ev.shiftKey ? -1 : 1) + l.length) % l.length]?.click(); } } }), list = h("div.find-list");
        const copyAll = () => { if (c.kind === "pic") return Act.text(c); Clip.text(Find.words(c, this.t).map(w => w.s).join(" ")); Toast.show("check", "Copied the text in this frame"); };
        const run = typed => {
          const q = (this.q || "").trim().toLowerCase(); list.replaceChildren(); this.hits = null; if (!q) { list.append(button("Copy All Text", { onclick: copyAll })); this.draw(); return; }
          let rows = []; if (c.kind === "pic") { const l = this.found(0); this.hits = l; rows = l.map(w => [w.s, null, () => { this.hits = [w]; this.draw(); }]); } else { const seen = new Set(); for (let t = 0; t <= c.dur; t += 250) for (const w of this.found(t)) if (!seen.has(w.s)) { seen.add(w.s); rows.push([w.s, t, () => { this.t = Math.min(t + 60, c.dur); this.stop(); this.hits = this.found(this.t); this.headAt = this.t; this.draw(); this.head(); }]); } for (const w of SPOKEN(c)) if (w.text.toLowerCase().includes(q)) rows.push([`“${w.text}”`, w.a, () => { this.hits = null; this.seek(w.a + 10); }]); this.hits = this.found(this.t); }
          const count = rows.length ? `${rows.length} found` : "Nothing found"; if (typed) say(count);
          list.append(h("small.count-l", {}, count), ...rows.slice(0, 24).map(([s, t, go]) => h("button.find-row", { type: "button", "data-tip": s.length > 30 ? s : null, onclick: ev => { for (const r of $$(".find-row", list)) r.removeAttribute("aria-current"); ev.currentTarget.setAttribute("aria-current", "true"); ev.currentTarget.scrollIntoView({ block: "nearest" }); go(); } }, h("span", {}, s), t != null ? h("i", {}, this.when(t)) : null))); this.draw();
        };
        el.append(h("label.search", {}, icon("search", 14), inp), list); run();
      },
      private: () => { const s = this.scan; if (!s) return el.append(note("Finds email addresses, phone and card numbers and street addresses. You choose what gets covered."), button("Look for Them", { onclick: () => this.scanNow() })); if (s.busy) return el.append(h("div.busy", {}, h("span.spin", {}, icon("loader", 16)), h("span.grow", {}, "Reading…"), button("Cancel", { onclick: () => { this.forget(); this.paintPanel(); this.draw(); } }))); if (!s.found.length) return el.append(note("Nothing found. Have a look yourself before you share it, because it can miss things."), button("Look Again", { onclick: () => this.scanNow() })); const n = s.found.filter(b => b.on).length; el.append(h("div.scan-list", {}, s.found.map(b => h(`button.scan-row${b.on ? ".on" : ""}`, { type: "button", role: "checkbox", "aria-checked": String(b.on), onclick: () => { b.on = !b.on; this.draw(); this.paintPanel(); } }, h("i.box", {}, b.on ? icon("check", 11, 3) : ""), h("span", {}, h("b", {}, b.s), h("small", {}, { email: "Email", phone: "Phone", card: "Card number", address: "Address" }[b.tag]))))), seg("Cover with", [["blur", "Blur"], ["pixel", "Pixels"], ["redact", "Black"]], this.cover || "redact", v => this.cover = v, { small: true, wide: true }), h("button.btn.full", { type: "button", disabled: !n, onclick: () => this.coverNow() }, n ? `Cover ${n}` : "Pick at Least One")); },
      review: () => {
        const rec = c.kind === "rec", add = button(e.flags.length ? "Add Note" : "Add a Note", { onclick: () => { const id = uid(); re(x => x.flags.push({ id, t: this.t, note: "" })); setTimeout(() => $(`[data-line="${id}"]`, this.insp)?.focus()); } }); if (!e.flags.length) return el.append(note(rec ? "Mark moments while you record, or add a note here. Then hand them to a person or a coding agent." : "Hand them over with the picture to a person or a coding agent."), add);
        const sorted = e.flags.slice().sort((a, b) => a.t - b.t);
        el.append(h("div.rev-list", {}, sorted.map((f, i) => { const name = rec ? `at ${stamp(Time.shown(c, f.t))}` : `${i + 1}`, del = iconBtn("close", "Delete Note", () => re(x => x.flags = x.flags.filter(q => q.id !== f.id)), { size: 12 }); del.setAttribute("aria-label", `Delete Note ${name}`); return h("div.rev-row", {}, rec ? h("button.rev-pic", { type: "button", "aria-label": `Go to ${stamp(Time.shown(c, f.t))}`, onclick: () => this.seek(f.t) }, thumb(c, 70, 44, { t: f.t }), h("i", {}, stamp(Time.shown(c, f.t)))) : h("div.rev-pic", {}, thumb(c, 70, 44, { t: f.t })), field(f, "note", `Note ${name}`, { "data-ph": "What should people see here?", "data-line": f.id }, null, () => this.c === c && this.covering()), del); })), h("button.btn.full", { type: "button", onclick: () => { Clip.text(sorted.map((f, i) => `${i + 1}. ${rec ? stamp(Time.shown(c, f.t)) + " " : ""}${f.note}`).join("\n")); Toast.show("check", "Copied notes and close-ups. Paste them to your coding agent."); } }, "Copy for a Coding Agent"), add); },
    })[id](); return el;
  },
  listen() { let p = 0; const c = this.c; this.writing = setInterval(() => { p += .05; const m = $("[data-s=captions] .mini", this.insp); m?.style.setProperty("--p", p); m?.setAttribute("aria-valuenow", Math.min(100, Math.round(p * 100))); if (p >= 1) { clearInterval(this.writing); this.writing = null; if (this.c !== c) return; this.change(e => { e.caps = SPOKEN(c).map(w => ({ ...w })); e.capsOn = true; }); this.paintPanel(); this.timeline(); say("Captions written"); } }, calm() ? 5 : 80); this.paintPanel(); say("Listening"); },
  scanNow() { Tips.used("private"); const s = this.scan = { busy: true, found: [] }; this.paintPanel(); this.draw(); this.stop(); say("Reading"); s.timer = setTimeout(() => { if (this.scan !== s) return; const c = this.c, seen = new Map(), at = c.kind === "rec" ? Array.from({ length: Math.ceil(c.dur / 250) + 1 }, (_, i) => Math.min(i * 250, c.dur)) : [0]; for (const t of at) for (const w of Find.words(c, t)) if (w.tag && !seen.has(w.s)) seen.set(w.s, { ...w, x: w.x - 5, y: w.y - 2, w: w.w + 10, h: w.h + 4, on: true, born: t }); s.busy = false; s.found = [...seen.values()]; this.paintPanel(); this.draw(); say(s.found.length ? `${s.found.length} found` : "Nothing found"); }, calm() ? 50 : 1500); },
  coverNow() { const c = this.c, type = this.cover || "redact", list = this.scan.found.filter(b => b.on); this.change(e => { for (const b of list) e.marks.push({ id: uid(), type, x: b.x, y: b.y, w: b.w, h: b.h, ...(c.kind === "rec" ? { a: 0, b: c.dur, born: b.born, follow: true } : {}) }); }); this.scan = null; this.paintPanel(); this.draw(); this.timeline?.(); Toast.show("privacy", `Covered ${list.length}. Undo brings ${list.length > 1 ? "them" : "it"} back.`, { label: "Undo", go: () => this.undo() }); },
});
