# Snipbara, the look

A working model of the whole app in the browser. It has no build step and no dependencies.
Open `index.html`, or serve the folder:

```bash
python3 -m http.server 4173 --bind 127.0.0.1 --directory design
```

**Check** at the top walks through what changed last, one small task at a time. `#check-all` in the address shows every task. Point at anything that bothers you and write a note. The notes stay in that browser, and Copy Notes at the end gives them as text.

**Screens** jumps to every state. The button beside it switches light and dark. Both are only for looking around.
Copying, saving and sharing are pretend. The shop and the chat are drawn on a canvas as a function of time, so captures, playback, search and blur really work on them.

## Decisions to carry into the app

- **Capturing is the app, and it waits to be asked.** Opening Snipbara brings up the bar and nothing else. The screen doesn't dim, the pointer stays a pointer and the apps behind it still work. Picking a target or pressing ⇧⌘1 starts a capture. There is no home window, and the bar goes away afterwards. Closing the editor brings it back, because the next capture is the way on. It doesn't take the keyboard then, so a paste right after a copy still goes to the chat.
- **One bar.** Choosing, counting down, recording and "done" are the same object changing shape at the bottom of the screen. Picture or Recording comes first, and only options that fit that choice are shown.
- **No feature is only a key.** Pointing at a window while choosing a recording brings up **Hide Window** on that window, with its key beside the words. A covered window says that it is not in the recording. The key answers even when it can't do anything, and says why.
- **A tip comes right after the long way.** Covering three things by hand, taking the same area twice, taking it again after something changed or collecting parts of a page brings one sentence and a button that does it. There is no tour. A tip comes once, at most one a day, never during a capture, and not at all once its feature was used or tips are off in Settings.
- **Muted means not recorded.** While recording, the sound levels on the bar are also the mute buttons, and the camera has one to hide it. What happens in between is never written to the file.
- **Past captures are a thumbnail, not a place**, like the corner of a phone's camera. The last one sits at the start of the bar. A click, R or ⌘0 grows the bar into a strip with the newest one already chosen, so Return edits and ⌘C copies and closes. Every picture can be dragged straight into another app.
- **Nothing is shown before it can do something.** Undo and redo join the editor's toolbar with the first change, beside the rest, so nothing moves.
- **You see where things go.** A capture flies from where it was taken to the bottom right corner. After nine seconds it leans into the right edge with a corner still showing.
- **Nothing covers the picture.** Card actions sit below it. In the editor the tools are in the toolbar and their options float just under it.
- **One inspector, three tabs.** Look, Sound and Review. Open or closed is remembered.
- **A button puts it there, dragging makes it fit.** Cut, Speed and Zoom In are always beside the play button. Each one adds a part where the playhead is, with ends to drag. Nothing has to be selected first, and dragging on the strip only moves the playhead. What a cut takes out stays visible as a striped part that can be brought back. Yellow ends take time away, as in Photos and QuickTime.
- **Text is handled where it is.** Typing happens on the picture. The corners make it bigger, the sides wrap it and its frame moves it, also while typing. A click on chosen text puts the cursor there. After a new text the pointer is back, because the next thing is to move it.
- **The ways out have names.** Save… and Copy are words beside each other at the end of the toolbar. Only Copy is accented.
- **A change on the bar changes only that.** Muting or pausing never fades or redraws the whole bar.
- **Esc goes back one step.** It puts a drag back, ends typing or lets go of what is chosen, one press at a time. With nothing left to put down it closes an editor that someone only looked at. After a change it takes ⌘W, which keeps the work, because Esc is easily pressed once too often. Then Esc says so.
- **Everything works without a mouse.** Tab reaches it, arrows move or change it, and the ring shows only while keys are used.
- **Color means something.** Controls are neutral. Each window has one accented button. Red is for recording, and red text for what cannot be undone.
- **The capybara** looks over the bar while you choose, keeps its light on while recording and sleeps while paused. Settings can turn it off.

## At home on macOS 27

Sizes, corners and colors were read from AppKit on macOS 27.3, not guessed: windows are 16 round with a 52 toolbar, controls are 20, 24, 28 or 36 high with 13 pt text, the smallest text is 10 pt.

| Rule | Here | In the app |
| --- | --- | --- |
| Glass is only for controls that float over content, and never on glass | The bar, tool options, the card, toasts | `NSGlassEffectView`, with `effectIsInteractive` for the press, inside an `NSGlassEffectContainerView` |
| Text reads over anything | At least 4.5 to 1 for text and 3 to 1 for icons on glass, over pure black and pure white. System secondary text is lighter than that, so ours is darker | Our own text colors on the glass, checked over a black and a white window |
| Corners share a center | The bar is 60 high with 36 high capsules 12 inside it. The card is 18, its picture 12, the gap 6 | `NSViewCornerConfiguration` with `containerConcentric` |
| Use the system's window | 16 round, resizable, comes back where you left it | A normal `NSWindow` with a unified `NSToolbar` around our own canvas |
| At most three toolbar groups and one prominent button at the end | Tools, undo and redo, then inspector and share. Save… is a button with a word, and Copy is prominent | `NSToolbarItemGroup`, item style `.prominent` |
| Choosing a value looks different from switching a view | Filled segments, or outlined tabs | `NSSegmentedControl.role`, `.valueSelection` or `.tabs` |
| Everything in a toolbar is also in the menu bar | Eight menus that never change their order | `NSMenu` |
| Menus have few icons | Only pictures of recent captures | `NSMenuItem.preferredImageVisibility` for those |
| The menu bar icon opens a menu | A plain menu | `NSStatusItem.menu` |
| Settings have panes across the top and fit the pane | Five panes, minimize and zoom are dimmed | `NSWindow.toolbarStyle = .preference` |
| Follow the system instead of offering a second switch | No theme or motion setting | `effectiveAppearance`, `controlAccentColor`, and the reduce motion, reduce transparency and contrast settings |
| A Mac can have a touch display | Taps show what hover shows. Targets grow, controls don't | Gesture recognizers and `NSScreen.touchCapabilities` |

Teal is Snipbara's accent. When someone picks their own accent color in System Settings, use theirs.
The icons here are Lucide. On a Mac the app can use SF Symbols for the same ideas. Windows and Linux keep Lucide, because Apple licenses its symbols for Apple platforms only.
The app icon still has to be made in layers with Icon Composer for the light, dark, clear and tinted looks.

Read: [Human Interface Guidelines](https://developer.apple.com/design/human-interface-guidelines/), [Adopting Liquid Glass](https://developer.apple.com/documentation/technologyoverviews/adopting-liquid-glass), [AppKit updates](https://developer.apple.com/documentation/updates/appkit).

## Where things are

| File | What |
| --- | --- |
| `STANDARDS.md` | What every screen and button has to pass |
| `css/base.css` | Colors, glass, buttons, menus |
| `js/core.js` | Springs (`FEEL`), keyboard layers, controls, preferences |
| `js/bar.js`, `js/select.js` | The bar, the capybara, choosing an area, countdown |
| `js/record.js` | Pictures, recording, scrolling capture |
| `js/tips.js` | The tips and when they come |
| `js/shelf.js` | Cards, actions, quick look, pins |
| `js/recents.js` | The strip with past captures |
| `js/windows.js` | Settings, first run, menu bar |
| `js/editor.js`, `js/timeline.js` | The editor, the timeline and the side panels |
| `js/check.js`, `css/check.css` | The guided check, not part of the app |
| `js/scene.js`, `js/capture.js` | The pretend desktop and the painter for captures |
