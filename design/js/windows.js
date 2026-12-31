// Windows, settings, the first run and the menu bar.
"use strict";

const Win = {
  list: [], hidden: false, frames: {},
  make({ id, w, h: hh, title, cls = "", bar, body, onclose, y, fixed, min = [560, 380] }) {
    const was = this.list.find(q => q.id === id), opener = document.activeElement; if (Bar.name === "rest") Bar.hide(); if (was) { this.front(was); if (!was.el.contains(document.activeElement)) was.el.focus({ preventScroll: true }); return was; }
    // A window comes back where you left it.
    const f = this.frames[id] || {}; w = Math.min(f.w || w, Stage.W - 24); hh = Math.min(f.h || hh, Stage.H - 50); const win = { id, w, h: hh, title, onclose, fixed, opener, x: clamp(Math.round(f.x ?? (Stage.W - w) / 2), 80 - w, Stage.W - 80), y: clamp(Math.round(f.y ?? y ?? Math.max(38, (Stage.H - hh) / 2 + 6)), 34, Stage.H - 60) };
    const light = (ic, label, go) => h(`button${go ? "" : ".dim"}`, { type: "button", "aria-label": label, disabled: !go, onclick: go }, icon(ic, 9, 2.6));
    win.head = h("header.win-head", {}, h("div.lights", {}, light("close", "Close", () => this.close(win)), light("minus", "Minimize", fixed ? null : () => this.minimize(win)), light("plus", "Zoom", fixed ? null : () => this.zoom(win))), bar || h("div.win-title", {}, h("b", {}, title)));
    win.el = h(`section.win${cls ? "." + cls : ""}`, { role: "dialog", "aria-label": title, tabindex: "-1" }, win.head, body, fixed ? null : ["n", "e", "s", "w", "ne", "nw", "sw", "se"].map(d => h(`i.rz.${d}`, { "data-d": d })));
    win.put = () => { const t = win.el.style; t.translate = `${win.x}px ${win.y}px`; t.width = win.w + "px"; t.height = win.h + "px"; if (id !== "welcome") this.frames[id] = { x: win.x, y: win.y, ...(fixed ? {} : { w: win.w, h: win.h }) }; }; win.put();
    // Some of the title bar always stays on screen, so a window can't be lost.
    win.head.addEventListener("pointerdown", e => { if (e.target.closest("button,input,.seg,.search") || e.button) return; const o = { x: win.x, y: win.y, was: win.was }; drag(e, (p, { dx, dy, moved, cancelled }) => { if (!moved) return; if (cancelled) { Object.assign(win, o); return win.put(); } win.was = null; win.x = clamp(o.x + dx, 80 - win.w, Stage.W - 80); win.y = clamp(o.y + dy, 30, Stage.H - 52); win.put(); }); }); win.head.addEventListener("dblclick", e => { if (!fixed && !e.target.closest("button,input,.seg,.search")) this.zoom(win); });
    win.el.addEventListener("pointerdown", e => { this.front(win); const d = e.target.dataset?.d; if (!e.target.classList.contains("rz") || e.button) return; e.preventDefault(); const o = { x: win.x, y: win.y, w: win.w, h: win.h }; drag(e, (p, { dx, dy, moved, cancelled }) => { if (!moved) return; if (cancelled) { Object.assign(win, o); return win.put(); } win.was = null; if (d.includes("e")) win.w = Math.max(min[0], o.w + dx); if (d.includes("w")) { win.w = Math.max(min[0], o.w - dx); win.x = o.x + o.w - win.w; } if (d.includes("s")) win.h = Math.max(min[1], o.h + dy); if (d.includes("n")) { win.h = Math.max(min[1], Math.min(o.h - dy, o.y + o.h - 30)); win.y = o.y + o.h - win.h; } win.put(); }); }, true);
    $("#windows").append(win.el); this.list.push(win); this.front(win); if (this.hidden) this.showAll(); win.el.focus({ preventScroll: true }); return win;
  },
  glide(win, to) { Object.assign(win, to); if (!calm()) { win.el.classList.add("gliding"); setTimeout(() => win.el.classList.remove("gliding"), 600); } win.put(); },
  zoom(win) { const o = win.was; win.was = o ? null : { x: win.x, y: win.y, w: win.w, h: win.h }; this.glide(win, o || { x: 8, y: 38, w: Stage.W - 16, h: Stage.H - 46 }); },
  enter(win, from) { if (from) { const s = from.w / win.w; win.el.style.transformOrigin = "0 0"; move(win.el, [{ transform: `translate(${from.x - win.x}px,${from.y - win.y}px) scale(${s}, ${from.h / win.h})`, opacity: 0 }, { opacity: 1, offset: .3 }, { transform: "none", opacity: 1 }], "soft"); } else { win.el.style.transformOrigin = ""; move(win.el, [{ transform: "scale(.96) translateY(10px)", opacity: 0 }, { transform: "none", opacity: 1 }], "settle"); } },
  front(win) {
    const i = this.list.indexOf(win); if (i >= 0) { this.list.splice(i, 1); this.list.push(win); if (win.mini) { win.mini = false; win.el.inert = false; win.el.style.display = ""; win.el.getAnimations().forEach(a => a.cancel()); this.enter(win); } }
    const l = this.list.filter(q => !q.mini); l.forEach((q, n) => { q.el.style.zIndex = n + 1; q.el.classList.toggle("back", n < l.length - 1); }); MenuBar.sync();
  },
  /** Focus goes back to what opened the window, or on to the next one. */
  leave(win, held) { Pop.close(); if (Sheet.el && win.el.contains(Sheet.el)) Sheet.close(true); this.front(this.list.findLast(q => !q.mini)); if (!held) return; document.activeElement?.blur(); const o = win.opener; if (o?.isConnected && o !== document.body && !win.el.contains(o) && !o.closest("[inert]") && o.offsetParent) o.focus({ preventScroll: true }); else this.top?.el.focus({ preventScroll: true }); },
  holds: win => win.el.contains(document.activeElement) || document.activeElement === document.body,
  close(win) { const i = this.list.indexOf(win); if (i < 0) return; const held = this.holds(win); this.list.splice(i, 1); win.onclose?.(); win.el.inert = true; win.el.style.pointerEvents = "none"; if (!win.mini) win.el.animate([{ opacity: 1, transform: "none" }, { opacity: 0, transform: "scale(.97)" }], { duration: calm() ? 1 : 140, easing: "ease-in", fill: "both" }).finished.then(() => win.el.remove()); else win.el.remove(); this.leave(win, held); if (win.id === "editor") Select.rest(false); },
  /** Put aside, not closed. The Window menu and the menu bar icon bring it back. */
  minimize(win) { if (win.mini) return; const held = this.holds(win); win.mini = true; win.el.inert = true; if (win.id === "editor") Editor.stop(); win.el.animate([{ opacity: 1, transform: "none" }, { opacity: 0, transform: "translateY(60px) scale(.8)" }], { duration: calm() ? 1 : 180, easing: "ease-in", fill: "both" }).finished.then(() => { if (win.mini) win.el.style.display = "none"; }).catch(() => {}); this.leave(win, held); say(`${this.name(win)} minimized`); },
  /** Brought forward by name, so the keyboard goes there too. */
  show(win) { this.front(win); win.el.focus({ preventScroll: true }); },
  name: w => w.id === "editor" ? Editor.c.name : w.title,
  /** The screen changed size. Nothing is left outside it. */
  fit() { for (const w of this.list) { if (w.was) Object.assign(w, { x: 8, y: 38, w: Stage.W - 16, h: Stage.H - 46 }); w.w = Math.min(w.w, Stage.W - 16); w.h = Math.min(w.h, Stage.H - 46); w.x = clamp(w.x, 80 - w.w, Stage.W - 80); w.y = clamp(w.y, 30, Stage.H - 52); w.put(); } },
  get top() { return this.hidden ? null : this.list.findLast(q => !q.mini); }, get: id => Win.list.find(w => w.id === id),
  at(p) { return !this.hidden && this.list.find(w => !w.mini && p.x > w.x && p.y > w.y && p.x < w.x + w.w && p.y < w.y + w.h); },
  hideAll() { this.hidden = true; $("#windows").classList.add("away"); $("#windows").inert = true; MenuBar.sync(); },
  /** After a capture the first run steps aside. The editor comes back. */
  showAll(took) { if (took) for (const w of [...this.list]) if (w.id === "welcome") { this.list.splice(this.list.indexOf(w), 1); w.onclose?.(); w.el.remove(); } this.hidden = false; $("#windows").classList.remove("away"); $("#windows").inert = false; MenuBar.sync(); },
};
addEventListener("resize", () => requestAnimationFrame(() => Win.fit()));

