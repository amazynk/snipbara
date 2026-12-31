// The bar. One object that carries you through a capture: choose, select,
// record, done. It changes its shape and never its identity.
"use strict";

const CAPY = `<svg viewBox="34 10 192 137"><defs>
<linearGradient id="cf" x1=".4" y1="0" x2=".6" y2="1"><stop stop-color="#E0A566"/><stop offset=".5" stop-color="#C98D50"/><stop offset="1" stop-color="#AC713C"/></linearGradient>
<linearGradient id="cl" x2="1"><stop stop-color="#EDB97C"/><stop offset="1" stop-color="#F3C890"/></linearGradient>
<linearGradient id="cd" x2="0" y2="1"><stop stop-color="#93603A"/><stop offset="1" stop-color="#6B411F"/></linearGradient>
<radialGradient id="cr" cx=".34" cy=".17" r=".84"><stop stop-color="#FF7254"/><stop offset=".52" stop-color="#FF363C"/><stop offset="1" stop-color="#EB1138"/></radialGradient></defs>
<path fill="url(#cf)" d="M 40 164 V 104 C 40 78 60 60 88 58 C 118 55 150 56 176 60 C 198 63 216 74 218 94 C 219 108 218 120 214 130 C 210 144 200 154 186 158 V 164 H 40 Z"/>
<path fill="url(#cl)" d="M 50 88 C 56 70 70 60 88 58 C 118 55 150 56 176 60 C 192 62 206 68 213 80 C 203 71 190 67 176 65 C 150 61 118 60.5 90 63.5 C 74 65.5 60 73 50 88 Z"/>
<path fill="#DF8660" opacity=".9" d="M 150 105 a 10 6 0 1 0 20 0 a 10 6 0 1 0 -20 0 Z"/>
<path fill="url(#cd)" d="M 71.2 46.8 A 12 15 -20 1 0 81.4 75 A 12 15 -20 1 0 71.2 46.8 Z M 186.4 102 a 1.7 1.7 0 1 0 3.4 0 a 1.7 1.7 0 1 0 -3.4 0 Z M 195.4 106 a 1.7 1.7 0 1 0 3.4 0 a 1.7 1.7 0 1 0 -3.4 0 Z M 184.4 111 a 1.7 1.7 0 1 0 3.4 0 a 1.7 1.7 0 1 0 -3.4 0 Z"/>
<path fill="#2c190e" d="M 74.2 53.4 A 6 9 -20 1 0 80.4 70.4 A 6 9 -20 1 0 74.2 53.4 Z M 202.4 77.9 A 4.2 2.8 30 1 0 209.6 82.1 A 4.2 2.8 30 1 0 202.4 77.9 Z M 216.5 118 C 207 124 196 125.5 184 122 C 195.5 128.5 208 127.5 216 122.5 Z"/>
<g class="eye"><path fill="#2c190e" d="M 143.5 84 a 6.5 6.5 0 1 0 13 0 a 6.5 6.5 0 1 0 -13 0 Z"/><path fill="url(#cd)" d="M 142 84.6 a 8 8 0 0 1 16 0 Z"/><path fill="#FFF9E7" d="M 151 87.6 a 1.5 1.5 0 1 0 3 0 a 1.5 1.5 0 1 0 -3 0 Z"/></g>
<path class="shut" d="M 142 85 Q 150 91 158 85" fill="none" stroke="#5a3519" stroke-width="3.4" stroke-linecap="round"/>
<circle class="aura" cx="124" cy="37" r="27" fill="#ff3b41"/><circle cx="124" cy="37" r="21" fill="#fff"/><circle class="lamp" cx="124" cy="37" r="15.5" fill="url(#cr)"/><path d="M115 32 Q117 28 122 27" stroke="#FFBAB3" stroke-width="3" stroke-linecap="round" fill="none"/></svg>`;
const PAWS = `<svg viewBox="58 132 92 30"><path fill="#7d4f2b" d="M 71 134 H 79 a 11 11 0 0 1 11 11 V 149 a 11 11 0 0 1 -11 11 H 71 a 11 11 0 0 1 -11 -11 V 145 a 11 11 0 0 1 11 -11 Z M 129 134 H 137 a 11 11 0 0 1 11 11 V 149 a 11 11 0 0 1 -11 11 H 129 a 11 11 0 0 1 -11 -11 V 145 a 11 11 0 0 1 11 -11 Z"/><path fill="#2c190e" d="M 69.1 150 h 1.8 v 9.6 h -1.8 Z M 79.1 150 h 1.8 v 9.6 h -1.8 Z M 127.1 150 h 1.8 v 9.6 h -1.8 Z M 137.1 150 h 1.8 v 9.6 h -1.8 Z"/></svg>`;

