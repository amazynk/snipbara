// Where captures land: the bottom right corner. You see each one fly there,
// it waits a moment, then leans into the edge with a corner still showing.
"use strict";

const CARD = 244;
const Shelf = {
  cards: [], open: false, tucked: false, hot: null,
  init() { this.el = h("div#shelf"); this.zone = h("div#shelf-zone"); this.more = h("button.shelf-more.glass", { type: "button", onclick: () => { this.fan(false); Recents.open(); } }); $("#root").append(this.zone, this.el); this.el.append(this.more); this.zone.addEventListener("pointerenter", () => this.fan(true)); this.zone.addEventListener("click", () => this.fan(true)); Keys.push(k => this.key(k)); this.el.addEventListener("focusin", e => { if (e.target.matches(":focus-visible")) { this.byKey = true; this.fan(true); } }); this.el.addEventListener("focusout", () => setTimeout(() => { if (this.byKey && !this.el.contains(document.activeElement) && !Pop.cur && !Look.el) { this.byKey = false; this.fan(false); } })); addEventListener("pointermove", e => { if (!this.open || this.held || Look.el || this.el.querySelector(":focus-visible")) return; const p = Stage.pt(e), b = this.reach; if (!inside(p, b) && !e.target.closest?.(".card,.pop,.shelf-more")) this.fan(false); }); },
  get list() { return this.cards.slice(0, 5); },
  get reach() { let top = Stage.H; for (const c of this.list) top = Math.min(top, c.body.t.y); return { x: Stage.W - CARD - 44, y: top - 48, w: CARD + 60, h: Stage.H - top + 60 }; },
  dim(on) { this.el.classList.toggle("away", on); this.zone.classList.toggle("away", on); this.el.inert = this.zone.inert = on; },
  /** A focused card, or the one under the pointer, takes the card's shortcuts. ⌘Z brings back what was deleted. */
  key(k) {
    const z = k.all.replace("⌃", "⌘"), a = document.activeElement; if (k.typing || Select.on || Rec.on || Scroller.on || Look.el || Sheet.el || $(".alert-back")) return false;
    if (z === "⌘Z" && Act.undone.length && ((Act.toast && Toast.el === Act.toast) || Win.top?.id !== "editor")) { Act.undo(); return true; } if (Recents.on) return false;
    if (a === this.zone && (z === "Return" || z === "Space")) { this.fan(true); this.cards[0]?.shot.focus(); return true; }
    if (Pop.cur) { if (z === "Delete" && this.menuEl && Pop.cur.el.contains(this.menuEl)) { Pop.close(); Act.remove([this.menuCard.cap]); return true; } return false; }
    const on = a?.closest?.(".card"), card = on ? this.cards.find(c => c.el === on) : this.hot; if (!card || card.el.inert) return false; const c = card.cap, pic = a === card.shot, other = !pic && a?.matches?.("button,[role=switch],[role=slider],[tabindex='0']");
    const go = { "⌘C": () => Act.copy(c), "⌘S": () => Act.save(c), "⌘E": () => Act.edit(c), Delete: () => Act.remove([c]), "⌘Delete": () => Act.remove([c]), ...(other ? {} : { Space: () => Look.open(c, card.shot) }), ...(pic ? { Return: () => Act.edit(c) } : {}) }[z]; if (go) { go(); return true; } return false;
  },

  land(cap, from) {
    const card = this.card(cap), sharp = Stage.dpr * clamp(from.w / CARD, 1, 3.4); if (sharp > Stage.dpr) thumb(cap, CARD, card.h, { into: $("canvas", card.el), px: sharp }); card.el.classList.add("flying"); this.cards.unshift(card); this.el.prepend(card.el); card.shot = $(".shot", card.el); this.tucked = false; this.place(); card.body.set(card.body.t); this.order();
    const b = this.spot(0), s = from.w / CARD, dx = from.x - b.x, dy = from.y - b.y, ms = calm() ? 1 : 620; card.el.classList.add("flying");
    const fx = $(".fx", card.el), fy = $(".fy", card.el), foot = $(".card-foot", card.el), x = fx.animate([{ transform: `translateX(${dx}px)` }, { transform: "none" }], { duration: ms, easing: "cubic-bezier(.5,.02,.2,1)", fill: "both" }), y = fy.animate([{ transform: `translateY(${dy}px) scale(${s})`, borderRadius: `${4 / s}px` }, { transform: `translateY(${dy * .42 - 26}px) scale(${lerp(s, 1, .5)})`, offset: .46 }, { transform: "none", borderRadius: "12px" }], { duration: ms, easing: "cubic-bezier(.4,0,.2,1)", fill: "both" });
    fade(foot, 0, 1, 200, ms * .78); Promise.all([x.finished, y.finished]).then(() => { x.cancel(); y.cancel(); card.el.classList.remove("flying"); this.place(); if (!calm()) card.el.animate([{ transform: card.el.style.transform }, { transform: card.el.style.transform + " scale(1.018)" }, { transform: card.el.style.transform }], { duration: 220, easing: "ease-out" }); if (cap.kind === "rec") this.finish(card); this.wait(); }).catch(() => {});
  },
  finish(card) { const cap = card.cap, ms = clamp(cap.dur / 14, 500, 1700); const t0 = performance.now(); const tick = () => { const k = clamp((performance.now() - t0) / ms, 0, 1); card.el.style.setProperty("--p", k); if (k < 1) requestAnimationFrame(tick); else { cap.busy = null; this.foot(card); if (Prefs.autocopy) { Clip.cap(cap); cap.copied = true; this.foot(card); } } }; tick(); },

  // ------------------------------------------------------------ places
  tall: card => card.h + 40,
  spot(i) { const c = this.cards[i]; return { x: Stage.W - CARD - 26, y: Stage.H - 24 - this.tall(c) }; },
  place(feel = "settle") {
    let y = Stage.H - 24; this.cards.forEach((c, i) => {
      const H = this.tall(c), base = Stage.H - 24 - H; let to;
      if (this.open) { y -= H; to = { x: Stage.W - CARD - 26, y, s: 1, o: i < 5 ? 1 : 0 }; y -= 22; if (y < 40 && i) to.o = i < 5 && to.y > 44 ? 1 : 0; }
      else if (this.tucked) to = { x: Stage.W - 18 + i * 6, y: base - i * 8, s: 1 - i * .05, o: i < 3 ? 1 : 0 };
      else to = { x: Stage.W - CARD - 26, y: Stage.H - 24 - this.tall(this.cards[0]) - i * 11 + (this.tall(this.cards[0]) - H) * 0, s: 1 - i * .05, o: i < 3 ? 1 : 0 };
      if (!this.open && !this.tucked && i) to.y = this.spot(0).y - i * 10; if (!c.held) c.body.to(to, feel); c.el.classList.toggle("behind", i > 0 && !this.open); { const over = i && !this.open && !this.cards[0].el.classList.contains("flying") ? H - (i * 10 + 40) / (1 - i * .05) : 0; c.el.style.clipPath = over > 0 ? `inset(-40px -40px ${over}px -40px)` : ""; } c.el.classList.toggle("tucked", this.tucked && !this.open); c.el.style.pointerEvents = to.o ? "" : "none"; c.el.inert = !to.o || (!this.open && (this.tucked || i > 0));
    });
    const n = this.cards.length, extra = this.open && n; this.more.classList.toggle("on", !!extra && n > 1); if (extra) { this.more.textContent = "Show All"; const top = Math.min(...this.list.map(c => c.body.t.o ? c.body.t.y : 1e5)); this.more.style.transform = `translate(${Stage.W - CARD - 26}px, ${Math.max(36, top - 46)}px)`; }
    const z = this.zone.style, t = this.tucked && !this.open && n; for (const [key, v] of [["role", "button"], ["tabindex", "0"], ["aria-label", "Show Captures"], ["data-tip", "Show Captures"]]) t ? this.zone.setAttribute(key, v) : this.zone.removeAttribute(key); z.display = n ? "" : "none"; z.width = this.tucked ? "26px" : "0px"; z.height = this.tucked && n ? this.tall(this.cards[0]) + 40 + "px" : "0px";
  },
  order() { this.cards.forEach((c, i) => c.el.style.zIndex = 50 - i); },
  fan(on) { if (on === this.open && !(on && this.tucked)) return; this.open = on && this.cards.length > 0; if (on) this.tucked = false; this.place(); if (!on) this.wait(); else clearTimeout(this.timer); },
  tuck() { clearTimeout(this.timer); if (!this.cards.length) return; this.open = false; this.tucked = true; this.place("soft"); },
  wait() { clearTimeout(this.timer); if (!Shelf.stay) this.timer = setTimeout(() => { if (this.open || this.held || !this.cards.length || Look.el || Pop.cur || this.el.querySelector(":focus-visible")) return this.wait(); this.tucked = true; this.place("soft"); }, 9000); },
  drop(card, how = "right") {
    const i = this.cards.indexOf(card); if (i < 0) return; const held = card.el.contains(document.activeElement) && document.activeElement.matches(":focus-visible"); this.cards.splice(i, 1); card.el.inert = true; if (this.hot === card) this.hot = null;
    const b = card.body; if (how === "right") b.to({ x: Stage.W + 60, o: 1 }, "soft"); else b.to({ s: .86, o: 0 }, "quick"); card.gone = setTimeout(() => card.el.remove(), calm() ? 0 : 460); if (!this.cards.length) this.open = this.tucked = false; this.order(); this.place();
    if (held && this.cards.length) { this.fan(true); this.cards[Math.min(i, this.cards.length - 1)].shot.focus({ preventScroll: true }); }
  },
  /** Undo puts a deleted card back where it was. */
  restore(card, i) { if (this.cards.includes(card)) return; clearTimeout(card.gone); this.cards.splice(Math.min(i, this.cards.length), 0, card); this.el.insertBefore(card.el, this.cards[this.cards.indexOf(card) + 1]?.el || this.more); this.tucked = false; this.order(); this.place(); this.wait(); },
  clear() { for (const c of [...this.cards]) { c.el.remove(); } this.cards = []; this.open = this.tucked = false; this.hot = null; this.place(); },
  of(cap) { return this.cards.find(c => c.cap === cap); },
  refresh(cap) { const c = this.of(cap); if (!c) return; thumb(cap, CARD, c.h, { into: $("canvas", c.el) }); this.foot(c); },

  // ------------------------------------------------------------ one card
  card(cap) {
    const f = frameOf(cap.edit), hh = Math.round(clamp(CARD * f.h / f.w, 96, 264)), card = { cap, h: hh };
    const pic = thumb(cap, CARD, hh, {}); card.footEl = h("div.card-foot");
    card.el = h("div.card", { style: `width:${CARD}px;height:${hh + 40}px`, "data-id": cap.id }, h("button.card-x", { type: "button", "aria-label": "Put Away", "data-tip": "Put Away", onclick: () => this.drop(card) }, icon("close", 11, 2.4)), h("div.fx", {}, h("div.fy", {}, h("div.shot", { style: `height:${hh}px`, role: "button", tabindex: "0", "aria-label": `Edit ${cap.name}`, "data-tip": "Click to edit, drag into any app", "data-side": "left" }, pic, cap.kind === "rec" ? h("span.len", {}, icon("play", 9), stamp(Time.total(cap))) : null, h("i.prog"))), card.footEl));
    card.body = new Body({ x: Stage.W, y: Stage.H, s: 1, r: 0, o: 1 }, v => { card.el.style.transform = `translate(${v.x}px,${v.y}px) rotate(${v.r}deg) scale(${v.s})`; card.el.style.opacity = clamp(v.o, 0, 1); });
    card.el.addEventListener("pointerenter", () => { this.hot = card; if (!this.open) this.fan(true); }); card.el.addEventListener("pointerleave", () => { if (this.hot === card) this.hot = null; }); $(".shot", card.el).addEventListener("pointerdown", e => this.lift(e, card)); card.el.addEventListener("contextmenu", e => { e.preventDefault(); const p = Stage.pt(e); Pop.open(e.button === 2 ? { x: p.x, y: p.y } : $(".shot", card.el), this.moreMenu(card), { align: "start", gap: 2 }); }); this.foot(card); return card;
  },
  foot(card) { keep(card.el, () => this.paintFoot(card)); },
  paintFoot(card) {
    const c = card.cap, el = card.footEl; if (c.busy) { el.replaceChildren(h("span.state", {}, h("span.spin", {}, icon("loader", 14, 2)), "Finishing")); return; } card.el.style.removeProperty("--p");
    el.replaceChildren(h(`button.btn.copy${c.copied ? ".did" : ".ink"}`, { type: "button", "data-tip": c.copied ? "Copy Again" : "Copy", "data-key": "⌘C", onclick: () => Act.copy(c) }, icon(c.copied ? "check" : "copy", 14, c.copied ? 2.4 : 1.8), h("span", {}, c.copied ? "Copied" : "Copy")), h("span.grow"), iconBtn(c.saved ? "check" : "download", c.saved ? `Saved to ${Prefs.folder}` : `Save to ${Prefs.folder}`, () => Act.save(c), { key: "⌘S", size: 16 }), iconBtn("pen", "Edit", () => Act.edit(c), { key: "⌘E", size: 16 }), iconBtn("more", "More", e => Pop.open(e.currentTarget, this.moreMenu(card), { side: "above", align: "end" }), { size: 17 }));
  },
  moreMenu(card) { const c = card.cap; this.menuCard = card; return this.menuEl = menu([{ label: "Quick Look", key: "␣", go: () => Look.open(c, $(".shot", card.el)) }, { label: "Share…", go: () => Act.share(c, card.el) }, c.kind === "pic" && { label: "Pin Above Everything", go: () => Pins.add(c, Stage.box($(".shot", card.el))) }, c.kind === "pic" && { label: "Copy Text", go: () => Act.text(c) }, "-", { label: "Put Away", go: () => this.drop(card) }, { label: "Delete", key: "⌫", go: () => Act.remove([c]) }].filter(Boolean)); },
  lift(e, card) {
    if (e.button) return; e.preventDefault(); const o = { x: card.body.t.x, y: card.body.t.y }, from = Stage.box($(".shot", card.el)); let lifted = false;
    drag(e, (p, { dx, dy, moved, cancelled }) => { if (!moved) return; if (!lifted) { lifted = true; this.held = card.held = true; Pop.close(); card.el.classList.add("held"); document.body.classList.add("dragging"); }
      // The chat only takes it once it has left its own place, and never on the way to being put away.
      const chat = Scene.layout(Stage.W, Stage.H)[1], over = !cancelled && dx < 40 && inside(p, chat) && !inside(p, from) && !Win.at(p); if (over !== Desk.hover) { Desk.hover = over; Scene.dirty = true; } card.body.to({ x: o.x + dx, y: o.y + dy, s: cancelled ? 1 : over ? .62 : dx > 30 ? 1 : .84, r: over ? 0 : clamp(dx * .015, -4, 4), o: 1 }, { k: 900, c: 56 }); },
      (p, { moved, dx, cancelled }) => { if (!lifted) { if (!moved && !cancelled) Act.edit(card.cap, Stage.box($(".shot", card.el))); return; } this.held = card.held = false; card.el.classList.remove("held"); document.body.classList.remove("dragging"); const over = !cancelled && Desk.hover; Desk.hover = false; Scene.dirty = true; if (over) { Clip.send(card.cap); this.drop(card, "in"); this.fan(false); } else if (!cancelled && dx > 70) this.drop(card); else { card.body.to({ r: 0 }); this.place("bouncy"); } });
  },
};