/** A question that belongs to one window. It keeps the keyboard until it is answered. */
const Sheet = { open(host, body, label) { this.close(true); const back = document.activeElement, el = this.el = h("div.sheet-back", { onpointerdown: e => { if (e.target === el) this.close(); } }, h("div.sheet", { role: "alertdialog", "aria-modal": "true", "aria-label": label }, body)); this.back = back; host.append(el); fade(el, 0, 1, 140); move(el.firstChild, [{ transform: "translateY(-18px) scale(.97)" }, { transform: "none" }], "settle"); const tab = trap(el); this.off = Keys.push(k => { if (!el.isConnected) { this.close(true); return false; } if (k.k === "Esc") { this.close(); return true; } if (k.k === "Tab") return tab(k); return /[⌘⌃]/.test(k.m); }); }, close(now) { const el = this.el; if (!el) return; const held = el.contains(document.activeElement); this.el = null; this.off(); el.inert = true; now ? el.remove() : fade(el, 1, 0, 120).then(() => el.remove()); if (held && this.back?.isConnected) this.back.focus({ preventScroll: true }); },
  /** The safe button has the keyboard. */
  ask(host, title, text, yes, go, danger) { const no = button("Cancel", { onclick: () => this.close() }); this.open(host, h("div.sheet-in.ask", {}, h("b", {}, title), h("p", {}, text), h("div.sheet-foot", {}, no, button(yes, { kind: danger ? "danger" : "ink", onclick: () => { this.close(); go(); } }))), title); no.focus(); } };