const Bar = {
  init() {
    this.el = h("div#bar.glass"); this.capyEl = h("div#capy", {}, h("div.head", { html: CAPY })); this.pawsEl = h("div#paws", { html: PAWS });
    this.hintEl = h("div#hint"); $("#root").append(this.hintEl, this.capyEl, this.el, this.pawsEl);
    this.rise = new Body({ p: 0 }, v => { this.capyEl.firstChild.style.transform = `translateY(${(1 - v.p) * 104}%)`; this.pawsEl.style.transform = `translateY(${(1 - v.p) * -6}px) scaleY(${clamp(v.p * 1.4 - .4, 0, 1)})`; this.pawsEl.style.opacity = clamp(v.p * 3 - 1.5, 0, 1); this.b && this.placeHint(); });
    this.b = new Body({ x: 700, y: 900, w: 200, h: 60, o: 0 }, v => {
      // However it got there, it stays on the screen.
      const s = this.el.style, x = clamp(v.x, v.w / 2 + 8, Math.max(v.w / 2 + 8, Stage.W - v.w / 2 - 8)); s.transform = `translate(${x - v.w / 2}px, ${v.y - v.h}px)`; s.width = v.w + "px"; s.height = v.h + "px"; s.opacity = clamp(v.o, 0, 1); s.borderRadius = Math.min(30, v.h / 2) + "px";
      this.el.style.visibility = v.o < .02 ? "hidden" : "visible";
      const cx = this.cx = x - v.w / 2 + 62; this.capyEl.style.transform = `translate(${cx - 34}px, ${v.y - v.h - 47}px)`; this.pawsEl.style.left = cx - 24 + "px"; this.pawsEl.style.top = v.y - v.h - 5 + "px"; this.capyEl.style.opacity = this.el.style.opacity;
      this.placeHint();
    });
    this.rise.set({ p: 0 }); this.b.set({ o: 0 });
    // Where someone drags the bar, it stays until it goes away. A new shape must not pull it back.
    this.el.addEventListener("pointerdown", () => { const { x, y } = this.b.t; addEventListener("pointerup", () => { if (this.name && (Math.abs(this.b.t.x - x) > 2 || Math.abs(this.b.t.y - y) > 2)) this.moved = { x: this.b.t.x, y: this.b.t.y }; }, { once: true }); });
    this.ro = new ResizeObserver(() => { if (this.node?.isConnected) this.b.to(this.size(), "settle"); });
  },
  // Nobody covers the capybara. The hint moves up when they would meet.
  placeHint() {
    const v = this.b.v, w = this.hintEl.offsetWidth, x = clamp(v.x, w / 2 + 8, Math.max(w / 2 + 8, Stage.W - w / 2 - 8)), meet = x - w / 2 < this.cx + 46, under = v.y - v.h < 116;
    let y = v.y - v.h - 14 - (meet ? clamp(this.rise.v.p, 0, 1) * 44 : 0); const r = this.avoid, edge = r && r.y + r.h;
    // Not on the handles along the bottom of the chosen area.
    if (r && Math.abs(r.x + r.w / 2 - x) < w / 2 + r.w / 2 && y - 28 < edge + 14 && y > edge - 14) y = edge - 18;
    this.hintEl.style.transform = under ? `translate(${x}px, ${v.y + 10}px) translate(-50%, 0)` : `translate(${x}px, ${y}px) translate(-50%, -100%)`; Toast.place();
  },
  size() { return { w: this.node.offsetWidth, h: this.node.offsetHeight }; },
  /** Bottom center, unless that would sit on the chosen area and there is room around it. */
  get rest() {
    const m = this.moved, tall = this.node?.offsetHeight || 60; if (m) return { x: m.x, y: clamp(m.y, Math.min(tall + 38, Stage.H - 8), Stage.H - 8) };
    let x = Stage.W / 2, y = Stage.H - 34; const r = this.avoid, w = this.node?.offsetWidth || 0;
    // Lower, then aside, then above it. An area with no room around it keeps the bar where it was.
    if (r && r.x < x + w / 2 && r.x + r.w > x - w / 2 && r.y + r.h > y - 66) { if (r.y + r.h <= Stage.H - 68) y = Stage.H - 8; else if (r.x - 12 - w >= 8) x = r.x - 12 - w / 2; else if (r.x + r.w + 12 + w <= Stage.W - 8) x = r.x + r.w + 12 + w / 2; else if (r.y >= 184) y = r.y - 44; }
    return { x, y };
  },
  /** Keep clear of this part of the screen. */
  clear(r) { this.avoid = r; if (this.name) this.moveTo(this.rest); },

  /** The same bar with something changed on it changes in place. Fading would make all of it blink. `fresh` fades anyway. */
  show(name, node, { at, feel = "settle", fresh } = {}) {
    const first = !this.name, old = this.layer, same = old && this.name === name && !fresh; this.name = name; this.node = node;
    const f = document.activeElement, was = old?.contains(f) && f.matches(":focus-visible") && (f.dataset.id || f.getAttribute("aria-label") || f.textContent);
    if (same) old.replaceChildren(node); else { if (old) { old.style.pointerEvents = "none"; fade(old, 1, 0, 90).then(() => old.remove()); } this.layer = h("div.bar-layer", {}, node); this.el.append(this.layer); }
    this.ro.disconnect(); this.ro.observe(node);
    if (was) $$("button", node).find(b => (b.dataset.id || b.getAttribute("aria-label") || b.textContent) === was)?.focus({ preventScroll: true });
    const p = at || this.rest, s = this.size();
    if (first) { this.b.set({ x: p.x, y: p.y + 46, ...s, o: 0 }); }
    else if (!same) fade(this.layer, 0, 1, 170, 60);
    this.b.to({ x: p.x, y: p.y, ...s, o: 1 }, first ? "soft" : feel);
  },
  moveTo(p, feel = "settle") { this.b.to({ x: p.x, y: p.y }, feel); },
  hide() {
    if (!this.name) return; this.name = null; this.moved = this.avoid = null; const l = this.layer; this.layer = null; this.node = null; this.hint(); this.peek(false); this.ro.disconnect();
    this.b.to({ y: this.b.t.y + 40, o: 0 }, "quick"); setTimeout(() => l?.remove(), 260);
  },
  hint(...parts) {
    const has = parts.length > 0; this.hintEl.classList.toggle("on", has);
    if (has) this.hintEl.replaceChildren(...parts.map(p => typeof p === "string" && p.startsWith("|") ? h("kbd", {}, p.slice(1)) : h("span", {}, p)));
    this.placeHint();
  },
  /** The capybara looks over the edge. Its light is on while recording. */
  peek(up, mood = "") { this.capyEl.dataset.mood = mood; this.rise.to({ p: up && Prefs.capy ? 1 : 0 }, up ? "bouncy" : "quick"); },
};