/** What you can do with a capture, wherever you do it. */
const Act = {
  undone: [], toast: null,
  copy(c) { Clip.cap(c); c.copied = true; Shelf.refresh(c); if (!Shelf.of(c) && !Recents.on) Toast.show("check", "Copied. Paste it anywhere."); },
  save(c) { c.saved = true; Shelf.refresh(c); Toast.show("check", `Saved to ${Prefs.folder}`, { label: "Show", go: () => Toast.show("folder", "Finder would open here") }); },
  edit(c, from) { Editor.open(c, from || (Shelf.of(c) ? Stage.box($(".shot", Shelf.of(c).el)) : null)); Shelf.fan(false); },
  share(c, at) {
    const app = ([n, k, l]) => h("button.share-app", { type: "button", onclick: () => { Pop.close(); if (n === "Harbor") Clip.send(c); Toast.show("check", n === "Harbor" ? "Sent to #checkout-bugs" : `${n} would open here`); } }, h("i", { style: `background:${k}`, "aria-hidden": "true" }, l), h("span", {}, n));
    const el = Pop.open(at, h("div.share", { role: "dialog", "aria-label": `Share ${c.name}` }, h("div.share-head", {}, thumb(c, 56, 40), h("div", {}, h("b", {}, c.name), h("small", {}, `${dims(c)}, ${mb(weight(c))}`))), h("div.share-row", {}, [["Harbor", "#0d857b", "H"], ["AirDrop", "#0088ff", "A"], ["Messages", "#248a3d", "M"], ["Mail", "#5a6bd8", "@"]].map(app)), h("hr"), h("button.menu-item", { type: "button", onclick: () => { Pop.close(); Act.save(c); } }, h("span.grow", {}, `Save to ${Prefs.folder}`))), { side: "above", align: "end" });
    if (el && document.activeElement?.matches(":focus-visible")) $("button", el).focus();
  },
  text(c) { const w = Find.words(c, 0).map(x => x.s).join(" "); if (!w) return Toast.show("info", "No words in this picture"); Clip.text(w); Toast.show("check", "Copied the text in this picture"); },
  remove(list) {
    const was = list.map(c => { const k = Shelf.of(c), i = Shelf.cards.indexOf(k); c.gone = true; return { c, k, i }; }); for (const { k } of was) k && Shelf.drop(k, "in"); this.undone.push(was); this.changed();
    Toast.show("trash", list.length > 1 ? `Deleted ${list.length} captures` : "Deleted", { label: "Undo", key: "⌘Z", go: () => this.undo(), ms: 5200 }); this.toast = Toast.el;
  },
  /** The capture comes back, and its card with it. */
  undo() { const was = this.undone.pop(); if (!was) return; for (const { c, k, i } of [...was].reverse()) { c.gone = false; k && Shelf.restore(k, i); Recents.cur = c; } this.changed(); Toast.close(); say("Restored"); },
  /** The strip and the last capture on the bar show what is there now. */
  changed() { Recents.refresh(); if (Bar.name === "rest") Select.paintBar(); },
};

