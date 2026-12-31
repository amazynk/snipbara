// Taking pictures, recording, and capturing a page longer than the screen.
"use strict";

/** The prototype's own clipboard. The real one stays yours. */
const Clip = {
  cur: null, text(s) { this.cur = { text: s }; }, cap(c) { this.cur = { cap: c }; },
  paste() { const c = this.cur; if (!c) return false; if (c.cap) Clip.send(c.cap); else Scene.add({ type: "msg", text: c.text.replace(/\n/g, " ").slice(0, 60) }); return true; },
  send(c) { const f = frameOf(c.edit); Scene.add({ type: "msg", img: finished(c, Math.min(560, f.w), c.kind === "rec" ? c.edit.trim[0] + (c.edit.trim[1] - c.edit.trim[0]) * .72 : 0), video: c.kind === "rec" }); },
};

const Snap = {
  take(r, only, extra = {}) {
    const t = performance.now(), c = Caps.make({ kind: "pic", area: { ...r }, only, t, name: only ? { browser: "Browser", chat: "Harbor" }[only] : "Screen", ...extra });
    Snap.flash(r, only ? 16 : 2); Caps.add(c); if (Prefs.autocopy) { Clip.cap(c); c.copied = true; } Tips.took(c);
    setTimeout(() => { Shelf.land(c, r); Win.showAll(true); }, calm() ? 0 : 90); say(c.copied ? "Captured and copied" : "Captured"); return c;
  },
  flash(r, radius = 2) { const f = h("div.flash", { style: `left:${r.x}px;top:${r.y}px;width:${r.w}px;height:${r.h}px;border-radius:${radius}px` }); $("#root").append(f); fade(f, .85, 0, 340).then(() => f.remove()); },
};

