// What you captured before. Not a place to go: the bar grows into a strip, and shrinks back.
"use strict";

const Recents = {
  on: false, query: "",
  /** Newest first. It opens with the newest one chosen, so Return and Copy work right away. */
  open({ back = false } = {}) {
    if (this.on || Rec.on || Scroller.on) return; if (!Caps.shown.length) { Toast.show("camera", "Nothing captured yet", { label: "Capture", go: () => Select.open({}) }); return; }
    Pop.close(); Toast.close(); this.back = Select.on ? back && "pick" : (back || Bar.name === "rest") && "rest"; this.opener = document.activeElement; if (Select.on) Select.close(true); this.on = true; this.query = ""; this.finding = false; this.cur = Caps.shown[0]; Shelf.dim(true); Win.showAll();
    this.film = h("div.film", { role: "listbox", "aria-label": "Recent captures" }); this.film.addEventListener("wheel", e => { if (Math.abs(e.deltaY) > Math.abs(e.deltaX)) { this.film.scrollLeft += e.deltaY; e.preventDefault(); } }, { passive: false });
    this.foot = h("div.re-foot"); this.fill(); Bar.show("recents", h("div.recents", { style: `width:${Math.min(Stage.W - 40, 1060)}px` }, this.film, this.foot)); Bar.hint(); Bar.peek(false);
    this.off = Keys.push(k => this.key(k)); this.away = e => { if (!e.target.closest("#bar,.pop,#look,.toast,#dev")) this.close(); }; addEventListener("pointerdown", this.away, true); setTimeout(() => this.on && !this.finding && !this.foot.contains(document.activeElement) && this.at()?.focus({ preventScroll: true }), 90);
  },
  /** Esc goes back to the bar if that is where you came from. */
  close(back) {
    if (!this.on) return; const held = Bar.el.contains(document.activeElement), shown = held && document.activeElement.matches(":focus-visible"); this.on = false; this.off(); removeEventListener("pointerdown", this.away, true); clearTimeout(this.done); Shelf.dim(false);
    if (back && this.back === "rest") { Select.keyed = true; Select.rest(); if (shown) setTimeout(() => $(".lastshot", Bar.node)?.focus({ preventScroll: true }), 90); return; }
    if (back && this.back) return Select.open({}); Bar.hide(); if (held) { document.activeElement.blur(); this.opener?.isConnected && this.opener !== document.body && !Bar.el.contains(this.opener) && this.opener.focus({ preventScroll: true }); }
  },
  refresh() { if (this.on) Caps.shown.length ? this.fill() : this.close(true); },

  fill() {
    const q = this.query.trim().toLowerCase(), old = this.list ? this.list.indexOf(this.cur) : 0;
    this.list = Caps.shown.filter(c => !q || c.name.toLowerCase().includes(q) || Find.words(c, c.kind === "rec" ? c.dur * .7 : 0).some(w => w.s.toLowerCase().includes(q)));
    if (!this.list.includes(this.cur)) this.cur = this.list[clamp(old, 0, this.list.length - 1)]; const x = this.film.scrollLeft, held = this.film.contains(document.activeElement);
    this.film.replaceChildren(...(this.list.length ? this.list.map(c => this.shot(c)) : [h("p.film-none", {}, `Nothing with “${this.query.trim()}”`)])); this.film.scrollLeft = x; this.paint(); if (held) this.at()?.focus({ preventScroll: true });
  },
  /** Every picture is whole and equally high. Only very long pages are cut, at the bottom. */
  shot(c) {
    const f = frameOf(c.edit), hh = 136, w = Math.round(hh * clamp(f.w / f.h, .62, 1.9)), len = c.kind === "rec" ? h("span.len", {}, icon("play", 9), stamp(Time.total(c))) : null, cv = thumb(c, w, hh);
    const el = h("button.frame", { type: "button", role: "option", tabIndex: -1, "data-id": c.id, "aria-label": c.kind === "rec" ? `${c.name}, recording, ${stamp(Time.total(c))}` : c.name, style: `width:${w}px;height:${hh}px`, onpointerdown: e => this.lift(e, c, el), ondblclick: () => this.edit(c), oncontextmenu: e => { e.preventDefault(); this.pick(c); const p = Stage.pt(e); Pop.open({ x: p.x, y: p.y }, this.more(c, el), { align: "start", side: "above", gap: 2 }); } }, cv, len);
    if (len) { el.addEventListener("pointermove", e => { const b = Stage.box(el), k = clamp((Stage.pt(e).x - b.x) / b.w, 0, 1), T = Time.total(c); thumb(c, w, hh, { t: Time.source(c, k * T), into: cv, px: 1.5 }); len.lastChild.textContent = stamp(k * T); }); el.addEventListener("pointerleave", () => { thumb(c, w, hh, { into: cv }); len.lastChild.textContent = stamp(Time.total(c)); }); } return el;
  },
  pick(c) { this.cur = c; this.paint(); },
  at(c = this.cur) { return $(`.frame[data-id="${c?.id}"]`, this.film); },
  paint(word) {
    const c = this.cur; $$(".frame", this.film).forEach(e => { const on = e.dataset.id === String(c?.id); e.classList.toggle("on", on); e.setAttribute("aria-selected", String(on)); e.tabIndex = on ? 0 : -1; });
    const was = $("input", this.foot), sel = was && was === document.activeElement && [was.selectionStart, was.selectionEnd];
    const inp = this.finding && h("input", { value: this.query, placeholder: "Names, or words inside", "aria-label": "Search", spellcheck: false, oninput: () => { this.query = inp.value; this.fill(); } });
    const left = inp ? h("label.search", {}, icon("search", 15), inp) : h("div.re-name", {}, h("b", {}, c.name), h("small", {}, ago(c.at)));
    keep(this.foot, () => this.foot.replaceChildren(left, h("span.grow"), ...(inp ? [] : [iconBtn("search", "Search", () => this.search(), { key: "⌘F" })]), ...(c ? [iconBtn("more", "More", e => Pop.open(e.currentTarget, this.more(c, this.at()), { side: "above", align: "end" })), button("Edit", { kind: "big", key: "⏎", tip: "Edit", onclick: () => this.edit(c) }), button(word || "Copy", { icon: word ? "check" : "copy", kind: word ? "big did" : "big ink", key: "⌘C", tip: "Copy", onclick: () => this.copy(c) })] : []))); if (sel && inp) { inp.focus(); inp.setSelectionRange(...sel); }
  },
  search() { this.finding = true; this.paint(); const n = $("input", this.foot); n.focus(); n.select(); },
  copy(c) { Act.copy(c); this.paint("Copied"); this.done = setTimeout(() => this.close(), 620); },
  edit(c) { const b = Stage.box(this.at(c)); this.close(); Act.edit(c, b); },
  more(c, el) { return menu([{ label: "Quick Look", key: "␣", go: () => Look.open(c, el) }, { label: `Save to ${Prefs.folder}`, key: "⌘S", go: () => Act.save(c) }, { label: "Share…", go: () => Act.share(c, el) }, c.kind === "pic" && { label: "Pin Above Everything", go: () => { const b = Stage.box(el); this.close(); Pins.add(c, b); } }, "-", { label: "Delete", key: "⌫", go: () => Act.remove([c]) }].filter(Boolean)); },
  /** Drag a picture out. The strip gets out of the way so you can reach what is behind it. */
  lift(e, c, el) {
    if (e.button) return; e.preventDefault(); if (!this.finding) el.focus({ preventScroll: true }); const b = Stage.box(el), chat = Scene.layout(Stage.W, Stage.H)[1]; let g;
    const strip = Stage.box(Bar.el);
    drag(e, (p, { dx, dy, moved, cancelled }) => {
      if (!moved) return; if (!g) { this.pick(c); g = h("div.ghost", { style: `width:${b.w}px;height:${b.h}px` }, thumb(c, b.w, b.h)); $("#root").append(g); document.body.classList.add("dragging"); Bar.b.to({ y: Bar.rest.y + 60, o: 0 }, "quick"); }
      const over = !cancelled && inside(p, chat) && !inside(p, strip) && !Win.at(p); if (over !== Desk.hover) { Desk.hover = over; Scene.dirty = true; } g.style.transform = `translate(${b.x + dx}px,${b.y + dy}px) scale(${over ? .7 : .92})`;
    }, (p, { cancelled }) => { if (!g) return this.pick(c); document.body.classList.remove("dragging"); const over = !cancelled && Desk.hover; Desk.hover = false; Scene.dirty = true; if (over) { fade(g, 1, 0, 140).then(() => g.remove()); Clip.send(c); this.close(); } else { move(g, [{ transform: g.style.transform, opacity: 1 }, { transform: `translate(${b.x}px,${b.y}px)`, opacity: 0 }], "settle", { keep: true }).then(() => g.remove()); Bar.b.to({ y: Bar.rest.y, o: 1 }, "settle"); } });
  },
  key(k) {
    const z = k.all.replace("⌃", "⌘"), c = this.cur, l = this.list, a = document.activeElement, S = Prefs.shortcuts;
    // A shortcut that opens something else puts the strip away first.
    if ([S.capture, S.text, S.last, "⌘,", "⌘O"].includes(z)) { this.close(); return false; }
    if (Pop.cur) { if (z === "Delete" && $(".menu", Pop.cur.el)) { Pop.close(); Act.remove([c]); return true; } return false; }
    if (k.k === "Esc") { if (this.finding) { this.finding = false; this.query = ""; this.fill(); this.at()?.focus({ preventScroll: true }); } else this.close(true); return true; } if (z === "⌘F") { this.search(); return true; }
    if (/^(←|→|Home|End)$/.test(k.k) && !k.m && l.length && !(k.typing && (this.query || k.k.length > 1))) { this.pick(l[clamp({ "←": l.indexOf(c) - 1, "→": l.indexOf(c) + 1, Home: 0, End: l.length - 1 }[k.k], 0, l.length - 1)]); const el = this.at(); if (!k.typing) el.focus({ preventScroll: true }); el.scrollIntoView({ block: "nearest", inline: "center", behavior: calm() ? "auto" : "smooth" }); return true; }
    // A focused button keeps Space and Return for itself.
    if (c && !(/^(Space|Return)$/.test(z) && this.foot.contains(a) && a.matches("button"))) { const go = { Return: () => this.edit(c), ...(k.typing ? {} : { Space: () => Look.open(c, this.at()), "⌘C": () => this.copy(c), "⌘S": () => Act.save(c), Delete: () => Act.remove([c]), "⌘Delete": () => Act.remove([c]) }) }[z]; if (go) { go(); return true; } } return false;
  },
};