/** Short news at the bottom of the screen, shaped like the bar. It waits while you point at it or are in it, and F6 goes to its button. */
const Toast = {
  show(ic, text, { label, go, ms = 2600, tone = "", key, shut } = {}) {
    const back = this.close(), act = () => { const to = this.close(); go(); to?.isConnected && to.focus({ preventScroll: true }); };
    const b = label && h("button.btn.small", { type: "button", "data-tip": label, "data-key": "F6", onclick: act }, label);
    const tx = h("span.toast-tx", {}, text), el = h(`div.toast.glass${tone ? "." + tone : ""}`, {}, ic && h("span.toast-ic", {}, icon(ic, 16, 2)), tx, key && keycap(key.replace("Return", "⏎")), b, shut && iconBtn("close", shut, () => this.close(), { size: 14, kind: "round" }));
    $("#root").append(el); this.el = el; this.back = back; this.place();
    move(el, [{ transform: "translateY(22px) scale(.96)", opacity: 0 }, { transform: "none", opacity: 1 }], "settle");
    let over = false, inside = null; const wait = () => { clearTimeout(this.timer); if (!over && !inside) this.timer = setTimeout(() => this.close(), ms); };
    el.addEventListener("pointerenter", () => { over = true; wait(); }); el.addEventListener("pointerleave", () => { over = false; wait(); });
    // While the keyboard is in the toast, its keys come before the ones for the screen behind it.
    el.addEventListener("focusin", e => { if (e.relatedTarget && !el.contains(e.relatedTarget)) this.back = e.relatedTarget; inside ||= Keys.push(k => {
      if ((k.k === "Return" || k.k === "Space") && !k.m) { act(); return true; } if (k.k !== "Esc" && k.k !== "Tab") return false; const to = this.back; e.target.blur(); if (k.k === "Esc") this.close(); to?.isConnected && to.focus(); return true; }); wait(); });
    el.addEventListener("focusout", () => { inside?.(); inside = null; if (this.el === el) wait(); });
    const f6 = b && Keys.push(k => { if (k.k !== "F6") return false; b.focus({ focusVisible: true }); return true; });
    this.off = () => { f6 && f6(); inside?.(); inside = null; };
    wait(); say(`${[...tx.querySelectorAll("b, q")].map(n => n.textContent).join(". ") || tx.textContent}${label ? `. Press F6 for ${label}.` : ""}`);
  },
  /** Above the bar, its hint and a note being typed. It holds still once you are on it. */
  place() {
    const el = this.el; if (!el || (el.style.top && el.matches(":hover, :focus-within"))) return;
    const w = el.offsetWidth, hh = el.offsetHeight, x = Stage.W / 2 - w / 2, t = Bar.b.t, cap = Bar.rise.t.p ? 48 : 0, taken = [];
    if (Bar.name) taken.push({ x: t.x - t.w / 2, y: t.y - t.h - cap, w: t.w, h: t.h + cap });
    if (Bar.hintEl.classList.contains("on")) taken.push(Stage.box(Bar.hintEl));
    const note = $(".note-pop:not([data-gone])"); if (note) taken.push({ x: parseFloat(note.style.left) - note.offsetWidth / 2, y: parseFloat(note.style.top), w: note.offsetWidth, h: note.offsetHeight });
    let y = Stage.H - 34 - hh; for (const r of taken.sort((a, b) => b.y - a.y)) if (r.x < x + w && r.x + r.w > x && r.y < y + hh + 8 && r.y + r.h > y - 8) y = r.y - hh - 12;
    if (y < 38 && taken.length) y = Math.max(...taken.map(r => r.y + r.h)) + 12;
    el.style.left = x + "px"; el.style.top = y + "px";
  },
  /** Returns where the keyboard was, if it was in the toast. */
  close() { const el = this.el; if (!el) return; this.el = null; clearTimeout(this.timer); const had = el.contains(document.activeElement) && this.back; this.off(); if (had) had.isConnected ? had.focus({ preventScroll: true }) : document.activeElement.blur(); el.style.pointerEvents = "none"; el.animate([{ opacity: 1 }, { opacity: 0, transform: "translateY(8px)" }], { duration: calm() ? 1 : 150, fill: "both" }).finished.then(() => el.remove()); return had || undefined; },
};