const Rec = {
  on: false,
  init() {
    this.frame = h("div#frame", {}, ["nw", "ne", "se", "sw"].map(d => h("i." + d))); this.dim = h("div#recdim");
    this.ink = h("canvas#ink"); this.kc = h("div#livekeys"); this.cam = h("div#cam", { tabindex: "0", role: "group", "aria-label": "Camera. Arrows move it, plus and minus resize it." }, this.camC = h("canvas", { "aria-hidden": "true" }), this.camTools = h("div.cam-tools.glass"));
    $("#select-slot").before(this.dim, this.frame, this.ink); $("#select-slot").after(this.cam, this.kc);
    this.pos = { x: .97, y: .95, size: .26, shape: "circle", mirror: true };
    this.cam.addEventListener("pointerdown", e => { if (e.button || e.target.closest(".cam-tools")) return; e.preventDefault(); e.stopPropagation(); const o = Stage.box(this.camC), a = this.area, was = { ...this.pos }; this.cam.classList.add("held"); drag(e, (p, { dx, dy }) => { this.pos.x = clamp((o.x + dx - a.x) / Math.max(1, a.w - o.w), 0, 1); this.pos.y = clamp((o.y + dy - a.y) / Math.max(1, a.h - o.h), 0, 1); this.placeCam(); }, (p, { cancelled }) => { this.cam.classList.toggle("held", false); if (cancelled) { Object.assign(this.pos, was); return this.placeCam(true); } if (e.pointerType === "touch") { this.cam.classList.add("held"); clearTimeout(this.holdT); this.holdT = setTimeout(() => this.cam.classList.remove("held"), 4000); } const m = v => v < .16 ? .03 : v > .84 ? .97 : v; this.pos.x = m(this.pos.x); this.pos.y = m(this.pos.y); this.placeCam(true); }); });
    this.camTools.append(...[["circle", "ellipse", "Round"], ["square", "rectangle", "Square"], ["wide", "screen", "Wide"]].map(([s, i, l]) => iconBtn(i, l, () => { this.pos.shape = s; this.placeCam(true); this.camBtns(); }, { size: 15 })), h("hr"), iconBtn("minus", "Smaller", () => this.sizeCam(-.06), { size: 15 }), iconBtn("plus", "Larger", () => this.sizeCam(.06), { size: 15 }));
    // The keyboard's way to do what dragging does.
    this.cam.addEventListener("keydown", e => { if (e.metaKey || e.ctrlKey) return; const d = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key], s = { "+": .06, "=": .06, "-": -.06 }[e.key]; if (d) { const n = e.shiftKey ? .2 : .05; this.pos.x = clamp(this.pos.x + d[0] * n, 0, 1); this.pos.y = clamp(this.pos.y + d[1] * n, 0, 1); this.placeCam(true); } else if (s) this.sizeCam(s); else return; e.preventDefault(); e.stopPropagation(); });
    this.camBody = new Body({ x: 0, y: 0, w: 10, h: 10 }, v => { const s = this.cam.style; s.transform = `translate(${v.x}px,${v.y}px)`; s.width = v.w + "px"; s.height = v.h + "px"; });
    this.ink.addEventListener("pointerdown", e => this.draw(e));
  },
  brackets(r) {
    this.frame.classList.toggle("on", !!r); this.dim.classList.toggle("on", !!r); if (!r) return; const x = Math.max(6, r.x), y = Math.max(6, r.y);
    Object.assign(this.dim.style, { left: r.x + "px", top: r.y + "px", width: r.w + "px", height: r.h + "px" });
    // The corners stay on the screen when the area goes to its edge.
    Object.assign(this.frame.style, { left: x + "px", top: y + "px", width: Math.min(Stage.W - 6, r.x + r.w) - x + "px", height: Math.min(Stage.H - 6, r.y + r.h) - y + "px" });
  },

  // ------------------------------------------------------------ the camera
  preview(r) { this.area = r || this.area; const was = this.camOn; this.camOn = !!r; this.cam.classList.toggle("on", !!r); if (!r) return; this.placeCam(was); this.camBtns(); if (!was) this.camLoop(); },
  camBtns() {
    const b = $$("button", this.camTools); b.slice(0, 3).forEach((el, i) => { const on = ["circle", "square", "wide"][i] === this.pos.shape; el.classList.toggle("on", on); el.setAttribute("aria-pressed", String(on)); });
    b[3].setAttribute("aria-disabled", String(this.pos.size <= .16)); b[4].setAttribute("aria-disabled", String(this.pos.size >= .6));
  },
  sizeCam(by) { this.pos.size = clamp(this.pos.size + by, .16, .6); this.placeCam(true); this.camBtns(); },
  placeCam(soft) { const q = faceBox(this.pos, this.area); this.cam.dataset.shape = this.pos.shape; this.camTools.classList.toggle("under", q.y < 60); const half = this.camTools.offsetWidth / 2, mid = q.x + q.w / 2; this.camTools.style.marginLeft = Math.max(0, 8 + half - mid) - Math.max(0, mid + half + 8 - Stage.W) + "px"; this.camBody[soft ? "to" : "set"]({ x: q.x, y: q.y, w: q.w, h: q.h }); },
  camLoop() { if (!this.camOn) return; const w = this.camBody.v.w, hh = this.camBody.v.h, d = 2; if (this.camC.width !== Math.round(w * d) || this.camC.height !== Math.round(hh * d)) { this.camC.width = Math.round(w * d); this.camC.height = Math.round(hh * d); } const g = this.camC.getContext("2d"); g.setTransform(-d, 0, 0, d, this.camC.width, 0); paintFace(g, 0, 0, w, hh, performance.now(), this.on && Prefs.mic && !this.paused && this.talk() > .3); requestAnimationFrame(() => this.camLoop()); },
  talk(t = performance.now()) { const phrase = Math.sin(t / 830) + Math.sin(t / 1370); return phrase > -.35 ? .3 + Math.abs(Math.sin(t / 63) * Math.sin(t / 171)) * .7 : .05; },

  // ------------------------------------------------------------ recording
  get ms() { return (this.paused || performance.now()) - this.t0 - this.lost; },
  /** `out` lists what starts muted or hidden, when a recording starts over. `left` are the windows that stay out of it. */
  begin(r, only, out = [], left = []) {
    Object.assign(this, { on: true, area: r, only, left, t0: performance.now(), lost: 0, gaps: [], paused: 0, ptr: [], clicks: [], keyLog: [], flags: [], strokes: [], drawing: false, dead: false, was: { r, only, set: true, left }, mutes: Object.fromEntries(["mic", "sound", "camera"].map(k => [k, out.includes(k) ? [[0, Infinity]] : []])) });
    this.brackets(r); this.frame.classList.add("live"); document.body.classList.add("recording"); this.preview(Prefs.camera && !this.muted("camera") ? r : null); this.ink.width = Stage.W * 2; this.ink.height = Stage.H * 2; this.ink.style.width = Stage.W + "px"; this.ink.style.height = Stage.H + "px";
    const at = Desk.at || { x: r.x + r.w / 2, y: r.y + r.h / 2 }; this.ptr.push({ t: 0, x: at.x - r.x, y: at.y - r.y });
    this.move = e => { const p = Stage.pt(e); Desk.at = p; if (!this.paused) this.ptr.push({ t: this.ms, x: p.x - r.x, y: p.y - r.y }); }; this.press = e => { if (this.paused || e.target.closest?.("#bar,#cam,#dev,.pop,.toast,#menubar,.note-pop")) return; const p = Stage.pt(e); if (inside(p, r)) this.clicks.push({ t: this.ms, x: p.x - r.x, y: p.y - r.y }); };
    addEventListener("pointermove", this.move, true); addEventListener("pointerdown", this.press, true);
    this.off = Keys.push(k => { const z = k.all.replace("⌃", "⌘"), S = Prefs.shortcuts; if (z === S.stop) { this.stop(); return true; } if (z === S.mark) { this.mark(); return true; } if (k.typing) return false; if (k.k === "Esc") { if (this.drawing) this.pen(false); return true; } if (k.m && !/^(Meta|Shift|Alt|Control)$/.test(k.k) && !this.paused) { this.keyLog.push({ t: this.ms, s: k.all }); this.showKeys(k.all); return false; } return false; });
    Bar.avoid = r; this.paintBar(); Bar.peek(true, "live"); const names = Scene.layout(Stage.W, Stage.H).filter(w => left.includes(w.id)).map(w => w.app); Bar.hint(names.length ? `${names.join(", ")} and this bar stay out of the recording` : "This bar stays out of the recording"); setTimeout(() => this.on && !this.paused && !this.drawing && Bar.hint(), 2600); MenuBar.paint(); say("Recording"); this.loop();
  },
  showKeys(s) { if (!Prefs.keys) return; clearTimeout(this.kt); this.kc.replaceChildren(keys(s)); this.kc.style.left = this.area.x + this.area.w / 2 + "px"; this.kc.style.top = this.area.y + this.area.h - 74 + "px"; this.kc.classList.add("on"); this.kt = setTimeout(() => this.kc.classList.remove("on"), 1100); },
  muted(k) { return this.mutes[k].at(-1)?.[1] === Infinity; },
  /** Microphone, sound or camera, off and on again. What is off is not recorded at all, so it can't be brought back later. */
  mute(k) {
    const l = this.mutes[k], on = this.muted(k), t = this.ms; if (on) l.at(-1)[1] = t; else l.push([t, Infinity]);
    if (k === "camera") this.preview(on ? this.area : null); this.dress(k);
    say(k === "camera" ? `Camera ${on ? "shown" : "hidden"}` : `${k === "mic" ? "Microphone" : "Sound from this Mac"} ${on ? "on" : "muted"}`);
  },
  /** The level is also the mute button. */
  meter(k) { return this.dress(k, h("button.meter", { type: "button", "data-id": k, onclick: () => k === "mic" && this.dead ? this.builtIn() : this.mute(k) }, icon("mic", 15), h("span.bars", {}, [0, 1, 2, 3].map(() => h("i"))))); },
  /** On, off or unplugged. The button stays the same one, so nothing else on the bar moves or blinks. */
  dress(k, el = Bar.name === "live" && $(`[data-id=${k}]`, Bar.node)) {
    if (!el) return; const dead = k === "mic" && this.dead, off = dead || this.muted(k), name = k === "camera" ? `${off ? "Show" : "Hide"} Camera` : dead ? "Use Built-In Microphone" : `${off ? "Unmute" : "Mute"} ${k === "mic" ? "Microphone" : "Sound from This Mac"}`;
    el.classList.toggle("dead", dead); el.classList.toggle("off", off && !dead); el.dataset.tip = name; el.setAttribute("aria-label", name); $("svg", el).replaceWith(icon({ mic: "mic", sound: "sound", camera: "webcam" }[k] + (off ? "off" : ""), k === "camera" ? 18 : 15)); return el;
  },
  paintBar() {
    const n = h("div.pick.live"); this.timeEl = h("b.time", {}, stamp(this.ms)); this.meterMic = this.meterSys = null;
    n.append(h("span.lamp", {}, h("i")), this.timeEl); if (Prefs.mic) n.append(this.meterMic = this.meter("mic")); if (Prefs.sound) n.append(this.meterSys = this.meter("sound"));
    if (Prefs.camera) { const b = iconBtn("webcam", "Hide Camera", () => this.mute("camera")); b.dataset.id = "camera"; n.append(this.dress("camera", b)); }
    const pause = this.paused ? h("button.btn", { type: "button", onclick: () => this.pause() }, h("i.reddot"), h("span", {}, "Continue")) : iconBtn("pause", "Pause", () => this.pause()); pause.dataset.id = "pause";
    n.append(h("hr"), pause, iconBtn("flag", "Mark This Moment", () => this.mark(), { key: Prefs.shortcuts.mark.replace("Return", "⏎") }), iconBtn("pen", "Draw on the Screen", () => this.pen(!this.drawing), { on: this.drawing }), iconBtn("reset", "Start Over", () => this.askRestart()),
      h("button.btn.go.stop", { type: "button", "data-tip": "Stop", "data-key": Prefs.shortcuts.stop.replace("Return", "⏎"), onclick: () => this.stop() }, h("i.sq"), h("span", {}, "Stop")));
    n.classList.toggle("paused", !!this.paused); Bar.show("live", n);
  },
  /** What the hint says follows what is going on. */
  hint() { Bar.hint(...(this.drawing ? ["Draw on the screen. It fades after a moment.", "|Esc", "stops drawing"] : this.paused ? ["Paused. Nothing is recorded until you continue."] : [])); },
  pause() { const now = performance.now(); if (this.paused) { this.lost += now - this.paused; this.gaps.push([this.paused, now]); this.paused = 0; } else this.paused = now; document.body.classList.toggle("paused", !!this.paused); this.paintBar(); Bar.peek(true, this.paused ? "nap" : "live"); this.hint(); MenuBar.paint(); say(this.paused ? "Paused" : "Recording"); },
  mark() {
    if (!this.on) return; const f = { id: uid(), t: this.ms, note: "" }; this.flags.push(f); this.noted?.(); Bar.hint(); const from = document.activeElement;
    // A second mark keeps the note that was being typed for the first.
    const done = this.noted = () => { if (this.noted !== done) return; this.noted = null; clearTimeout(auto); f.note = inp.value.trim(); const had = el.contains(document.activeElement); el.dataset.gone = "1"; if (had) from?.isConnected ? from.focus({ preventScroll: true }) : inp.blur(); el.animate([{ opacity: 1 }, { opacity: 0, transform: "translate(-50%, 10px)" }], { duration: calm() ? 1 : 150, fill: "both" }).finished.then(() => el.remove()); if (this.on) this.hint(); Toast.place(); };
    const inp = h("input", { placeholder: "What should people see here?", "aria-label": "Note for this moment", maxLength: 90, onkeydown: e => { clearTimeout(auto); if (e.key === "Enter" || e.key === "Escape") { if (e.key === "Escape") inp.value = ""; e.stopPropagation(); e.preventDefault(); done(); } } });
    const el = h("div.note-pop.glass", {}, h("span.flagged", {}, icon("flag", 14), `Marked ${stamp(f.t)}`), inp, h("kbd", {}, "⏎")); $("#root").append(el); el.style.left = Bar.b.t.x + "px"; el.style.top = Math.max(38, Bar.b.t.y - Bar.b.t.h - 74) + "px"; move(el, [{ opacity: 0, transform: "translate(-50%, 16px) scale(.96)" }, { opacity: 1, transform: "translate(-50%, 0)" }], "settle"); inp.focus(); const auto = setTimeout(done, 5000); say(`Marked ${stamp(f.t)}`); Toast.place();
  },
  pen(on) { this.drawing = on; this.ink.classList.toggle("on", on); this.paintBar(); this.hint(); },
  draw(e) { if (e.button) return; e.preventDefault(); const a = this.area, s = { a: this.ms, pts: [] }, at = p => s.pts.push([p.x - a.x, p.y - a.y]); at(Stage.pt(e)); this.strokes.push(s); drag(e, at, (p, { cancelled }) => { if (cancelled) this.strokes.splice(this.strokes.indexOf(s), 1); else { s.b = this.ms + 2600; s.done = performance.now(); } }); },
  askRestart() {
    if (this.ms < 2500) return this.restart(); if (this.asked) return; const was = this.paused; if (!was) this.pause();
    const q = `Throw away ${stamp(this.ms)} of recording?`, over = h("button.btn.danger", { type: "button", onclick: () => this.restart() }, "Start Over"), stay = h("button.btn.ink", { type: "button", onclick: () => back() }, "Keep It");
    const back = () => { this.asked(); if (!was) this.pause(); else { this.paintBar(); this.hint(); } $('[aria-label="Start Over"]', Bar.node)?.focus({ preventScroll: true, focusVisible: false }); };
    const node = h("div.pick.tight", { role: "alertdialog", "aria-label": q }, h("span.say", {}, q), over, stay); Bar.show("ask", node); Bar.hint(); stay.focus({ preventScroll: true }); say(q);
    const inside = trap(node), off = Keys.push(k => { if (k.k === "Esc") { back(); return true; } if (k.k === "Return" && !k.m) { (document.activeElement === over ? over : stay).click(); return true; } return inside(k); });
    this.asked = () => { this.asked = null; off(); };
  },
  restart() { const { area, only, was, left } = this, out = Object.keys(this.mutes).filter(k => this.muted(k)); this.end(); Count.run(3, area).then(ok => { if (ok) this.begin(area, only, out, left); else if (ok === false) { Rec.preview(null); Select.back({ ...was, r: area, only }); } }); },
  lose() { if (!this.on || !Prefs.mic) return; this.dead = true; this.dress("mic"); Toast.show("micoff", "The microphone was unplugged. Still recording the screen.", { label: "Use Built-In", go: () => this.builtIn(), ms: 9000, tone: "warn" }); },
  builtIn() { if (!this.on) return; this.dead = false; this.dress("mic"); Toast.show("mic", "Using the built-in microphone"); },
  loop() {
    if (!this.on) return; requestAnimationFrame(() => this.loop()); if (Bar.name === "live") { const s = stamp(this.ms); if (this.timeEl.textContent !== s) { this.timeEl.textContent = s; MenuBar.time(s); } const lv = (el, v) => el?.isConnected && $$("i", el).forEach((b, i) => b.style.transform = `scaleY(${clamp(v * (1.25 - Math.abs(i - 1.5) * .32) + Math.sin(performance.now() / 80 + i * 2) * .06, .14, 1)})`); const z = this.paused ? 0 : 1; lv(this.meterMic, this.dead || this.muted("mic") ? 0 : z * this.talk()); lv(this.meterSys, this.muted("sound") ? 0 : z * (.3 + Math.abs(Math.sin(performance.now() / 240)) * .4)); }
    const live = this.strokes.filter(s => !s.done || performance.now() - s.done < 2900); if (live.length || this.inkDirty) { const g = this.ink.getContext("2d"); g.setTransform(2, 0, 0, 2, 0, 0); g.clearRect(0, 0, Stage.W, Stage.H); g.translate(this.area.x, this.area.y); for (const s of live) { g.globalAlpha = s.done ? clamp((2900 - (performance.now() - s.done)) / 400, 0, 1) : 1; paintMark(g, { type: "pen", size: 1, color: COLORS[0], pts: s.pts }, null, 2, this.area); } g.globalAlpha = 1; this.inkDirty = live.length > 0; }
  },
  end() { this.on = false; this.off?.(); this.asked?.(); this.noted = null; Bar.avoid = null; if (this.dead) Toast.close(); removeEventListener("pointermove", this.move, true); removeEventListener("pointerdown", this.press, true); document.body.classList.remove("recording", "paused"); this.frame.classList.remove("live"); this.brackets(null); this.ink.classList.remove("on"); this.ink.getContext("2d").clearRect(0, 0, 1e4, 1e4); this.kc.classList.remove("on"); $(".note-pop")?.remove(); this.preview(null); MenuBar.paint(); },
  stop() {
    if (!this.on) return; this.noted?.(); if (this.paused) { this.gaps.push([this.paused, performance.now()]); this.lost += performance.now() - this.paused; this.paused = 0; }
    const dur = Math.max(600, this.ms), before = t => this.gaps.reduce((n, [a, b]) => n + Math.max(0, Math.min(t, b) - a), 0), a = this.area, had = k => Prefs[k] && !this.mutes[k].some(([a, b]) => a < 1 && b === Infinity);
    const c = Caps.make({ kind: "rec", area: { ...a }, only: this.only, left: this.left, t0: this.t0, dur, log: Scene.log.map(e => ({ ...e, t: e.t - before(e.t) })), ptr: this.ptr, clicks: this.clicks, keys: Prefs.keys ? this.keyLog : [], flags: this.flags, mic: had("mic"), sys: had("sound"), cam: had("camera") ? { ...this.pos } : null, quiet: { mic: this.mutes.mic, sys: this.mutes.sound }, unseen: this.mutes.camera, name: this.only ? { browser: "Browser", chat: "Harbor" }[this.only] : "Screen" });
    c.edit.marks = this.strokes.filter(s => s.pts.length > 1).map(s => ({ id: uid(), type: "pen", color: COLORS[0], size: 1, pts: s.pts, a: s.a, b: Math.min(dur, s.b || dur), born: s.a }));
    this.end(); Caps.add(c); c.busy = performance.now(); const n = h("div.pick.tight", {}, h("span.done-tick", {}, icon("check", 16, 2.4)), h("span.say", {}, `Recorded ${stamp(dur)}`)); Bar.show("done", n); Bar.peek(true, "happy"); Bar.hint(); say(`Recorded ${stamp(dur)}`); setTimeout(() => { if (Bar.name === "done") Bar.hide(); Win.showAll(true); }, calm() ? 400 : 950); setTimeout(() => Shelf.land(c, a), 60); Tips.took(c);
  },
};