// ---------------------------------------------------------------- settings
const Settings = {
  page: "general",
  pages: { general: ["settings", "General"], recording: ["video", "Recording"], shortcuts: ["keyboard", "Shortcuts"], saving: ["folder", "Saving"], access: ["privacy", "Permissions"] },
  shortcuts: [["capture", "Capture", "Picture or recording"], ["text", "Copy text", "Straight to dragging over words"], ["last", "Same area again", "No dragging"], ["stop", "Finish a recording", null], ["mark", "Mark a moment", "While recording"]],
  defaults: { capture: "⇧⌘1", text: "⇧⌘2", last: "⇧⌘6", stop: "⇧⌘Return", mark: "⇧⌘M" },
  open(page) { if (page) this.page = page; const old = Win.get("settings"); if (!old) { this.body = h("div.set"); this.bar = h("div"); } const w = this.win = Win.make({ id: "settings", w: 560, h: 420, title: "Settings", cls: "settings", fixed: true, body: this.body, bar: this.bar, y: Math.round(Stage.H * .16), onclose: () => this.stopRec?.() }); this.paint(!old); if (!old) Win.enter(w); if (w.el === document.activeElement) $(".pane.on", w.el).focus({ preventScroll: true }); },
  /** The row's title is the name of its control. */
  row: (t, d, c) => { if (c.matches?.(".switch,.seg")) c.setAttribute("aria-label", t); else if (c.matches?.(".popup,.btn,.rec-key")) c.setAttribute("aria-label", `${c.textContent}, ${t}`); return h("div.set-row", {}, h("div.grow", {}, h("b", {}, t), d && h("small", {}, d)), c); },
  group: (...r) => h("div.set-group", {}, r),
  paint(first) {
    if (!this.body?.isConnected) return; this.stopRec?.(); keep(this.win.el, () => this.fill(first));
  },
  fill(first) {
    const P = Prefs, R = this.row, G = this.group, T = (k, after) => toggle(P[k], v => { P[k] = v; after?.(v); }); const page = {
      general: () => [G(R("Copy captures right away", "Ready to paste the moment you take one", T("autocopy")), R("Adjust before taking a picture", "Keeps the handles after you drag, until you press Return", T("adjust"))), G(R("Hide desktop icons while capturing", null, T("hideIcons")), R("Hold back notifications while capturing", null, T("quiet"))), G(R("Peeking capybara", "Looks over the bar and keeps its light on while recording", T("capy", v => Bar.peek(v && (Rec.on || Select.on), Rec.on ? Rec.paused ? "nap" : "live" : "watch"))), R("Larger text", null, toggle(P.big > 1, v => { P.big = v ? 1.12 : 1; document.documentElement.style.setProperty("--big", P.big); this.paint(); })), R("Show tips", "At most one a day, after you did something the long way", T("tips")), R("Open at login", null, T("login")))],
      recording: () => [G(R("Frame rate", P.fps === 60 ? "Best for scrolling and motion" : "Smaller files, fine for slides", segmented([[30, "30 fps"], [60, "60 fps"]], P.fps, v => { P.fps = v; this.paint(); }, { small: true })), R("Microphone", null, popup(P.micName || "Built-in Microphone", () => ["Built-in Microphone", "USB Microphone", "Headphones"].map(m => ({ label: m, on: (P.micName || "Built-in Microphone") === m, go: () => { P.micName = m; this.paint(); } }))))), G(R("Show clicks", "A soft ring wherever you click. You can change it later.", T("clicks")), R("Show shortcuts you press", "Only shortcuts. What you type is never shown.", T("keys")))],
      shortcuts: () => { const same = Object.entries(this.defaults).every(([k, v]) => P.shortcuts[k] === v); return [G(...this.shortcuts.map(([k, t, d]) => R(t, d, this.recorder(k)))), h("button.btn", { type: "button", disabled: same, onclick: () => { P.shortcuts = { ...this.defaults }; this.paint(); $(".rec-key", this.body).focus({ preventScroll: true }); say("Shortcuts restored"); } }, "Restore Defaults")]; },
      saving: () => { const l = Caps.shown, kept = l.length ? `Now ${mb(l.reduce((n, c) => n + weight(c), 0))}.` : "Nothing kept now."; return [G(R("Save to", null, popup(P.folder, () => ["Desktop", "Downloads", "Movies"].map(f => ({ label: f, on: P.folder === f, go: () => { P.folder = f; Shelf.cards.forEach(c => Shelf.foot(c)); this.paint(); } })))), R("Recordings", "GIF is larger and has no sound", segmented([["MP4", "MP4"], ["GIF", "GIF"]], P.format, v => P.format = v, { small: true }))), G(R("Recent captures", `Kept for 7 days, up to 10 GB. ${kept}`, h("button.btn.small", { type: "button", disabled: !l.length, onclick: () => this.empty() }, "Delete All…")))]; },
      access: () => [G(...[["screen", "Screen recording", "To see what you capture"], ["mic", "Microphone", "For your voice"], ["cam", "Camera", "For the camera bubble"], ["keys", "Accessibility", "To show shortcuts and scroll for you"]].map(([k, t, d]) => R(t, d, Access.has[k] ? h("span.ok", {}, icon("check", 14, 2.4), "On") : button(k === "screen" ? "Turn On…" : "Turn On", { kind: "small", onclick: () => k === "screen" ? Access.guide() : Access.prompt(k) })))), h("p.set-note", {}, "Everything stays on this Mac. Reading text, finding private details and captions run here too.")],
    }[this.page]();
    const tabs = h("nav.panes", { role: "tablist" }, Object.entries(this.pages).map(([id, [ic, l]]) => h(`button.pane${id === this.page ? ".on" : ""}`, { type: "button", role: "tab", "data-id": id, "aria-selected": String(id === this.page), onclick: () => { this.page = id; this.paint(); } }, icon(ic, 20), l)));
    this.bar.replaceChildren(h("div.win-title", {}, h("b", {}, this.pages[this.page][1])), tabs); rove(tabs, () => $$(".pane", tabs), b => b.click());
    const box = h("div.set-page", { role: "tabpanel", "aria-label": this.pages[this.page][1] }, page); this.body.replaceChildren(box); const to = Math.min(Stage.H - 60, this.win.head.offsetHeight + box.offsetHeight); if (first === true) { this.win.h = to; this.win.put(); } else if (to !== this.win.h) Win.glide(this.win, { h: to }); if (first !== true) fade(box, .2, 1, 140);
  },
  empty() { const n = Caps.shown.length; Sheet.ask(this.win.el, "Delete all recent captures?", `${n === 1 ? "1 capture goes" : `All ${n} captures go`} for good. Files you saved stay where you saved them.`, "Delete All", () => { Caps.all = []; Act.undone = []; Shelf.clear(); Act.changed(); this.paint(); $(".pane.on", this.win.el).focus({ preventScroll: true }); say("Recent captures deleted"); }, true); },
  recorder(k) { const b = h("button.rec-key", { type: "button", onclick: () => this.record(b, k) }, keys2(Prefs.shortcuts[k])); return b; },
  /** Who has these keys already. The standard ones stay standard. */
  used(s, k) { const other = this.shortcuts.find(([j]) => j !== k && Prefs.shortcuts[j] === s); return other ? other[1] : ["⌘C", "⌘V", "⌘X", "⌘A", "⌘Z", "⇧⌘Z", "⌘S", "⇧⌘S", "⌘E", "⌘D", "⌘F", "⌘O", "⌘W", "⌘Q", "⌘H", "⌘M", "⌘,", "⌘0", "⌥⌘I"].includes(s) ? "Snipbara" : null; },
  record(b, k) {
    const was = this.stopRec; was?.(); if (was?.of === b) return; const small = () => $(".grow small", b.closest(".set-row")) || $(".grow", b.closest(".set-row")).appendChild(h("small")), before = $(".grow small", b.closest(".set-row"))?.textContent;
    const tell = text => { const s = small(); s.classList.add("bad"); s.textContent = text; say(text); };
    const end = () => { off(); removeEventListener("pointerdown", out, true); this.stopRec = null; b.classList.remove("on"); b.replaceChildren(keys2(Prefs.shortcuts[k])); const s = $(".grow small.bad", b.closest(".set-row") || b); if (s) { s.classList.remove("bad"); before ? s.textContent = before : s.remove(); } };
    const out = e => { if (!b.contains(e.target)) end(); };
    const off = Keys.push(q => {
      if (!b.isConnected) { end(); return false; } if (/^(Meta|Shift|Alt|Control)$/.test(q.k)) return true; if (q.k === "Esc") { end(); return true; } if (q.k === "Tab") { end(); return false; }
      if (!/[⌘⌃⌥]/.test(q.m)) { tell("Include ⌘, ⌥ or ⌃."); return true; } const s = q.all.replace("⌃", "⌘"), who = this.used(s, k); if (who) { tell(`${s.replace("Return", "⏎")} is taken by ${who}.`); return true; }
      Prefs.shortcuts[k] = s; end(); b.setAttribute("aria-label", `${s}, ${this.shortcuts.find(r => r[0] === k)[1]}`); this.paint(); return true;
    });
    addEventListener("pointerdown", out, true); (this.stopRec = end).of = b; b.classList.add("on"); b.replaceChildren("Type Shortcut"); say("Type the new shortcut. Escape cancels.");
  },
};
const keys2 = s => h("span.keys", {}, [...s.matchAll(/[⌃⌥⇧⌘]|[^⌃⌥⇧⌘]+/g)].map(m => keycap(m[0].replace("Return", "⏎"))));