/** A bigger look without opening anything. It grows out of its picture and goes back into it. */
const Look = {
  open(c, from) {
    this.close(); const src = from instanceof Element ? from : null, at = src ? Stage.box(src) : from, f = frameOf(c.edit), k = Math.min(1.4, Stage.W * .74 / f.w, Stage.H * .76 / f.h), w = f.w * k, hh = f.h * k, x = (Stage.W - w) / 2, y = (Stage.H - hh) / 2 - 8;
    const el = h("div#look", { role: "dialog", "aria-modal": "true", "aria-label": `Quick Look, ${c.name}`, tabindex: "-1" }, h("div.look-pic", { style: `left:${x}px;top:${y}px;width:${w}px;height:${hh}px` }, this.cv = thumb(c, w, hh, { cover: false, t: 0 }))); this.back = document.activeElement; $("#root").append(el); el.addEventListener("click", () => this.close()); el.focus({ preventScroll: true }); this.c = c; this.el = el; this.src = src; this.pos = { x, y, w };
    move(el.firstChild, [{ transform: at ? this.to(at) : "scale(.94)", opacity: at ? 1 : 0 }, { transform: "none", opacity: 1 }], "settle");
    this.off = Keys.push(q => { const z = q.all.replace("⌃", "⌘"); if (z === "Esc" || z === "Space" || z === "⌘W") this.close(); else if (z === "Return") { this.close(); Recents.close(); Act.edit(c); } else if (z === "⌘C") Act.copy(c); else if (z === "⌘S") Act.save(c); return true; });
    if (c.kind === "rec") { const t0 = performance.now(), run = () => { if (this.el !== el) return; const n = Time.total(c); thumb(c, w, hh, { cover: false, t: Time.source(c, (performance.now() - t0) % n), into: this.cv, px: 1.5 }); requestAnimationFrame(run); }; setTimeout(run, 320); }
  },
  to(b) { const { x, y, w } = this.pos; return `translate(${b.x - x}px,${b.y - y}px) scale(${b.w / w})`; },
  close() {
    const el = this.el; if (!el) return; this.el = null; this.off(); el.style.pointerEvents = "none"; const s = this.src, b = s?.isConnected && !s.closest("[inert]") ? Stage.box(s) : null; if (b) move(el.firstChild, [{ transform: "none" }, { transform: this.to(b) }], "quick", { keep: true });
    fade(el, 1, 0, b ? 220 : 140).then(() => el.remove()); if (el.contains(document.activeElement) && this.back?.isConnected) this.back.focus({ preventScroll: true });
  },
};

