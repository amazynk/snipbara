// Not part of the app. A column beside the desktop that opens one thing at a time,
// says what to try, and keeps what you point at. It loads first, so that pointing
// at something never presses it.
"use strict";

const Check = {
  on: /^#check/.test(location.hash), all: location.hash === "#check-all", W: 320, KEY: "snipbara-check-3", pointing: false, spot: null,

  /** Each step ticks itself off. `s` remembers how things were when the task began.
      `again` marks what changed last. #check shows only those, #check-all everything. */
  tasks: [
    { id: "leave", again: true, screen: "start", title: "Leave a window out", steps: [
      ["Choose Recording, then Area. Point at the chat and press Hide Window.", s => s.h ||= Select.on && Select.left.has("chat")],
      ["Drag over both windows and press Record.", s => s.rec ||= Rec.on && Rec.left.length > 0],
      ["Press Stop, then Edit on the card. The chat isn’t in it.", s => s.rec && !!Editor.win && Editor.c.left?.includes("chat")]],
      ask: ["The button on the window:", "Good", "In the Way"] },
    { id: "tip-private", again: true, screen: "picture", title: "A tip after covering by hand", steps: [
      ["Choose Blur or Hide and cover three things on the picture, one by one.", () => Editor.win && Editor.e.marks.filter(m => ["blur", "pixel", "redact"].includes(m.type)).length > 2],
      ["Wait a moment. Press Look for Them in the tip.", s => !!Editor.scan]],
      ask: ["The tip:", "Helpful", "Annoying"] },
    { id: "tip-last", again: true, screen: "start", title: "A tip after the same area twice", steps: [
      ["Click Area and drag over part of the shop.", s => Caps.all.length > s.caps],
      ["Press ⇧⌘1 and drag over the same part again. It is still marked.", s => Caps.all.length > s.caps + 1],
      ["Wait for the tip, then press ⇧⌘6.", s => Caps.all.length > s.caps + 2]],
      ask: ["The tip:", "Helpful", "Annoying"] },
    { id: "tip-scroll", again: true, screen: "start", title: "A tip after parts of a page", steps: [
      ["Click Window and take the shop.", s => Caps.all.length > s.caps],
      ["Scroll the shop down, press ⇧⌘1 and take it again.", s => Caps.all.length > s.caps + 1],
      ["Wait for the tip and press Capture a Page.", () => Select.on && Prefs.target === "scroll"]],
      ask: ["The tip:", "Helpful", "Annoying"] },
    { id: "open", screen: "start", title: "Opening Snipbara", steps: [
      ["Look at the screen. Only the bar should be there, nothing dimmed.", s => s.age > 2500],
      ["Click Area, then press Esc.", s => { s.a ||= Select.on; return s.a && !Select.on && Bar.name === "rest"; }]] },
    { id: "picture", screen: "start", title: "Take a picture", steps: [
      ["Click Area and drag over part of the shop.", s => Caps.all.length > s.caps],
      ["A card lands in the corner. Drag it into the chat.", () => Scene.log.some(e => e.type === "msg")]] },
    { id: "recents", screen: "start", title: "Find an old capture", steps: [
      ["Click the small picture at the start of the bar.", s => s.r ||= Recents.on],
      ["Move over the pictures, choose another one and press Copy.", s => s.r && !!Clip.cur?.cap]] },
    { id: "record", screen: "start", title: "Record something", steps: [
      ["Choose Recording, click Window and pick the shop. Press Record.", s => s.rec ||= Rec.on],
      ["Mute the microphone, then turn it back on.", s => { s.m ||= Rec.on && Rec.muted("mic"); return s.m && !Rec.muted("mic"); }],
      ["Press Stop.", s => s.rec && !Rec.on && Caps.all.length > s.caps]] },
    { id: "markup", screen: "picture", title: "Mark up a picture", steps: [
      ["Draw an arrow on the picture.", s => s.fresh("arrow")],
      ["Give it another color.", s => { const m = s.fresh("arrow"); if (!m) return false; s.color ||= m.color; return m.color !== s.color; }],
      ["Write some text on it.", s => !!s.fresh("text")?.text],
      ["Undo one step.", () => Editor.c?.next.length > 0]] },
    { id: "crop", screen: "picture", title: "Crop and backdrop", steps: [
      ["Crop the picture and press Done.", s => JSON.stringify(Editor.e?.crop) !== s.crop && Editor.tool !== "crop"],
      ["Choose a backdrop at the right.", () => !!Editor.e?.bg],
      ["Change its padding.", () => Editor.e?.bg && Math.abs(Editor.e.bg.pad - .06) > .004]] },
    { id: "text", screen: "picture", title: "Text on a picture", steps: [
      ["Write some text on the picture.", s => !!s.fresh("text")?.text],
      ["Make it bigger.", s => { s.size ||= textSize(Editor.style.text); const m = s.fresh("text"); return !!m && textSize(m) > s.size; }],
      ["Change a word in it.", s => { const m = s.fresh("text"); if (!m?.text) return false; s.word ||= m.text; return m.text !== s.word; }],
      ["Move it somewhere else.", s => { const m = s.fresh("text"); if (!m?.text) return false; s.spot ||= [m.x, m.y]; return !Editor.typing && Math.hypot(m.x - s.spot[0], m.y - s.spot[1]) > 30; }]],
      ask: ["Ten tools in one row at the top:", "Fine", "Too Many"] },
    { id: "private", screen: "picture", title: "Hide private details", steps: [
      ["Open Review at the right and press Look for Them.", () => !!Editor.scan],
      ["Cover what it found.", s => !!(s.fresh("redact") || s.fresh("blur") || s.fresh("pixel"))]] },
    { id: "trim", screen: "video", title: "Cut a recording", steps: [
      ["Shorten the start or the end.", s => JSON.stringify(Editor.e?.trim) !== s.trim],
      ["Cut a piece out of the middle.", () => Editor.e?.cuts.length > 0],
      ["Change how much is cut.", s => { const k = Editor.e?.cuts[0]; if (!k) return false; s.cut ||= k.b - k.a; return Math.abs(k.b - k.a - s.cut) > 60; }],
      ["Play it.", s => s.p ||= s.age > 1500 && !!Editor.playing && Editor.e.cuts.length > 0]] },
    { id: "explain", screen: "video", title: "Zooms and captions", steps: [
      ["Press Zoom In on Clicks and watch.", () => Editor.e?.zooms.length > 0],
      ["Open Sound at the right and write captions.", () => !!Editor.e?.caps]] },
    { id: "save", screen: "video", title: "Save it", steps: [
      ["Make the file half as big.", () => Editor.e?.out.scale === .5],
      ["Save it to the Desktop.", () => !!Editor.c?.saved]] },
    { id: "settings", screen: "settings", title: "Settings", steps: [
      ["Look through all five panes.", s => (s.panes ||= new Set()).add(Settings.page).size === 5],
      ["Switch to dark with the moon at the top, and look again.", s => Prefs.theme !== s.theme]] },
    { id: "free", screen: "start", title: "Anything else", steps: [
      ["Click around for a minute. Point at whatever bothers you.", () => false]] },
  ],

  // ------------------------------------------------------------ keeping the notes
  load() { try { return JSON.parse(localStorage.getItem(this.KEY)) || {}; } catch { return {}; } },
  save() { localStorage.setItem(this.KEY, JSON.stringify(this.state)); },
  toggle() { location.hash = this.on ? "" : "check"; location.reload(); },
  init() {
    if (!this.on) return; if (!this.all) this.tasks = this.tasks.filter(t => t.again); this.state = { i: 0, notes: [], seen: {}, answers: {}, ...this.load() };
    this.el = document.createElement("aside"); this.el.id = "check"; this.el.setAttribute("aria-label", "Check the prototype"); this.box = document.createElement("div"); this.box.id = "check-mark"; document.body.append(this.el, this.box);
    this.open(Math.min(this.state.i, this.tasks.length)); setInterval(() => this.look(), 250);
  },
  /** Every task starts from the same place, however often you do it. */
  open(i) {
    if (this.area?.value.trim()) this.keep(); this.state.i = i; this.stopNote(); this.save(); const t = this.tasks[i]; this.s = null; this.ticks = []; this.paint(); if (!t) return;
    Dev.reset(); Caps.all = []; Act.undone = []; Clip.cur = null; Prefs.mode = "pic"; Dev.run(t.screen); clearTimeout(this.timer);
    this.timer = setTimeout(() => { const e = Editor.win && Editor.e, had = new Set((e?.marks || []).map(m => m.id)), t0 = performance.now(); this.s = { caps: Caps.all.length, crop: JSON.stringify(e?.crop), trim: JSON.stringify(e?.trim), theme: Prefs.theme, get age() { return performance.now() - t0; }, fresh: type => Editor.e?.marks.findLast(m => m.type === type && !had.has(m.id)) }; }, 800);
  },
  look() {
    const t = this.tasks[this.state.i]; if (!t || !this.s) return;
    t.steps.forEach(([, done], n) => { if (this.ticks[n]) return; let ok = false; try { ok = !!done(this.s); } catch {} if (ok) { this.ticks[n] = true; this.el.querySelectorAll(".ck-steps li")[n]?.classList.add("did"); } });
  },

  // ------------------------------------------------------------ the column
  paint() {
    const S = this.state, t = this.tasks[S.i], B = (label, go, cls = "") => h(`button.btn${cls}`, { type: "button", onclick: go }, label), count = this.tasks.length;
    const bars = h("div.ck-bars", {}, this.tasks.map((q, i) => h(`button${i === S.i ? ".now" : S.seen[q.id] ? ".seen" : ""}`, { type: "button", title: q.title, "aria-label": `${i + 1}. ${q.title}`, onclick: () => this.open(i) })));
    const head = h("div.ck-head", {}, h("small", {}, t ? `${S.i + 1} of ${count}` : "Finished"), h("span.grow"), h("button.link", { type: "button", onclick: () => this.toggle() }, "Close"));
    if (!t) return this.el.replaceChildren(head, bars, h("h2", {}, "That was everything"), h("p", {}, "Your notes stay in this browser. Copy them to take them with you."), this.list(S.notes, true), h("div.ck-foot", {}, B("Start Over", () => { this.state = { i: 0, notes: [], seen: {}, answers: {} }; this.open(0); }), this.copyB = B("Copy Notes", () => this.copy(), ".ink")));
    const mine = S.notes.filter(n => n.task === t.id), steps = h("ol.ck-steps", {}, t.steps.map(([text], n) => h(`li${this.ticks[n] ? ".did" : ""}`, {}, h("i", {}, icon("check", 11, 3)), h("span", {}, text))));
    const ask = t.ask && h("div.ck-ask", {}, h("span", {}, t.ask[0]), h("div", {}, t.ask.slice(1).map(a => B(a, () => { S.answers[t.id] = a; this.save(); this.paint(); }, S.answers[t.id] === a ? ".small.ink" : ".small"))));
    this.area = !this.pointing ? null : h("textarea", { rows: 3, "aria-label": "What bothers you?", placeholder: this.spot ? "What’s wrong with it?" : "Click the spot on the left, then write what’s wrong" });
    if (this.area) this.area.value = this.draft || "";
    this.el.replaceChildren(...[head, bars, h("h2", {}, t.title), steps, ask, this.list(mine),
      this.area && h("div.ck-note", {}, h("b", {}, this.spot ? `About: ${this.spot.name}` : "Click what bothers you"), this.area, h("div", {}, B("Cancel", () => { this.stopNote(); this.paint(); }, ".small"), B("Keep Note", () => this.keep(), ".small.ink"))),
      h("div.ck-foot", {}, this.pointing ? null : B("Point at a Problem", () => { this.pointing = true; this.spot = null; this.draft = ""; document.body.classList.add("pointing"); this.paint(); }), h("span.grow"), S.i ? B("Back", () => this.open(S.i - 1), ".bare") : null, B(mine.length ? "Next" : "Looks Good", () => { if (this.area?.value.trim()) this.keep(); S.seen[t.id] = S.notes.some(n => n.task === t.id) ? "noted" : "good"; this.open(S.i + 1); }, this.pointing ? "" : ".ink"))].filter(Boolean));
    if (this.area) setTimeout(() => this.area?.focus());
  },
  list(notes, all) { return notes.length ? h("ul.ck-list", {}, notes.map(n => h("li", { onpointerenter: () => !all && this.show(n), onpointerleave: () => this.show(null) }, h("div.grow", {}, all && h("small", {}, this.tasks.find(t => t.id === n.task)?.title), h("span", {}, n.text), n.name && h("small", {}, n.name)), h("button.link", { type: "button", "aria-label": `Remove note: ${n.text}`, onclick: () => { this.state.notes = this.state.notes.filter(q => q !== n); this.save(); this.show(null); this.paint(); } }, "Remove")))) : null; },

  // ------------------------------------------------------------ pointing
  name(el) {
    const e = el.closest("button,input,textarea,[role=slider],[role=switch],[role=button],[data-tip]") || el, text = e.getAttribute("aria-label") || e.dataset?.tip || (e.id === "desk" ? "The screen behind" : e.textContent.trim().replace(/\s+/g, " "));
    return (text || { stage: "The picture" }[e.className] || e.closest("[aria-label]")?.getAttribute("aria-label") || e.className || e.tagName).slice(0, 48);
  },
  path(el) { const p = []; for (let n = el; n && n.id !== "root" && p.length < 5; n = n.parentElement) p.unshift(n.tagName.toLowerCase() + (n.id ? "#" + n.id : "") + [...n.classList].map(c => "." + c).join("")); return p.join(" > "); },
  outline(b, solid) { Object.assign(this.box.style, b ? { display: "block", left: b.left - 3 + "px", top: b.top - 3 + "px", width: b.width + 6 + "px", height: b.height + 6 + "px" } : { display: "none" }); this.box.classList.toggle("solid", !!solid); },
  show(n) { this.outline(n?.box ? { left: n.box.x * Stage.k, top: n.box.y * Stage.k, width: n.box.w * Stage.k, height: n.box.h * Stage.k } : null, true); },
  choose(e) {
    const el = e.target.closest?.("button,input,[role=slider],[role=switch],.card,.pop,.toast") || e.target, b = Stage.box(el), p = Stage.pt(e); this.draft = this.area?.value || "";
    this.spot = { name: this.name(el), path: this.path(el), x: Math.round(p.x), y: Math.round(p.y), box: Object.fromEntries(Object.entries(b).map(([k, v]) => [k, Math.round(v)])) }; this.outline(el.getBoundingClientRect(), true); this.paint();
  },
  keep() {
    const text = this.area.value.trim(); if (!text && !this.spot) return this.area.focus();
    this.state.notes.push({ task: this.tasks[this.state.i].id, text: text || "(no words)", ...(this.spot || {}), size: [Stage.W, Stage.H], theme: Prefs.theme, bar: Bar.name || null, window: Win.top?.id || null, tab: Win.top?.id === "editor" ? Editor.tab : null, tool: Win.top?.id === "editor" ? Editor.tool : null });
    this.stopNote(); this.save(); this.paint();
  },
  stopNote() { this.pointing = false; this.spot = null; this.draft = ""; this.area = null; document.body?.classList.remove("pointing"); if (this.box) this.outline(null); },
  /** For when the prototype is open somewhere Claude can't look. */
  text() { const S = this.state; return [...S.notes.map(n => `- ${this.tasks.find(t => t.id === n.task)?.title}: ${n.text}${n.name ? ` [${n.name}]` : ""}`), ...Object.entries(S.answers).map(([id, a]) => `- ${this.tasks.find(t => t.id === id).ask[0]} ${a}`), `- Looked good: ${this.tasks.filter(t => S.seen[t.id] === "good").map(t => t.title).join(", ") || "nothing yet"}`].join("\n"); },
  copy() { navigator.clipboard.writeText(this.text()).then(() => this.copyB.textContent = "Copied", () => this.copyB.textContent = "Couldn’t Copy"); },

  guard(e) {
    if (!this.on || !this.el) return; const mine = e.target.closest?.("#check");
    // A click in the column leaves the app as it is: menus stay open and the keyboard stays where it was.
    if (mine) { if (e.type === "pointerdown") e.stopImmediatePropagation(); if (e.type === "mousedown" && e.target.closest("button")) e.preventDefault(); return; }
    if (!this.pointing) return; e.stopImmediatePropagation(); if (e.type !== "wheel") e.preventDefault(); if (e.target === document.documentElement || e.target === document.body) return;
    if (e.type === "pointermove" && !this.spot) this.outline((e.target.closest?.("button,input,[role=slider],[role=switch],.card,.pop,.toast") || e.target).getBoundingClientRect()); if (e.type === "pointerdown") this.choose(e);
  },
  key(e) {
    if (!this.on || !this.el) return; const mine = e.target.closest?.("#check"); if (!mine && !this.pointing) return; e.stopImmediatePropagation();
    if (e.key === "Escape" && this.pointing) { e.preventDefault(); this.stopNote(); this.paint(); } else if (e.key === "Enter" && e.target === this.area && !e.shiftKey) { e.preventDefault(); this.keep(); }
  },
};
for (const type of ["pointerdown", "pointerup", "pointermove", "pointerover", "mousedown", "mouseup", "click", "dblclick", "contextmenu", "wheel"]) addEventListener(type, e => Check.guard(e), { capture: true, passive: false });
addEventListener("keydown", e => Check.key(e), true);