// ---------------------------------------------------------------- permissions and the first run
const Access = {
  has: { screen: true, mic: true, cam: true, keys: true },
  /** From the Help menu it keeps what you have already allowed. */
  welcome(again) {
    const open = Win.get("welcome"); if (open) return Win.front(open); if (!again) this.has = { screen: false, mic: false, cam: false, keys: false }; this.step = 0; this.box = h("div.wel"); const w = Win.make({ id: "welcome", w: 560, h: 480, title: "Welcome", cls: "welcome", fixed: true, body: this.box, bar: h("span") }); Win.enter(w); this.paint();
  },
  paint() {
    if (!this.box?.isConnected) return; const held = Win.holds(Win.get("welcome")), dots = h("div.dots", { "aria-hidden": "true" }, [0, 1, 2].map(i => h(`i${i === this.step ? ".on" : ""}`))), to = n => () => { this.step = n; this.paint(); say(`Step ${n + 1} of 3. ${$("h1", this.box).textContent}`); };
    const back = () => button("Back", { kind: "big", onclick: to(this.step - 1) }), perm = k => this.has[k] ? h("span.ok", {}, icon("check", 14, 2.4), "On") : button("Allow", { kind: "small", onclick: () => this.prompt(k) });
    const steps = [() => [h("div.wel-capy", { html: CAPY }), h("h1", {}, "Show it, don’t explain it"), h("p", {}, "Take a picture or record your screen, trim it, and paste it where people talk. Nothing leaves this Mac unless you send it."), h("div.wel-go", {}, button("Get Started", { kind: "ink big", onclick: to(1) }))],
      () => [h("h1", {}, "Let Snipbara see your screen"), h("p", {}, "macOS asks this of every screen recorder. The rest can wait until you need it."), h("div.set-group.wel-list", {}, Settings.row("Screen recording", "Needed for every capture", this.has.screen ? h("span.ok", {}, icon("check", 14, 2.4), "On") : button("Turn On…", { kind: "ink small", onclick: () => this.guide() })), Settings.row("Microphone", "Only if you want your voice", perm("mic")), Settings.row("Camera", "Only if you want your face", perm("cam"))), h("div.wel-go", {}, back(), h(`button.btn.big${this.has.screen ? ".ink" : ""}`, { type: "button", disabled: !this.has.screen, onclick: to(2) }, "Continue"))],
      () => [h("h1", {}, "One shortcut to remember"), h("p", {}, "It opens the bar over whatever you are doing. Try it now."), h("div.wel-keys", {}, [...Prefs.shortcuts.capture].map(k => h("kbd", {}, k))), h("div.wel-go", {}, back(), h("button.btn.ink.big", { type: "button", onclick: () => { Win.close(Win.get("welcome")); Select.open({ mode: "pic", target: "area" }); } }, "Try It"), button("Later", { kind: "big", onclick: () => Win.close(Win.get("welcome")) }))]];
    const inner = h("div.wel-in", {}, steps[this.step]()); this.box.replaceChildren(inner, dots); inner.animate([{ opacity: 0, transform: "translateX(18px)" }, { opacity: 1, transform: "none" }], { duration: calm() ? 1 : 260, easing: EASE.quick.css }); if (held) land($(".btn.ink:not(:disabled)", inner));
  },
  /** A permission changed: every place that shows it says so. */
  changed() { this.paint(); Settings.paint(); },
  /** The system's own question, for microphone and camera. */
  prompt(k, then) {
    if ($(".alert-back")) return; const from = document.activeElement, answer = yes => { off(); el.remove(); if (yes) { this.has[k] = true; then?.(); this.changed(); } if (from?.isConnected) from.focus({ preventScroll: true }); else if (document.activeElement === document.body) (Win.get("settings") ? $(".pane.on") : Win.top?.el)?.focus({ preventScroll: true }); };
    const no = h("button.btn", { type: "button", onclick: () => answer(false) }, "Don’t Allow"), el = h("div.alert-back", {}, h("div.alert", { role: "alertdialog", "aria-modal": "true", "aria-labelledby": "alert-t", "aria-describedby": "alert-p" }, h("img", { src: "img/icon.png", width: 56, alt: "" }), h("b#alert-t", {}, `“Snipbara” would like to access the ${k === "mic" ? "microphone" : k === "cam" ? "camera" : "accessibility features"}.`), h("p#alert-p", {}, k === "mic" ? "To record your voice along with the screen." : k === "cam" ? "To show you in a corner of the recording." : "To show the shortcuts you press."), h("div", {}, no, h("button.btn", { type: "button", onclick: () => answer(true) }, "Allow"))));
    const tab = trap(el), off = Keys.push(q => { if (!el.isConnected) { off(); return false; } if (q.k === "Esc") { answer(false); return true; } if (q.k === "Tab") return tab(q); return /[⌘⌃]/.test(q.m); }); $("#root").append(el); move(el.firstChild, [{ transform: "scale(1.08)", opacity: 0 }, { transform: "none", opacity: 1 }], "quick"); no.focus();
  },
  /** A pretend System Settings with our helper beside the switch. */
  guide() {
    if ($("#sys")) return; this.pending = false; const from = document.activeElement, others = [["Harbor", "#0d857b", true], ["Browser", "#0a6fd0", false]]; let sw; const list = h("div.sys-list", {}, others.map(([n, c, on]) => h("div.sys-row", {}, h("i", { style: `background:${c}`, "aria-hidden": "true" }, n[0]), h("span.grow", {}, n), toggle(on, () => { }, n))), h("div.sys-row.us", {}, h("img", { src: "img/icon.png", width: 24, alt: "" }), h("span.grow", {}, "Snipbara"), sw = toggle(false, v => { this.pending = v; help.dataset.step = v ? "2" : "1"; words.textContent = v ? "Now reopen Snipbara, and that’s it" : "Turn on Snipbara in the list"; go.setAttribute("aria-disabled", String(!v)); v ? go.removeAttribute("data-tip") : go.dataset.tip = "Turn on Snipbara first"; say(words.textContent); }, "Snipbara")));
    const words = h("b", {}, "Turn on Snipbara in the list"), go = h("button.btn.ink", { type: "button", "aria-disabled": "true", "data-tip": "Turn on Snipbara first", onclick: () => finish() }, "Reopen"); const help = h("div.sys-help.glass", { "data-step": "1" }, h("img", { src: "img/icon.png", width: 34, alt: "" }), h("div.grow", {}, words, h("small", {}, "Not in the list? Add it with the + button.")), go); const pointer = h("div.sys-point", {}, h("i"));
    const shut = () => { off(); sys.inert = true; fade(sys, 1, 0, 160).then(() => sys.remove()); if (from?.isConnected) from.focus({ preventScroll: true }); };
    const sys = h("div#sys", { role: "dialog", "aria-label": "System Settings" }, h("div.sys-win", {}, h("aside", {}, h("div.lights", {}, h("button", { type: "button", "aria-label": "Close", onclick: () => shut() }, icon("close", 9, 2.6)), h("i"), h("i")), ["General", "Appearance", "Notifications", "Sound", "Privacy & Security"].map((n, i) => h(`span${i === 4 ? ".on" : ""}`, {}, n))), h("div.sys-main", {}, h("h4", {}, "Screen & System Audio Recording"), h("p", {}, "Allow the applications below to record the contents of your screen and audio."), list, h("div.sys-plus", { "aria-hidden": "true" }, "+", h("i"), "−"))), help); $("#root").append(sys); move(sys, [{ opacity: 0, transform: "translate(-50%,-46%) scale(.97)" }, { opacity: 1, transform: "translate(-50%,-50%)" }], "settle"); list.lastChild.append(pointer);
    const off = Keys.push(q => { if (!sys.isConnected) { off(); return false; } if (q.k === "Esc" || q.all.replace("⌃", "⌘") === "⌘W") { shut(); return true; } return false; }); sw.focus({ preventScroll: true });
    const finish = () => { if (!this.pending) { sw.animate([{ transform: "none" }, { transform: "translateX(-5px)" }, { transform: "translateX(4px)" }, { transform: "none" }], { duration: 260 }); return; } this.has.screen = true; shut(); const w = Win.get("welcome"); if (w) { w.el.style.visibility = "hidden"; setTimeout(() => { w.el.style.visibility = ""; Win.front(w); Win.enter(w); w.el.focus({ preventScroll: true }); this.changed(); }, 420); } else Settings.paint(); };
  },
};

