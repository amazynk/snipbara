# What every screen and button has to pass

The [decisions](README.md) say what Snipbara is. This list says how each control behaves. It applies to the prototype and to the app.

## Restraint

- **R1** Capturing is the job. Nothing competes with it, and no screen exists only to show itself.
- **R2** Never take over the screen, move the pointer or cover someone's work unasked.
- **R3** A control appears when it can do something. If its place would jump, it stays and is dimmed, and its tooltip says why.
- **R4** Every view has one clear main thing and one prominent button at most.
- **R5** A fix removes or corrects before it adds. No new features, no decoration, no explaining text where a better label would do.

## Words

- **W1** Every control has a name. A control with only an icon has a tooltip with that same name, and the shortcut if there is one.
- **W2** Buttons, menu items, tabs, tooltips that name a control and window titles use Title Case. Sentences, hints and toasts use sentence case.
- **W3** A button says what happens: Delete, Save, Try Again. Never OK or Yes.
- **W4** One word per action everywhere: Copy, Save, Edit, Share, Pin, Delete, Done, Cancel, Undo.
- **W5** "…" only when more input is needed before anything happens.
- **W6** An error says what happened and what to do, in plain words, with a button that does it.
- **W7** Numbers have units, and similar things are written the same way everywhere.

## Size and place

- **S1** Controls are 20, 24, 28 or 36 high. Text is 13, small text 11, and 10 only inside a badge.
- **S2** Anything clickable is at least 24 by 24 to hit, even if it looks smaller. Handles count.
- **S3** Spacing comes from 4, 6, 8, 12, 16, 20 and 24. Edges line up. Rounded things inside rounded things share a center.
- **S4** Nothing is cut off, overlaps or leaves the screen at 1040 by 700, 1440 by 900 and 1920 by 1200.
- **S5** Nothing moves under the pointer because of a click, unless it is what was clicked.
- **S6** Long text ends in "…" and the whole of it is in a tooltip.

## Color

- **C1** Text is at least 4.5 to 1, icons and the edges of controls that need them 3 to 1, in light and dark, on glass over black and over white.
- **C2** Color is never the only sign. A selected, recording or failed thing also has a shape, a word or an icon.
- **C3** One accented button per window. Red is for recording and for what cannot be undone.

## States

- **T1** Every control has visible rest, hover, pressed, keyboard focus and, where they exist, selected, disabled and busy states.
- **T2** What a control shows is what is true. Changing it anywhere changes it everywhere at once.
- **T3** An empty list, a failed action and a long wait each have a designed state with a way on.

## Keyboard

- **K1** Tab reaches everything that can be clicked, in reading order. Canvas things have a keyboard way too. The bar is the one exception: Tab switches Picture and Recording there, and every other control on it has its own key.
- **K2** Arrow keys move inside a group (segments, tabs, menus, strips, sliders). Tab leaves the group.
- **K3** Return presses the prominent button, Space presses the focused one.
- **K4** Esc closes the newest thing only, and focus goes back to what opened it.
- **K5** A sheet or alert keeps focus inside until it is answered.
- **K6** A shown shortcut works. A shortcut never fires while someone types, and a letter key only works while Snipbara is in front.
- **K7** Standard keys do the standard thing: ⌘C, ⌘S, ⌘Z, ⇧⌘Z, ⌘W, ⌘,, ⌘A, Delete, ⌘Return.

## Pointer

- **P1** The cursor fits: crosshair to draw an area, arrows to resize, open and closed hand to drag. Buttons keep the arrow.
- **P2** Clicking outside closes a menu or popover. A click that closes a menu does not also press what is under it. Popovers with controls let the click through.
- **P3** Every drag shows its result live, and Esc puts things back.
- **P4** Double click and right click do what people expect on pictures, marks and title bars. Nothing is reachable only that way.

## Feedback and forgiveness

- **F1** Every action answers within 100 ms, where the person is looking.
- **F2** Work over a second shows progress and can be cancelled, and the rest stays usable.
- **F3** What can be undone needs no question. What cannot be undone asks once and names what will be lost.
- **F4** Esc, closing a window or a crash never loses work.
- **F5** A toast is for something you could miss. It never repeats what the control already shows, and one with a button stays while the pointer is on it.

## Motion

- **M1** Things come from where they were asked for and go back there. Under 400 ms, except the one trip a capture makes to the corner.
- **M2** Motion never blocks input and can change its mind halfway.
- **M3** With reduced motion, things appear in place.

## For assistive tools

- **A1** Each control has the right role: button, switch, slider, radio in a radio group, tab in a tab list, menu item, option in a list box.
- **A2** State is exposed: `aria-pressed`, `aria-checked`, `aria-selected`, `aria-expanded`, `aria-haspopup`, and slider values in words.
- **A3** Toasts, counting down and progress are announced.
