// One thing worth knowing, right after someone did it the long way.
// No tour and no badges: whoever never takes the long way never sees a tip.
"use strict";

const Tips = {
  /** One that was shown, or whose feature was used, never comes. `last` is when the newest one came. */
  DAY: 864e5, seen: new Set(), last: 0,
  all: {
    last: () => ["You can take the same area again without dragging", { key: Prefs.shortcuts.last }],
    scroll: () => ["Snipbara can capture a whole page while you scroll", { label: "Capture a Page", go: () => Select.open({ mode: "pic", target: "scroll" }) }],
    private: () => ["Snipbara can find emails, card numbers and addresses for you", { label: "Look for Them", go: () => { if (Editor.win) { Editor.openPanel("private"); Editor.scanNow(); } } }],
  },
  used(id) { this.seen.add(id); clearTimeout(this.timer); },
  reset() { this.seen.clear(); this.last = 0; clearTimeout(this.timer); },

  // ------------------------------------------------------------ the long way
  /** The same place twice. If the page moved in between, someone is collecting its parts. */
  took(c) {
    const own = Caps.all.filter(q => !q.sample && !q.gone && !q.long), p = own[own.indexOf(c) - 1]; if (!p || c.long) return; const a = p.area, b = c.area, w = Math.min(a.x + a.w, b.x + b.w) - Math.max(a.x, b.x), hh = Math.min(a.y + a.h, b.y + b.h) - Math.max(a.y, b.y), both = Math.max(0, w) * Math.max(0, hh);
    if (both / (a.w * a.h + b.w * b.h - both) < .8) return; const at = q => Scene.state(q.log, q.kind === "pic" ? q.t : q.t0).scroll; if (at(p) !== at(c)) this.due("scroll"); else if (!c.only) this.due("last");
  },
  /** Three things covered by hand on one picture. */
  covered(c) { if (c.edit.marks.filter(m => ["blur", "pixel", "redact"].includes(m.type)).length >= 3) this.due("private"); },

  // ------------------------------------------------------------ when it comes
  /** A moment later, and only if nothing else is going on. A missed one waits for the next time. */
  due(id) { if (!Prefs.tips || this.seen.has(id) || Date.now() - this.last < this.DAY) return; clearTimeout(this.timer); this.timer = setTimeout(() => this.quiet && this.show(id), 1500); },
  get quiet() { return !(Rec.on || Select.on || Scroller.on || Recents.on || Count.end || Toast.el || Pop.cur || Look.el || Sheet.el || Editor.typing || $(".alert-back") || document.body.classList.contains("dragging")); },
  show(id) { const [text, more] = this.all[id](); this.seen.add(id); this.last = Date.now(); Toast.show("bulb", text, { ...more, ms: 10000, shut: "Close Tip" }); },
};