/** Pictures that stay above everything while you work. */
const Pins = {
  add(c, from) {
    const f = frameOf(c.edit), w = Math.max(120, Math.min(380, f.w, f.w * Stage.H * .6 / f.h)), p = { c, w, h: w * f.h / f.w, x: Stage.W * .5 - w / 2 + Math.random() * 40, y: 96 + Math.random() * 40, o: 1 }, cv = canvas(1, 1); const draw = () => thumb(c, p.w, p.h, { into: cv, cover: false }); draw(); if (!this.on) this.on = [Keys.push(k => this.key(k)), addEventListener("resize", () => requestAnimationFrame(() => $$(".pinned").forEach(e => e.put())))];
    const lock = () => { el.classList.add("locked"); el.inert = true; Toast.show("lock", "Locked. Clicks go through. Unlock from the menu bar.", { label: "Unlock", go: () => this.unlock(), ms: 6000 }); }, edit = () => Act.edit(c, Stage.box(cv)), unpin = () => { const had = el.contains(document.activeElement); el.inert = true; el.classList.add("leaving"); fade(el, 1, 0, 140).then(() => el.remove()); if (had) $$(".pinned:not(.leaving,.locked)").at(-1)?.focus(); };
    const tools = h("div.pin-tools.glass", {}, h("span.pin-o", { "data-tip": "Opacity" }, icon("sun", 14), slider(1, v => { p.o = v; el.style.setProperty("--o", v); }, { min: .2, max: 1, label: "Opacity" })), iconBtn("lock", "Lock in Place", lock, { size: 15 }), iconBtn("copy", "Copy", () => Act.copy(c), { size: 15, key: "⌘C" }), iconBtn("pen", "Edit", edit, { size: 15, key: "⏎" }), iconBtn("close", "Unpin", unpin, { size: 15, key: "⌫" }));
    const el = h("div.pinned", { role: "group", tabindex: "0", "aria-label": `Pinned picture, ${c.name}`, ondblclick: e => { if (!e.target.closest(".pin-tools")) edit(); }, oncontextmenu: e => { e.preventDefault(); const q = Stage.pt(e); Pop.open(e.button === 2 ? { x: q.x, y: q.y } : el, menu([{ label: "Copy", key: "⌘C", go: () => Act.copy(c) }, { label: "Edit", key: "⏎", go: edit }, { label: "Lock in Place", go: lock }, "-", { label: "Unpin", key: "⌫", go: unpin }]), { align: "start", gap: 2 }); } }, cv, tools, h("i.pin-size"));
    // Some of it always stays on screen, and so do its tools.
    const put = () => { p.x = clamp(p.x, 48 - p.w, Stage.W - 48); p.y = clamp(p.y, 32, Stage.H - 48); el.style.transform = `translate(${p.x}px,${p.y}px)`; el.style.width = p.w + "px"; el.style.height = p.h + "px"; cv.style.width = "100%"; cv.style.height = "100%"; const low = p.y < 76; el.classList.toggle("low", low); el.classList.toggle("in", low && p.y + p.h + 52 > Stage.H); const half = tools.offsetWidth / 2; if (half) tools.style.left = clamp(p.w / 2, 8 + half - p.x, Stage.W - 8 - half - p.x) + "px"; };
    Object.assign(el, { put, unpin, edit, draw, p, cap: c }); $("#pins").append(el); put(); if (from) move(cv, [{ transform: `translate(${from.x - p.x}px,${from.y - p.y}px) scale(${from.w / p.w})` }, { transform: "none" }], "soft"); cv.style.transformOrigin = "0 0";
    el.addEventListener("pointerdown", e => { if (e.button || e.target.closest(".pin-tools")) return; e.preventDefault(); if (el.nextSibling) $("#pins").append(el); const o = { ...p }, size = e.target.classList.contains("pin-size"); el.classList.add("held"); drag(e, (q, { dx, dy }) => { if (size) { p.w = clamp(o.w + dx, 120, 900); p.h = p.w * o.h / o.w; } else { p.x = o.x + dx; p.y = o.y + dy; } put(); }, () => { size && (draw(), put()); setTimeout(() => el.classList.remove("held"), e.pointerType === "touch" ? 4000 : 0); }); }); return el;
  },
  /** Arrows move a focused pin, ⌥ with arrows resizes it. */
  key(k) {
    const a = document.activeElement, el = a?.closest?.(".pinned"); if (!el || k.typing || Pop.cur || Look.el) return false; const z = k.all.replace("⌃", "⌘"), p = el.p, own = a === el, arrow = own && { "←": [-1, 0], "→": [1, 0], "↑": [0, -1], "↓": [0, 1] }[k.k];
    if (arrow && !k.e.metaKey && !k.e.ctrlKey) { const n = k.e.shiftKey ? 10 : 1; if (k.e.altKey) { p.w = clamp(p.w + (arrow[0] + arrow[1]) * n * 4, 120, 900); const f = frameOf(el.cap.edit); p.h = p.w * f.h / f.w; el.draw(); } else { p.x += arrow[0] * n; p.y += arrow[1] * n; } el.put(); return true; }
    const go = { "⌘C": () => Act.copy(el.cap), "⌘W": el.unpin, Delete: el.unpin, "⌘E": el.edit, Esc: own ? el.unpin : () => el.focus(), ...(own ? { Return: el.edit } : {}) }[z]; if (go) { go(); return true; } return false;
  },
  get locked() { return $$(".pinned.locked").length > 0; },
  unlock() { for (const el of $$(".pinned.locked")) { el.classList.remove("locked"); el.inert = false; } say("Unlocked"); },
};