/** A page longer than the screen. You scroll, it stitches. */
const Scroller = {
  begin(r, was) {
    Tips.used("scroll"); this.was = was; const [b] = Scene.layout(Stage.W, Stage.H), v = Scene.view(b); this.r = v; this.from = Desk.scroll; this.to = this.from + v.h; this.auto = false; this.on = true; this.last = Desk.scroll; this.warn = false; Rec.brackets(v); Bar.avoid = v; Bar.peek(true, "watch");
    this.strip = h("div#strip", {}, h("div.strip-in", {}, this.sc = h("canvas"), this.sv = h("i.strip-view"))); $("#root").append(this.strip); this.strip.style.left = Math.min(v.x + v.w + 18, Stage.W - 128) + "px"; this.strip.style.top = v.y + "px"; move(this.strip, [{ opacity: 0, transform: "translateX(-16px)" }, { opacity: 1, transform: "none" }], "settle");
    this.count = h("b.time", {}); const n = h("div.pick.live", {}, h("span.say", {}, "Scroll the page"), this.count, h("hr"), this.autoB = h("button.btn", { type: "button", onclick: () => { this.auto = !this.auto; this.autoB.replaceChildren(icon(this.auto ? "pause" : "scroll", 15), h("span", {}, this.auto ? "Stop Scrolling" : "Scroll for Me")); } }, icon("scroll", 15), h("span", {}, "Scroll for Me")), h("button.btn.go.ink", { type: "button", onclick: () => this.done() }, h("span", {}, "Done"), h("kbd", {}, "⏎")), iconBtn("close", "Cancel", () => this.cancel(), { key: "Esc", size: 16, kind: "round" })); Bar.show("scroll", n); Bar.hint("Take your time. Everything you scroll past is kept.");
    say("Scroll the page"); this.off = Keys.push(k => { if (k.k === "Return") { this.done(); return true; } if (k.k === "Esc") { this.cancel(); return true; } if (k.k === "Space" && k.e.target.matches?.("button:focus-visible")) return false; if (k.k === "↓" || k.k === "Space") { Desk.scrollBy(k.k === "↓" ? 60 : 260); return true; } }); this.loop();
  },
  loop() {
    if (!this.on) return; requestAnimationFrame(() => this.loop()); if (this.auto && !Desk.scrollBy(7)) { this.auto = false; this.autoB.disabled = true; this.autoB.replaceChildren(icon("check", 15), h("span", {}, "That’s the End")); say("That’s the end"); }
    const y = Desk.scroll, jump = y > this.to - 40; if (jump) { if (!this.warn) { this.warn = true; Bar.el.classList.add("warn"); Bar.hint("That was too fast. Scroll back up a little until it catches up."); say(Bar.hintEl.textContent); } } else { if (this.warn) { this.warn = false; Bar.el.classList.remove("warn"); Bar.hint("Got it. Keep going."); say("Got it. Keep going."); } this.to = Math.max(this.to, y + this.r.h); }
    const hh = this.to - this.from; this.count.textContent = `${Math.round(hh * 2).toLocaleString("en")} px`; const w = 92, k = w / this.r.w, tall = hh * k, room = this.r.h - 12; if (this.drawn !== hh) { this.drawn = hh; const d = 2; this.sc.width = w * d; this.sc.height = Math.max(1, tall * d); this.sc.style.height = tall + "px"; const g = this.sc.getContext("2d"); g.setTransform(k * d, 0, 0, k * d, 0, -this.from * k * d); const t = performance.now(); Scene.page(g, { x: 0, y: 0, w: this.r.w, h: this.to }, 0, Scene.state(Scene.log, t), t); this.strip.style.height = Math.min(room, tall) + "px"; } this.strip.firstChild.style.transform = `translateY(${-Math.max(0, tall - room)}px)`; Object.assign(this.sv.style, { top: (y - this.from) * k + "px", height: this.r.h * k + "px" });
  },
  /** Back to choosing, from where scrolling was started. */
  cancel() { this.stop(true); if (this.was) Select.back(this.was); },
  stop(cancel) { if (!this.on) return; this.on = false; this.off(); Bar.avoid = null; Rec.brackets(null); Bar.el.classList.remove("warn"); Bar.hide(); const s = this.strip; fade(s, 1, 0, 160).then(() => s.remove()); this.drawn = null; if (cancel) Win.showAll(); },
  done() { const r = this.r, hh = this.to - this.from; this.stop(); Snap.take(r, null, { area: { x: 0, y: 0, w: r.w, h: hh }, long: true, from: this.from, name: "Page" }); },
};
