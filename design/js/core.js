// Small helpers every part of the prototype shares. No libraries.
"use strict";

const $ = (s, r = document) => r.querySelector(s);
const $$ = (s, r = document) => [...r.querySelectorAll(s)];
const clamp = (v, a, b) => Math.max(a, Math.min(b, v));
const lerp = (a, b, t) => a + (b - a) * t;
const uid = (() => { let n = 0; return () => "i" + ++n; })();
const clone = v => structuredClone(v);

// Lists and gaps are fine wherever children go.
for (const m of ["append", "replaceChildren"]) { const plain = Element.prototype[m]; Element.prototype[m] = function (...kids) { return plain.apply(this, kids.flat(9).filter(k => k != null && k !== false)); }; }

/** h("button.btn.ink#go", {onclick}, "Label") */
function h(tag, props, ...kids) {
  if (props instanceof Node || typeof props === "string" || Array.isArray(props)) { kids.unshift(props); props = null; }
  const [, name = "div", rest = ""] = tag.match(/^([a-z0-9]*)(.*)$/i);
  const el = document.createElement(name || "div");
  for (const [, k, v] of rest.matchAll(/([.#])([\w-]+)/g)) k === "." ? el.classList.add(v) : (el.id = v);
  for (const [k, v] of Object.entries(props || {})) {
    if (v == null || v === false) continue;
    if (k.startsWith("on")) el.addEventListener(k.slice(2), v);
    else if (k === "html") el.innerHTML = v;
    else if (k === "style") el.style.cssText = v;
    else if (k in el && typeof v !== "string") el[k] = v;
    else el.setAttribute(k, v === true ? "" : v);
  }
  for (const kid of kids.flat(9)) if (kid != null && kid !== false) el.append(kid);
  return el;
}

function icon(name, size = 18, stroke = 1.7) {
  const el = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  el.setAttribute("viewBox", "0 0 24 24");
  el.setAttribute("width", size); el.setAttribute("height", size);
  el.setAttribute("class", "ico"); el.setAttribute("aria-hidden", "true");
  el.style.strokeWidth = stroke * 24 / (size + 6) * 1.0;
  const solid = name === "stop" || name === "dot" || name === "play" || name === "pause" || name === "more";
  el.innerHTML = `<path d="${ICONS[name] || ""}"${solid ? ' fill="currentColor"' : ""}/>`;
  return el;
}

const keycap = s => h("kbd", {}, s);
/** "⇧⌘1" as one quiet run of caps */
const keys = s => h("span.keys", {}, [...s].map(c => keycap(c)));

// ---------------------------------------------------------------- the stage
// The pretend desktop has its own size. Small browser windows shrink it.
const Stage = {
  W: 1440, H: 900, k: 1,
  fit() {
    const vw = innerWidth - (Check.on ? Check.W : 0), vh = innerHeight;
    this.k = Math.min(1, vw / 1040, vh / 700);
    this.W = Math.round(vw / this.k); this.H = Math.round(vh / this.k);
    const r = $("#root");
    r.style.width = this.W + "px"; r.style.height = this.H + "px";
    r.style.transform = this.k === 1 ? "" : `scale(${this.k})`;
  },
  pt(e) { return { x: e.clientX / this.k, y: e.clientY / this.k }; },
  box(el) {
    const b = el.getBoundingClientRect(), k = this.k;
    return { x: b.left / k, y: b.top / k, w: b.width / k, h: b.height / k };
  },
  get dpr() { return Math.min(3, devicePixelRatio * Math.max(this.k, .75)); },
};

const inside = (p, r) => r && p.x >= r.x && p.y >= r.y && p.x <= r.x + r.w && p.y <= r.y + r.h;

// ---------------------------------------------------------------- motion
// Four feelings: quick for replies, settle for things that move, soft for a
// gentler trip and bouncy for what pops up.
const calm = () => matchMedia("(prefers-reduced-motion: reduce)").matches || document.documentElement.dataset.motion === "less";
const FEEL = { quick: { k: 700, c: 46 }, settle: { k: 380, c: 32 }, soft: { k: 210, c: 25 }, bouncy: { k: 420, c: 25 } };

function linearSpring({ k, c }, n = 48) {
  // Sample a damped spring from 0 to 1 for CSS.
  let x = 0, v = 0, t = 0; const dt = 1 / 480, pts = [];
  while (t < 1.4) { v += (k * (1 - x) - c * v) * dt; x += v * dt; t += dt; pts.push(x); if (Math.abs(1 - x) < .0015 && Math.abs(v) < .02) break; }
  const out = []; for (let i = 0; i <= n; i++) out.push((pts[Math.round(i / n * (pts.length - 1))]).toFixed(4));
  out[0] = "0"; out[n] = "1";
  return { css: `linear(${out.join(",")})`, ms: Math.round(t * 1000) };
}
const EASE = Object.fromEntries(Object.entries(FEEL).map(([n, f]) => [n, linearSpring(f)]));
for (const [n, e] of Object.entries(EASE)) {
  document.documentElement.style.setProperty(`--e-${n}`, e.css);
  document.documentElement.style.setProperty(`--t-${n}`, e.ms + "ms");
}

/** Web Animations with one of our feelings. Returns when it is over. */
function move(el, frames, feel = "settle", opts = {}) {
  const e = EASE[feel] || EASE.settle;
  const a = el.animate(frames, { duration: calm() ? 1 : e.ms, easing: e.css, fill: "both", ...opts });
  return a.finished.then(() => { if (!opts.keep) { try { a.commitStyles(); } catch {} a.cancel(); } }).catch(() => {});
}
const fade = (el, from, to, ms = 160, delay = 0) =>
  el.animate([{ opacity: from }, { opacity: to }], { duration: calm() ? 1 : ms, delay, easing: "ease-out", fill: "both" }).finished.catch(() => {});

/** Numbers that follow springs, for anything that can change its mind halfway. */
class Body {
  static live = new Set();
  constructor(vals, draw) { this.v = { ...vals }; this.t = { ...vals }; this.s = {}; this.draw = draw; for (const k in vals) this.s[k] = 0; }
  set(vals) { Object.assign(this.v, vals); Object.assign(this.t, vals); for (const k in vals) this.s[k] = 0; this.draw(this.v); return this; }
  to(vals, feel = "settle") {
    Object.assign(this.t, vals); this.f = FEEL[feel] || feel;
    if (calm()) return this.set(this.t), this;
    Body.live.add(this); Body.run(); return this;
  }
  get still() { return !Body.live.has(this); }
  step(dt) {
    const { k, c } = this.f; let busy = false;
    for (const n in this.t) {
      const d = this.t[n] - this.v[n];
      this.s[n] += (k * d - c * this.s[n]) * dt; this.v[n] += this.s[n] * dt;
      const fine = n === "o" || n === "s" || n === "r" ? .002 : .05;
      if (Math.abs(d) > fine || Math.abs(this.s[n]) > fine * 10) busy = true;
    }
    return busy;
  }
  static run() {
    if (this.on) return; this.on = true; let last = performance.now();
    const tick = now => {
      let left = Math.min(.05, (now - last) / 1000); last = now;
      const n = Math.max(1, Math.ceil(left / .004)), dt = left / n;
      for (const b of [...this.live]) {
        let busy = true; for (let i = 0; i < n; i++) busy = b.step(dt);
        if (!busy) { Object.assign(b.v, b.t); this.live.delete(b); }
        b.draw(b.v); if (!busy) { const f = b.rest; b.rest = null; f && f(); }
      }
      if (this.live.size) requestAnimationFrame(tick); else this.on = false;
    };
    requestAnimationFrame(tick);
  }
}

/** Follow a drag until it ends. Esc puts it back: a last move to where it began, then the end with `cancelled`. */
function drag(e, onmove, onend) {
  const start = Stage.pt(e); let moved = false;
  const stop = () => { removeEventListener("pointermove", m, true); removeEventListener("pointerup", u, true); removeEventListener("pointercancel", x, true); off(); };
  const m = ev => { const p = Stage.pt(ev); if (Math.hypot(p.x - start.x, p.y - start.y) > 2) moved = true; onmove(p, { dx: p.x - start.x, dy: p.y - start.y, e: ev, moved }); };
  const u = ev => { stop(); onend && onend(Stage.pt(ev), { moved, e: ev, dx: Stage.pt(ev).x - start.x, dy: Stage.pt(ev).y - start.y }); };
  const x = ev => { stop(); if (moved) onmove(start, { dx: 0, dy: 0, e: ev || e, moved, cancelled: true }); onend && onend(start, { moved, e: ev || e, dx: 0, dy: 0, cancelled: true }); };
  const off = Keys.push(k => k.k === "Esc" && moved && (x(), true));
  addEventListener("pointermove", m, true); addEventListener("pointerup", u, true); addEventListener("pointercancel", x, true);
}

// ---------------------------------------------------------------- keyboard
// The newest layer hears a key first. A layer returns true to keep it.
const Keys = {
  layers: [],
  push(fn) { this.layers.push(fn); return () => { const i = this.layers.indexOf(fn); if (i >= 0) this.layers.splice(i, 1); }; },
  name(e) {
    const m = (e.ctrlKey ? "⌃" : "") + (e.altKey ? "⌥" : "") + (e.shiftKey ? "⇧" : "") + (e.metaKey ? "⌘" : "");
    let k = e.key;
    if (e.code.startsWith("Digit")) k = e.code.slice(5);
    else if (e.code.startsWith("Key")) k = e.code.slice(3);
    else k = ({ " ": "Space", ArrowLeft: "←", ArrowRight: "→", ArrowUp: "↑", ArrowDown: "↓", Escape: "Esc", Enter: "Return", Backspace: "Delete" })[k] || k;
    return { m, k, all: m + k };
  },
};
addEventListener("keydown", e => {
  const typing = e.target.closest?.("input,textarea,[contenteditable=true]");
  const key = Keys.name(e); key.typing = !!typing; key.e = e;
  for (const fn of [...Keys.layers].reverse()) if (fn(key)) { e.preventDefault(); e.stopPropagation(); return; }
}, true);

const FOCUS = "button:not(:disabled):not([tabindex='-1']),input:not(:disabled),textarea,[tabindex='0'],[contenteditable=true]";
const reachable = el => $$(FOCUS, el).filter(e => e.offsetParent && getComputedStyle(e).visibility === "visible");
/** Keep Tab inside a sheet or alert. Give it to Keys.push. */
const trap = el => k => { if (k.k !== "Tab") return false; const l = reachable(el), i = l.indexOf(document.activeElement); if (l.length) l[(i + (k.e.shiftKey ? -1 : 1) + l.length) % l.length].focus(); return true; };
/** Give something the keyboard. The ring shows only when a key was the last thing used, as on a Mac. */
let lastKey = false; addEventListener("keydown", () => lastKey = true, true); addEventListener("pointerdown", () => lastKey = false, true);
const land = el => el?.focus({ preventScroll: true, focusVisible: lastKey });
/** Repaint something without losing the keyboard's place in it. */
const keep = (root, paint) => {
  const e = document.activeElement, on = root?.contains(e) && e !== root, name = on && (e.getAttribute("aria-label") || e.textContent), i = on ? reachable(root).indexOf(e) : -1; paint();
  if (on && !root.contains(document.activeElement)) { const l = reachable(root); (l.find(n => (n.getAttribute("aria-label") || n.textContent) === name) || l[Math.min(i, l.length - 1)])?.focus({ preventScroll: true }); }
};
/** Arrow keys inside a group of buttons. Tab then stops at the group once. */
function rove(el, items, pick) {
  const paint = () => { const l = items(), on = l.find(b => b.matches("[aria-checked=true],[aria-selected=true]")) || l[0]; l.forEach(b => b.tabIndex = b === on ? 0 : -1); };
  el.addEventListener("keydown", e => {
    const l = items().filter(b => !b.disabled), i = l.indexOf(document.activeElement); if (i < 0 || e.metaKey || e.ctrlKey || e.altKey) return;
    const to = { ArrowRight: i + 1, ArrowDown: i + 1, ArrowLeft: i - 1, ArrowUp: i - 1, Home: 0, End: l.length - 1 }[e.key]; if (to === undefined) return;
    e.preventDefault(); e.stopPropagation(); const b = l[(to + l.length) % l.length]; pick(b); paint(); (b.isConnected ? b : $$(`[data-id="${b.dataset.id}"]`).find(n => n.offsetParent && n.getAttribute("role") === b.getAttribute("role")))?.focus({ preventScroll: true });
  });
  paint(); return paint;
}
/** For screen readers: what a sighted person sees happen. */
const say = text => { const el = $("#say") || h("div#say", { role: "status", "aria-live": "polite" }); if (!el.isConnected) $("#root").append(el); el.textContent = ""; setTimeout(() => el.textContent = text, 40); };

// ---------------------------------------------------------------- tooltips
const Tip = {
  init() {
    this.el = h("div#tip"); $("#root").append(this.el);
    addEventListener("pointerover", e => {
      const t = e.target.closest?.("[data-tip]"); if (t === this.at) return;
      this.hide(); if (!t) { clearTimeout(this.cool); this.cool = setTimeout(() => this.warm = false, 300); return; }
      this.at = t; this.timer = setTimeout(() => this.show(t), this.warm ? 40 : 480);
    });
    addEventListener("pointerdown", () => this.hide(), true); addEventListener("keydown", () => this.hide(), true);
    addEventListener("focusin", e => { const t = e.target.closest?.("[data-tip]"); this.hide(); if (t && e.target.matches(":focus-visible")) { this.at = t; this.timer = setTimeout(() => this.show(t), 600); } });
  },
  hide() { clearTimeout(this.timer); this.at = null; this.el.classList.remove("on"); },
  show(t) {
    if (!t.isConnected) return;
    const key = t.dataset.key;
    this.el.replaceChildren(t.dataset.tip, key ? keys(key) : "");
    const b = Stage.box(t), w = this.el.offsetWidth, hh = this.el.offsetHeight;
    const side = t.dataset.side || (b.y < 90 ? "below" : "above");
    let x = side === "left" ? b.x - w - 10 : b.x + b.w / 2 - w / 2, y = side === "left" ? b.y + b.h / 2 - hh / 2 : side === "below" ? b.y + b.h + 8 : b.y - hh - 8;
    this.el.style.left = clamp(x, 8, Stage.W - w - 8) + "px"; this.el.style.top = clamp(y, 6, Stage.H - hh - 6) + "px";
    this.el.classList.add("on"); this.warm = true;
  },
};

// ---------------------------------------------------------------- controls
function button(label, { icon: ic, kind = "", tip, key, onclick, size } = {}) {
  return h(`button.btn${kind ? "." + kind.split(" ").join(".") : ""}`, { type: "button", onclick, "data-tip": tip, "data-key": key, "aria-label": label || tip },
    ic && icon(ic, size || 16), label && h("span", {}, label));
}
const iconBtn = (ic, tip, onclick, { key, on, kind = "", size = 18, side } = {}) =>
  h(`button.ib${kind ? "." + kind.split(" ").join(".") : ""}${on ? ".on" : ""}`, { type: "button", onclick, "data-tip": tip, "data-key": key, "data-side": side, "aria-label": tip, "aria-pressed": on === undefined ? null : String(!!on) }, icon(ic, size));

/** One choice out of a few. The marker slides. */
function segmented(options, value, onpick, { small, wide, tabs } = {}) {
  const mark = h("i.mark"); const el = h(`div.seg${small ? ".small" : ""}${wide ? ".wide" : ""}${tabs ? ".tabs" : ""}`, { role: tabs ? "tablist" : "radiogroup" }, mark), state = tabs ? "aria-selected" : "aria-checked";
  const place = (animate = true) => {
    const b = el.querySelector(".on"); if (!b || !b.offsetWidth) return;
    if (!animate) mark.style.transition = "none";
    mark.style.width = b.offsetWidth + "px"; mark.style.transform = `translateX(${b.offsetLeft}px)`;
    if (!animate) { void mark.offsetWidth; mark.style.transition = ""; }
  };
  for (const o of options) {
    const [id, label, ic, tip, key] = Array.isArray(o) ? o : [o, o];
    el.append(h(`button${id === value ? ".on" : ""}`, { type: "button", role: tabs ? "tab" : "radio", [state]: String(id === value), "aria-label": label || tip, "data-id": String(id), "data-tip": tip, "data-key": key, onclick: () => el.pick(id) }, ic && icon(ic, 15), label && h("span", {}, label)));
  }
  el.pick = (id, silent) => { if (String(id) === el.dataset.value) return; el.dataset.value = id; for (const b of $$("button", el)) { const on = b.dataset.id === String(id); b.classList.toggle("on", on); b.setAttribute(state, String(on)); } place(); paint(); silent || onpick(id); };
  el.dataset.value = value; const paint = rove(el, () => $$("button", el), b => b.click());
  new ResizeObserver(() => place(false)).observe(el);
  requestAnimationFrame(() => place(false));
  return el;
}

function toggle(on, onchange, label) {
  const el = h(`button.switch${on ? ".on" : ""}`, { type: "button", role: "switch", "aria-checked": String(!!on), "aria-label": label, onclick: () => { const v = !el.classList.contains("on"); el.set(v); onchange(v); } }, h("i"));
  el.set = v => { el.classList.toggle("on", v); el.setAttribute("aria-checked", String(v)); };
  return el;
}

/** `text` says the value the way a person would, like "40%" or "1.5 seconds". */
function slider(value, oninput, { min = 0, max = 1, ondone, label, wide, text } = {}) {
  const el = h(`div.slider${wide ? ".wide" : ""}`, { role: "slider", tabIndex: 0, "aria-label": label, "aria-valuemin": String(min), "aria-valuemax": String(max) }, h("i.track", {}, h("i.fill")), h("i.knob"));
  const put = v => { el.style.setProperty("--v", (v - min) / (max - min)); el.setAttribute("aria-valuenow", +(+v).toFixed(3)); el.setAttribute("aria-valuetext", text ? text(v) : Math.round((v - min) / (max - min) * 100) + "%"); value = v; };
  el.set = put; put(value);
  el.addEventListener("pointerdown", e => {
    if (e.button) return; e.preventDefault(); el.classList.add("held"); el.focus({ preventScroll: true }); const was = value;
    const at = p => { const b = Stage.box(el); const v = min + clamp((p.x - b.x - 7) / (b.w - 14), 0, 1) * (max - min); put(v); oninput(v); };
    at(Stage.pt(e)); drag(e, at, (p, { cancelled }) => { el.classList.remove("held"); if (cancelled) { put(was); oninput(was); } ondone && ondone(value); });
  });
  el.addEventListener("keydown", e => { const d = { ArrowLeft: -1, ArrowDown: -1, ArrowRight: 1, ArrowUp: 1, PageDown: -4, PageUp: 4, Home: -99, End: 99 }[e.key]; if (d && !e.metaKey && !e.ctrlKey) { put(clamp(value + d * (max - min) / 20, min, max)); oninput(value); ondone && ondone(value); e.preventDefault(); e.stopPropagation(); } });
  return el;
}

/** One choice behind a button, with the double arrow people know. */
const popup = (label, items, name) => h("button.popup", { type: "button", "aria-haspopup": "menu", "aria-label": name && `${name}, ${label}`, onclick: e => Pop.open(e.currentTarget, menu(items(), true), { align: "end", gap: 4 }) }, label, icon("updown", 12, 2.2));

/** A menu or panel that grows out of what opened it. */
const Pop = {
  open(anchor, content, { side = "below", align = "center", cls = "", gap = 8, onclose } = {}) {
    if (this.cur && this.cur.anchor === anchor) { this.close(); return null; }
    this.close(true);
    const el = h(`div.pop${cls ? "." + cls : ""}`, {}, content); $("#root").append(el);
    const b = anchor instanceof Element ? Stage.box(anchor) : { ...anchor, w: anchor.w || 0, h: anchor.h || 0 };
    const w = el.offsetWidth, hh = el.offsetHeight;
    let x = align === "center" ? b.x + b.w / 2 - w / 2 : align === "end" ? b.x + b.w - w : b.x;
    let y = side === "below" ? b.y + b.h + gap : b.y - hh - gap;
    if (side === "below" && y + hh > Stage.H - 8) y = Math.max(8, b.y - hh - gap);
    if (side === "above" && y < 8) y = b.y + b.h + gap;
    x = clamp(x, 8, Stage.W - w - 8); y = clamp(y, 8, Math.max(8, Stage.H - hh - 8));
    el.style.left = x + "px"; el.style.top = y + "px";
    el.style.transformOrigin = `${clamp(b.x + b.w / 2 - x, 0, w)}px ${y > b.y ? 0 : hh}px`;
    move(el, [{ transform: "scale(.94)", opacity: 0 }, { transform: "scale(1)", opacity: 1 }], "quick");
    const list = $(".menu", el), byKey = !!document.activeElement?.matches?.(":focus-visible") && anchor instanceof Element && (anchor === document.activeElement || anchor.contains(document.activeElement)), back = document.activeElement;
    if (anchor instanceof Element) { anchor.classList.add("open"); anchor.setAttribute("aria-expanded", "true"); }
    // A click outside closes a menu and nothing else. Panels with controls let it through, and so do the menu bar and the prototype's own list.
    const away = e => { if (el.contains(e.target) || (anchor instanceof Element && anchor.contains(e.target))) return; this.close(); if (list && !e.target.closest("#menubar,#dev")) { e.preventDefault(); e.stopPropagation(); const eat = q => { q.preventDefault(); q.stopPropagation(); }; addEventListener("click", eat, { capture: true, once: true }); setTimeout(() => removeEventListener("click", eat, true), 500); } };
    setTimeout(() => addEventListener("pointerdown", away, true));
    const inPop = trap(el);
    const off = Keys.push(k => {
      if (k.k === "Esc") { this.close(); return true; } if (!list) return k.k === "Tab" && el.contains(document.activeElement) ? inPop(k) : false;
      const l = $$(".menu-item:not(:disabled)", el), i = l.indexOf(document.activeElement), to = { "↓": i + 1, "↑": i < 0 ? l.length - 1 : i - 1, Home: 0, End: l.length - 1 }[k.k];
      if (to !== undefined) { l[(to + l.length) % l.length]?.focus(); return true; } if (k.k === "Tab") { this.close(); return true; }
      if (/^[A-Z0-9]$/i.test(k.k) && !k.m && !k.typing) { const n = l.find((b, j) => j > i && b.textContent.trim().toUpperCase().startsWith(k.k)) || l.find(b => b.textContent.trim().toUpperCase().startsWith(k.k)); n?.focus(); return true; } return false;
    });
    this.cur = { el, anchor, off, away, onclose, back }; if (byKey) (list ? $("[role=menuitemradio][aria-checked=true]", el) || $(".menu-item:not(:disabled)", el) : reachable(el)[0])?.focus();
    return el;
  },
  close(now) {
    const c = this.cur; if (!c) return; this.cur = null;
    c.off(); removeEventListener("pointerdown", c.away, true);
    if (c.anchor instanceof Element) { c.anchor.classList.remove("open"); c.anchor.setAttribute("aria-expanded", "false"); }
    if (c.el.contains(document.activeElement) && c.back?.isConnected) c.back.focus({ preventScroll: true });
    c.onclose && c.onclose();
    if (now) c.el.remove(); else fade(c.el, 1, 0, 110).then(() => c.el.remove());
  },
};
/** `one` is for a menu where exactly one item is chosen. */
const menu = (items, one) => h("div.menu", { role: "menu" }, items.map(i => i === "-" ? h("hr") : i.title ? h("div.menu-title", {}, i.title) :
  h(`button.menu-item${i.danger ? ".danger" : ""}`, { type: "button", role: i.on == null ? "menuitem" : one ? "menuitemradio" : "menuitemcheckbox", "aria-checked": i.on != null ? String(!!i.on) : null, tabIndex: -1, disabled: i.off, onpointermove: e => e.currentTarget.focus({ preventScroll: true }), onclick: () => { Pop.close(); i.go && i.go(); } },
    i.thumb || (i.on != null ? h("span.tick", {}, i.on ? icon("check", 12, 2.4) : "") : null), h("span.grow", {}, i.label), i.note && h("small.note", {}, i.note), i.key && keys(i.key))));

// ---------------------------------------------------------------- words
const stamp = (ms, fine) => { const s = Math.max(0, ms) / 1000, m = Math.floor(s / 60), r = s - m * 60; return `${m}:${String(Math.floor(r)).padStart(2, "0")}${fine ? "." + Math.floor(r * 10 % 10) : ""}`; };
const ago = d => { const s = (Date.now() - d) / 1000; return s < 50 ? "Just now" : s < 3600 ? `${Math.max(1, Math.round(s / 60))} min ago` : s < 86400 ? `${Math.round(s / 3600)} h ago` : new Date(d).toLocaleDateString("en", { weekday: "short", day: "numeric", month: "short" }); };
const mb = n => n < 1 ? `${Math.max(1, Math.round(n * 1000))} KB` : `${n.toFixed(n < 10 ? 1 : 0)} MB`;

const Prefs = Object.assign({
  mode: "pic", target: "area", timer: 0, mic: true, sound: false, camera: false, keys: false,
  fps: 60, autocopy: true, adjust: false, hideIcons: false, quiet: true, clicks: true, login: false, theme: "light", capy: true, big: 1, format: "MP4", folder: "Desktop",
  shortcuts: { capture: "⇧⌘1", text: "⇧⌘2", last: "⇧⌘6", stop: "⇧⌘Return", mark: "⇧⌘M" },
  lastArea: null, inspector: true, tips: true,
}, {});