// ---------------------------------------------------------------- the menu bar
const MenuBar = {
  init() { this.el = $("#menubar"); this.paint(); Keys.push(k => this.key(k)); setInterval(() => this.clock && (this.clock.textContent = this.now()), 10000); },
  now: () => new Date().toLocaleString("en", { weekday: "short", day: "numeric", month: "short", hour: "2-digit", minute: "2-digit", hour12: false }).replace(/,/g, ""),
  shown: s => s.replace("Return", "⏎"),
  /** Hide and minimize, and the arrows from one menu to the next. */
  key(k) {
    const z = k.all.replace("⌃", "⌘"), at = Pop.cur?.anchor, a = document.activeElement; if (Rec.on || Sheet.el || $(".alert-back")) return false;
    if (z === "⌘H" && this.ours) { Pop.close(); this.hide(); return true; } if (z === "⌘M" && Win.top && !Win.top.fixed) { Pop.close(); Win.minimize(Win.top); return true; }
    // Return and Space belong to the menu bar while the keyboard is in it, whatever is underneath.
    if (/^(Space|Return)$/.test(z) && a?.matches?.(".mbar .menu-item,.menubar-pop .menu-item")) { a.click(); return true; }
    if (/^(Space|Return|↓)$/.test(z) && !Pop.cur && a?.matches?.("button.mb-menu")) { this.pull(a); return true; }
    if (k.k === "←" || k.k === "→") { const open = at?.classList?.contains("mb-menu"), from = open ? at : a?.matches?.("button.mb-menu") && a; if (!from) return false; const l = $$("button.mb-menu", this.el), b = l[(l.indexOf(from) + (k.k === "←" ? -1 : 1) + l.length) % l.length]; l.forEach(x => x.tabIndex = x === b ? 0 : -1); b.focus(); if (open) this.pull(b); return true; }
    if (/[⌘⌃]/.test(k.m) && Pop.cur?.el.matches(".mbar,.menubar-pop")) Pop.close(); return false;
  },
  hide() { for (const w of [...Win.list]) Win.minimize(w); },
  pull(b) { Pop.open(b, menu(this.menus()[b.textContent]), { align: "start", gap: 4, cls: "mbar" }); },
  /** Everything a toolbar can do is in here too, and always in the same order. */
  menus() {
    const S = Prefs.shortcuts, K = this.shown, w = Win.top, ed = w?.id === "editor", c = ed ? Editor.c : null, rec = ed && c.kind === "rec", busy = Scroller.on, ptab = (id, l) => ({ label: l, on: ed && Prefs.inspector && Editor.tab === id, off: !ed || (id === "sound" && !rec), go: () => Editor.openTab(id) }), take = (mode, target) => Select.open({ mode, target }), past = ed && c.past.length;
    return {
      Snipbara: [{ label: "About Snipbara", go: () => this.about() }, "-", { label: "Settings…", key: "⌘,", go: () => Settings.open() }, "-", { label: "Hide Snipbara", key: "⌘H", go: () => this.hide() }, { label: "Quit Snipbara", key: "⌘Q", go: () => Toast.show("info", "It would quit here") }],
      File: [{ label: "Open…", key: "⌘O", go: () => App.openFile() }, { label: "Close Window", key: "⌘W", off: !w, go: () => Win.close(w) }, "-", { label: `Save to ${Prefs.folder}`, key: "⌘S", off: !c, go: () => Editor.saving() }, { label: "Save…", key: "⇧⌘S", off: !ed, go: () => Editor.exportPop(Editor.saveB) }, { label: "Share…", off: !c, go: () => Act.share(c, Editor.shareB) }],
      Edit: [{ label: "Undo", key: "⌘Z", off: !(past || Act.undone.length), go: () => past && !(Act.toast && Toast.el === Act.toast) ? Editor.undo() : Act.undo() }, { label: "Redo", key: "⇧⌘Z", off: !(ed && c.next.length), go: () => Editor.redo() }, "-", { label: "Cut", key: "⌘X", off: !rec || !!Editor.mark, go: () => Editor.cut() }, { label: "Copy", key: "⌘C", off: !c, go: () => Editor.copy() }, { label: "Duplicate", key: "⌘D", off: !(ed && Editor.mark), go: () => Editor.duplicate() }, { label: "Delete", key: "⌫", off: !(ed && Editor.mark), go: () => Editor.removeMark() }, { label: "Bring to Front", key: "⌘]", off: !(ed && Editor.mark), go: () => Editor.order(true) }, { label: "Send to Back", key: "⌘[", off: !(ed && Editor.mark), go: () => Editor.order(false) }, "-", { label: "Find…", key: "⌘F", off: !ed, go: () => Editor.openPanel("find") }],
      View: [{ label: ed && !Prefs.inspector ? "Show Inspector" : "Hide Inspector", key: "⌥⌘I", off: !ed, go: () => Editor.inspector(!Prefs.inspector) }, ptab("look", "Look"), ptab("sound", "Sound"), ptab("review", "Review")],
      Tools: Object.entries(TOOLS).flatMap(([id, t]) => [...(["arrow", "hide", "crop"].includes(id) ? ["-"] : []), { label: t.label, key: t.key, on: ed && Editor.group(Editor.tool) === id, off: !ed, go: () => Editor.setTool(id) }]),
      Capture: [{ label: "Take Picture", key: K(S.capture), off: busy, go: () => take("pic", "area") }, { label: "Record Screen", off: busy, go: () => take("rec", "area") }, "-", { label: "Capture Window", off: busy, go: () => take(Prefs.mode, "window") }, { label: "Capture Screen", off: busy, go: () => take(Prefs.mode, "screen") }, { label: "Scrolling Page", off: busy, go: () => take("pic", "scroll") }, { label: "Copy Text", key: K(S.text), off: busy, go: () => take("pic", "text") }, "-", { label: "Same Area Again", key: K(S.last), off: busy || !Prefs.lastArea, go: () => App.again() }, "-", { label: "Recent Captures", key: "⌘0", off: busy || !Caps.shown.length, go: () => Recents.open() }],
      Window: [{ label: "Minimize", key: "⌘M", off: !w || w.fixed, go: () => Win.minimize(w) }, { label: "Zoom", off: !w || w.fixed, go: () => Win.zoom(w) }, "-", ...Win.list.map(q => ({ label: Win.name(q), on: q === w, go: () => Win.show(q) })), ...(Pins.locked ? ["-", { label: "Unlock Pinned Pictures", go: () => Pins.unlock() }] : [])],
      Help: [{ label: "Snipbara Help", go: () => Toast.show("info", "Help would open here") }, { label: "Show the First Run Again", go: () => Access.welcome(true) }],
    };
  },
  about() { const w = Win.make({ id: "about", w: 280, h: 268, title: "About", cls: "about", fixed: true, bar: h("span"), body: h("div.about-in", {}, h("img", { src: "img/icon.png", width: 88 }), h("b", {}, "Snipbara"), h("small", {}, "Version 1.0"), h("small", {}, "Free and open source.")) }); Win.enter(w); },
  get ours() { return !!Win.top && !Rec.on; },
  sync() { if (this.el && this.ours !== this.was) this.paint(); },
  paint() {
    if (!this.el) return; const rec = Rec.on, ours = this.was = this.ours; this.item = rec ? h(`button.mb-rec${Rec.paused ? ".paused" : ""}`, { type: "button", "aria-label": "Stop Recording", "data-tip": "Stop", "data-key": MenuBar.shown(Prefs.shortcuts.stop), "data-side": "below", onclick: () => Rec.stop() }, h("i"), this.t = h("span", {}, stamp(Rec.ms))) : h("button.mb-item", { type: "button", role: "menuitem", "aria-label": "Snipbara", "aria-haspopup": "menu", "data-tip": "Snipbara", "data-side": "below", onclick: () => this.open() }, h("span", { html: `<svg viewBox="0 0 24 24" width="17" height="17" class="ico"><path d="M4 8V6.500A2.500 2.500 0 0 1 6.500 4H8M16 4h1.500A2.500 2.500 0 0 1 20 6.500V8M20 16v1.500a2.500 2.500 0 0 1-2.500 2.500H16M8 20H6.500A2.500 2.500 0 0 1 4 17.500V16"/><circle cx="12" cy="12" r="3.400" fill="currentColor" stroke="none"/></svg>` }));
    this.el.setAttribute("role", "menubar"); const names = ours ? Object.keys(this.menus()) : ["Browser", "File", "Edit", "View", "History", "Window", "Help"];
    this.el.replaceChildren(names.map((n, i) => ours ? h(`button.mb-menu${i ? "" : ".mb-app"}`, { type: "button", role: "menuitem", "aria-haspopup": "menu", tabindex: i ? "-1" : "0", onpointerdown: e => { e.preventDefault(); this.pull(e.currentTarget); }, onpointerenter: e => { const a = Pop.cur?.anchor; if (a?.classList?.contains("mb-menu") && a !== e.currentTarget) this.pull(e.currentTarget); } }, n) : h(`span.mb-menu${i ? "" : ".mb-app"}`, {}, n)), h("span.grow"), this.item, h("span.mb-sys", { html: `<svg viewBox="0 0 24 24" width="17" height="17" class="ico"><path d="M2.500 9.500a14 14 0 0 1 19 0M5.800 13a9 9 0 0 1 12.400 0M9 16.400a4.500 4.500 0 0 1 6 0"/></svg>` }), h("span.mb-bat", {}, h("i")), this.clock = h("span.mb-clock", {}, this.now()));
  },
  time(s) { if (this.t) this.t.textContent = s; },
  /** The icon on the right opens a plain menu, so arrows and Return work in it. */
  open() {
    const S = Prefs.shortcuts, K = this.shown, busy = Scroller.on, caps = Caps.shown.slice(0, 3), go = (mode, target) => Select.open({ mode, target }), tiny = c => thumb(c, 44, 28), put = Win.list.filter(q => q.mini);
    Pop.open(this.item, menu([{ label: "Take Picture", key: K(S.capture), off: busy, go: () => go("pic", "area") }, { label: "Record Screen", off: busy, go: () => go("rec", "area") }, { label: "Copy Text", key: K(S.text), off: busy, go: () => go("pic", "text") }, { label: "Same Area Again", key: K(S.last), off: busy || !Prefs.lastArea, go: () => App.again() }, ...(caps.length ? ["-", { title: "Recent" }, ...caps.map(c => ({ thumb: tiny(c), label: c.name, note: c.kind === "rec" ? stamp(Time.total(c)) : null, go: () => Act.edit(c) }))] : []), { label: caps.length ? "Show All" : "Recent Captures", key: "⌘0", off: busy || !caps.length, go: () => Recents.open() }, ...(put.length || Pins.locked ? ["-", ...put.map(q => ({ label: Win.name(q), note: "Minimized", go: () => Win.show(q) })), ...(Pins.locked ? [{ label: "Unlock Pinned Pictures", go: () => Pins.unlock() }] : [])] : []), "-", { label: "Settings…", key: "⌘,", go: () => Settings.open() }, "-", { label: "Quit Snipbara", key: "⌘Q", go: () => Toast.show("info", "It would quit here") }]), { cls: "menubar-pop", align: "center", gap: 4 });
  },
};
