# How Snipbara is built

Design decisions that the [roadmap](roadmap.md) builds on. See the [guide](guide.md) for current controls, the [engine guide](../crates/snipbara-engine/README.md) for media contracts and the [measurements](measurements.md).

## Capture and edit flow

This is the intended flow. Selection happens on the screen itself. On Mac, and where something can float on Linux, a capture ends on a card in the corner. Windows and other Linux desktops still open the editor.

1. **Select.** One configurable shortcut starts selection. Drag an area, tap Space to target a window, or choose a display. Where the OS requires a picker, start there. Show pixel dimensions and let the arrow keys nudge the selection. Offer the last area again when the source and scale still match.
2. **Record.** On Mac, and where something can float on Linux, one bar at the bottom of the screen changes from choosing to recording. Elsewhere the bar is there while choosing, and the recording runs in a small strip. Show live levels for enabled inputs. Enter starts, Esc cancels. Skip countdowns by default. Show elapsed time, Pause and Stop without putting controls in the clip.
3. **Finish.** Stop puts the capture on a card with Copy, Save and Edit. Without cards it opens the editor. Drag the finished file straight into another app. Queue an early Copy or Save and confirm when the file is actually ready. Keep Save available where file paste is unsupported.
4. **Fix.** Drag either end of the filmstrip to trim. Show the first or last frame that will remain. Shift-drag across the middle to cut a mistake. Crop on the picture. Space plays, arrows step frames, [ and ] set the range. One drag is one undo step. Esc cancels the active gesture. No Apply dialog.

Keep the playhead, selection and keyboard focus stable as thumbnails arrive. Use the same controls for mouse and keyboard, with visible focus, accessible names and generous handle hit areas.

### Backgrounds

`Edit::backdrop` describes the space around the crop and `Edit::output` gives the saved size. The background is a function of the output position. `Edit::finish` evaluates it once for the whole export and lays each finished picture on top. The preview evaluates the same function for the pixels on screen, and the GPU places the picture over it, so scrolling a long page never needs the full background. `Edit::render` still returns only the crop. Recognition and review export use that one.

Behind the capture there is a gradient, a chosen picture or a soft copy of the capture. A chosen picture is reduced to 1920 pixels and stored inside the edit, so an editable copy opens anywhere. The soft copy is 40 cells wide. It counts redacted pixels as black before it blurs, so their colors never reach the background.

A look that someone keeps is one line in the settings, see `src/looks.rs`. Its picture is a file beside them, named after its content, and goes with the last look that has it. A new picture gets its background as an ordinary edit before its card is there, so it can be changed or taken away like any other. If that fails, the picture stays as it was taken.

`margins.rs` in the engine finds the plain space around the content. It takes the color of a corner and counts how far it reaches from each side. **Even Margins** then crops every side to the smallest space. A side that the content touches has none, so that direction stays as it is. Marks count as content.

A rectangle casts an exact shadow. A window or several combined pictures cast one from a small blurred copy of their alpha channel.

An added picture is a mark that is painted before everything else, so black boxes, blurs and searches work on it too. `markup/tie.rs` keeps what hides something on it with that picture when it moves, gets copied or changes its order. When it isn’t clear whether a box belongs to the picture or to the capture below, both places stay covered. `Edit::beside` creates a new still from the cropped picture and an added one, with transparent space between them. It moves the marks, so nothing gets burned in. The earlier capture stays in Recent Captures with its own edit.

Files and links from other apps arrive through `src/macos/links.rs`. winit 0.30 owns the application delegate and doesn't handle them, so the module adds the missing AppKit method to it. Any web page can offer a `snipbara:` link. That is why links only open a selection and why unknown ones do nothing. The share menu and a drag use the same prepared file from `src/app/outbox.rs`.

### File type and size

The format is part of the edit, so copying, dragging, saving, undo and reopening a capture agree on it. One loop in `media/clip.rs` produces the finished pictures for MP4, GIF and the size estimate. Only an MP4 at full size and normal quality can reuse the recorded pictures without encoding them again. Most pictures only say what has changed since the one before, so a copy can’t begin just anywhere, and one that began earlier would hand out what someone cut off. That is why the pictures from a cut to the next whole one are encoded again and the rest is copied behind them. The same goes for the seconds with a drawing, a caption or a zoom, which `Edit::drawn_on` lists. Both have to come from an encoder with the same setup. On the Mac `media/macos/formats.rs` also accepts one that keeps more earlier pictures, because the mode for files is nearly twice as fast as the one for a live recording. If they don’t fit, everything is encoded again.

On the Mac a recording can be copied before its file is complete. The clipboard gets a promise once no more than about 1.5 seconds are left, and whoever pastes waits for the rest. `App::let_go` keeps that work going without its card.

`media/gif.rs` writes the GIF without another dependency. Each picture stores the rectangle that changed with its own palette of up to 255 colors. A color that fills most of an area stays exact, so a white page does not turn gray. Codec noise of up to 5 levels is ignored while things move. Pixels that have come to rest are drawn once more, or scrolled text would leave traces. Pictures fall on whole recording ticks, 30 a second or 15 with **Smaller file**.

A formula can't predict the size of a screen recording. The estimate encodes short samples in the background, and only while the options are open. Most of a GIF's size comes from the few seconds in which much of the picture changes, so its samples go there. The compressed size of each recorded picture already shows where that is, and the MP4 index lists those sizes without decoding anything. An MP4 aims for a steady bitrate instead, so its samples are spread evenly over time.

JPG files come from `media/jpeg.rs`, so every system writes the same ones. It keeps the colors at full resolution, because halving them frays red text. Each row of blocks starts over, which costs a few bytes and lets every core write a part. The codes are fitted to the picture from every eighth row.

### The pointer

The movie keeps the pointer that macOS drew. Recording without it and drawing it on export would mean encoding every clip again, and a finished recording could no longer be copied right after Stop. Instead the recorder runs a second ScreenCaptureKit stream without the pointer and compares both near it. A small `pointer` file beside the movie stores the clean pixels under the pointer with its position, shape and clicks. To change the pointer, the shared painter puts the clean pixels back and draws a new one.

- The two pictures belong together if the display showed them at the same time. A recorded window has its own clock for each stream, up to 6 ms apart. While its content moves, the clean pixels come from the closest picture, and the position from the recent path.
- The watcher runs on its own thread and never delays the encoder. If it fails, the recording continues and the pointer simply can't be changed.
- The file is written once a second. After a crash, everything up to the last complete record counts.
- Clicks come from the state of the buttons, which needs no Accessibility permission. macOS also counts them, but up to 0.3 seconds late and two quick ones at once, so the count only finds taps that were over between two looks. Clicks on Snipbara's own controls are left out.
- Apple documents that the call for the pointer's shape will stop working in a future macOS. The plain arrow is the fallback.
- Wayland sends the pointer beside the picture, so nothing has to be compared. `capture/cursor.rs` draws it into the frame and hands on what it covered, and `pointer/linux.rs` writes that down when the encoder accepts the frame. It has no thread of its own. Clicks are missing, because a Wayland desktop tells other programs nothing about them.
- Windows records the pointer as part of the picture. X11 recordings have none. Both can still draw it from a file made elsewhere.

### Zoom

`media/closeup.rs` turns a list of close-ups into one view of the crop per tick. Close-ups never overlap, and neighbors move straight from one to the next. The renderer paints marks, the pointer and redactions first and enlarges the result, so a zoom can't uncover anything. A background stays still around it. The editor shows the zoom on the GPU, and shows the whole picture while someone draws, crops or changes a zoom.

A close-up that follows the pointer is taken apart into still ones (`shots`) every time someone asks for a view. Nothing is stored, so a trim, a crop or an undo can't leave an old path behind. `along` looks at the pointer ten times a second and skips the moments in which it crosses more than a twelfth of the view, unless a button is down. Places that fit into the middle 70 % of the view together are one shot. The recording is known to its end, so the picture leaves with the pointer and arrives with it. A spring that trails behind it would keep text moving while someone reads.

Suggestions group clicks that are close in time and place. They are ordinary close-ups once added.

### Following content

`Clip::follow` decodes the recording on a worker and looks for the pixels under a mark in every picture. Screen content moves in whole pixels, so there is an exact answer and no need for a motion model. A softened small copy suggests places. About 1000 distinctive pixels of the original then decide between them.

Rows of a table can differ in a single digit. A place counts as certain only when fewer than 0.5% of those pixels clearly differ. Anything else goes into `Followed::unsure`, and the editor jumps to the first such moment. If the content is missing or several places look alike, the mark stays where it was. An average difference is not enough here: it moved a redaction to the neighbouring row without any sign of doubt.

A redaction is a `Markup` like the others. It is painted first and has no end time unless it gets one.

### Keeping edits

An edit is a small JSON file beside its original: `edit` in the folder of a recording, or the name of a screenshot with `.edit`. `Clip::store_edit` writes it and `Clip::stored_edit` checks every value against the original before using it. A damaged edit is never applied. The editor opens the original and says so, while the strip, cards and pins don't show or copy it, because it may hold what someone hid.

In the app only `src/app/keep.rs` writes the edit of an open capture. It does so on a worker once nobody has changed anything for 0.7 seconds, and again when the editor closes. It used to be written only then, so after a crash a covered picture was there uncovered. Every version has a number, because a slow disk must not put an older one over a newer one. An edit that can't be read stays in its file until someone changes something. Opening and closing the capture once deleted it.

`Clip::pack` puts the same files into one `.snipbara` file: a header, then the name, size and bytes of each part. `unpack` accepts only plain names and works in a private folder that disappears on any error, so a hostile file cannot write elsewhere.

### Capture without taking focus on Mac

`src/macos/select.rs` covers every display with a non-activating panel. The panels appear before the first frame and freeze the picture when it arrives, so the user can start dragging at once. Core Animation layers draw the shade and handles, which keeps a drag cheap on a 5K display. The controls for the choice are on the bar.

`src/app/shelf.rs` owns finished captures, `src/macos/card.rs` shows them and `src/macos/glide.rs` moves them with the display’s own clock. A recording moves to its card while the file is still being finalized. Its take gets a `kept` marker, which tells a finished recording apart from an interrupted one. Screenshots are written straight to the `Recent` folder next to `Recovery`.

The bar, its messages and the cards share that spring. macOS can animate a window’s size as well, but it runs beside our fades and can’t turn around halfway with its speed. What is on the bar stands on its lower edge, so the buttons stay in place while the glass grows. Views on the glass need a layer that AppKit made. On a layer of ours, Core Animation adds a fade of the whole surface whenever one of them goes away, and both sizes show at once.

`src/app/recent.rs` owns the strip of past captures. Choosing one there puts it on the same shelf without a card, so copying, saving, sharing and Undo have one implementation. Whoever works with a recording holds its file lock, so the list keeps those handles instead of discovering them again. `Still::glance` and `Recovery::glance` read one picture with its last edit, for the strip and for searching, without opening the capture. A search reads the words on a worker, one capture at a time, and drops them when it closes. macOS sometimes fails on a picture that it reads a second later, so failed ones get another try and the strip says how many are missing.

`src/app/aside.rs` lets someone capture while the editor is open. The open capture is one value, so all of it moves onto a stack in `App::aside`, the window stays where it is but can't be seen or clicked, and the app is in the same state as without an editor. Another capture can put another editor on that stack. Once the new capture needs neither the bar nor the screen, the editor comes back. If the new capture is opened instead, it takes the window. macOS finishes hiding the app only after the selection is on the screen, and gives the keyboard to the app from before. `App::keep_keys` takes it back for the selection. A full-screen editor goes back to the desktop first, because its own Space would be black without it.

The capture stream leaves the pointer out until recording starts, so screenshots never contain it.

A picture of a window comes from `Session::still`, which asks macOS for one picture and opens no stream. While a stream runs, macOS puts a sharing symbol over the window's buttons, and the picture would show it.

The selection works on the first picture of the stream, which `Session::latest` keeps. A capture with a delay needs the screen as it is afterwards and asks `Session::now` instead. The magnifier shows a part of the same image that covers the screen, enlarged by Core Animation, so a drag copies no pixels.

### The bar on Mac

`App::bar_view` in `src/app/bar.rs` describes the whole bar as a value: its items, hint, mood and whether it wants the keyboard. `src/macos/bar.rs` compares that with what is on screen. The same kind of bar is updated in place, so muting never redraws the rest, and another kind fades over while the panel changes its width. Presses come back through an inbox and are handled between events. Nothing in the drawing code changes the state.

A panel that doesn't activate its app can only give the keyboard back by leaving the screen. The note is therefore a panel of its own, and an invisible panel one point in size listens while the bar asks a question or someone draws.

On Mac the main window only exists for the editor. Everything else is on the bar. The window opens on the display with the pointer.

`src/macos/menu.rs` turns a list of entries into a real `NSMenu`, for cards, pins, the strip and the bar. AppKit runs it in the same event as the click. A menu opened a moment later loses the click that belongs to it and closes again.

### Muting, hiding and drawing while recording

Muting and hiding go through the recorder's queue with the time of the click. The mixer writes zeros for muted samples, so neither the tracks nor the crash recovery files have them. A hidden camera is written as black, and the ranges are saved beside it, so the editor knows not to draw a face there.

Strokes drawn on the screen are not part of the video. Each one becomes a mark with its own time in the saved edit, and is burned in only by the export. Left for the end, that took 16 seconds for 15 circles in two minutes. So on the Mac `media/ahead.rs` encodes those seconds into small movies of their own while the recording runs. The export takes a piece only if it shows exactly what the edit does, and makes all others again. Two encoders at once cost a 5K recording at 60 fps every fourth picture, so there it waits for the end.

Without **Keep drawings editable**, `media/inked.rs` paints the strokes into the pictures before they are encoded, and nothing is left to do. A `drawn` file beside the recording still says what was drawn where, because a coding agent wants to know what someone pointed at.

The pen covers the area with a window, so it also gets the scrolling that was meant for the page. Neither system can pass on an event that has already arrived. The first one makes that window let everything through for a moment, and the next one reaches the page. On the Mac the pen is back when the pointer moves or nobody has scrolled for a second. On KDE it is back after 0.6 seconds, because nothing tells when the scrolling is over.

### The last minute

`src/app/hindsight.rs` records every screen it can see from the moment someone turns that on. A recording can't lose its beginning while it runs, so there are two of them for a while. After two minutes the next one begins, and the first one goes when that has a minute of its own. `step` decides this from their ages alone, and a test runs it for an hour.

These are ordinary takes in the ordinary folder with a `passing` marker. `Recovery::discover` deletes one with that marker as soon as nobody holds its lock, so a crash leaves nothing behind and never offers it for recovery. `Recording::rescue` is the only way to keep one. It swaps the marker for `kept` before it stops the recorder, and from then on dropping it finishes the file instead of deleting it. A minute that someone asked for can't get lost in between.

It has to cost next to nothing, because almost all of it is thrown away. A picture that hasn't changed lasts longer in the file instead of being encoded again, the bit rate is that of a smaller file, and there is one whole picture per second instead of three. Almost all of the kept part is copied, so the card is ready soon. Everything rests during a recording, which needs the encoder for itself.

If someone stops the sharing in the menu bar or in the panel of the desktop, the switch goes off. The portal tells us with a signal on its session. The stream itself only pauses, as it does when nothing moves, and ordinary recordings used to go on with a picture that stood still.

### What a capture leaves out

A display capture excludes Snipbara's own windows. The same ScreenCaptureKit filter can exclude the notification process, and Finder's windows below every normal one, which hold the desktop icons. The wallpaper and desktop widgets stay.

Notifications only disappear from recordings, because a screenshot of one is usually on purpose. The overlay opens its stream before that choice, so the filter is switched when recording begins.

Changing the filter of a running stream isn't enough if something is on the screen that has to stay out. On macOS 27.3 the first picture after the change still showed a window that the new filter leaves out, although macOS had confirmed the change and the picture was newer than that. No waiting time makes this safe. So if a notification is on the screen or a window was hidden, the recording gets a stream of its own that had the right filter from its first picture. `select` raises the number of the stream that counts in the same step in which it claims the area, and pictures and sound of any other stream are dropped. The first frame then comes after about 155 ms instead of 24 ms on an M3 Max. Without either, the running stream goes on.

If macOS can't hide a window, there is no recording. The list of windows is read again at that moment, because one may have opened during the choice, and a hidden window that is missing from it although it is still open stops the recording too. An exception in the filter turns around what happens to the window's app, and macOS tells apps apart by their bundle identifiers, not by their processes. Naming the wrong one shows the very window that should be hidden. `leave` in `capture/macos.rs` decides this and has the test. A window goes alone while others of its app are visible, and otherwise with its whole app, so its menus and dialogs are gone too.

### Timeline

`src/editor/timeline.rs` is the only place that turns time into positions. The film, the ruler, the rows, hit tests and dragging all ask it, so what someone sees is what they grab. Cuts and speeds are parts of the film because they change its length. Zooms, marks and captions are rows below it, because several can show at once. A cut happens at once and stays visible as a gap with handles. Choosing a range first and cutting afterwards took more steps and nobody found it.

Rows keep their places while something is dragged or typed. Otherwise two rows would swap under the pointer.

**Cut Pauses** asks `src/media/lulls.rs` in the engine where nothing happens. It compares three small pictures of each second by the brightness of 16 pixel tiles, on up to four threads, and skips the parts with sound. A tile that changes at least four times within four seconds only fidgets, like a caret, a clock or a spinner. Typing moves on to other tiles, and more than a hundredth of the picture may be a film, so both count as something. What is louder than ten decibels over the background is heard, and so is anything as loud as music. The result is a list of ordinary cuts.

The wave is measured once per clip on a worker. Each of its bars stands for at most the first 50 ms of its part, so an hour takes no more reading than a few minutes.

### Speed

An edit keeps speeds next to its cuts, both in source ticks. `Edit::pieces()` turns them into the parts of the finished clip, and playback, export, size estimates and WAV files all read from that one list. A part starts exactly at its source tick, so a speed change never moves the picture or the sound of the parts around it.

`src/audio/tempo.rs` in the engine changes the length of the sound without changing its pitch. It places blocks of 30 ms closer together or further apart and shifts each one by up to 15 ms to where the wave continues, then fades over 10 ms. All tracks and volumes use the same shifts, so separate files stay in step. Above 2× nobody can follow speech, so those parts are silent.

Speech search and voice notes listen to the recorded speed through `Edit::unhurried` and convert the time afterwards. They skip the silent parts, and a review leaves out text from them, because its audio is no longer in the clip.

### Camera

The camera is a second movie next to the recording, `camera.mp4`, with the same ticks. `src/media/lens.rs` in the engine writes it from its own thread and moves every picture to the moment the camera saw it, not to when it arrived. If the camera fails, the recording goes on and the clip carries a warning. `Clip::camera` returns that movie as a clip of its own, so seeking, scrubbing and crash recovery needed no new code.

`Face` in the engine describes shape, size, place and mirroring as parts of the crop. `Face::bubble` cuts a camera picture into shape, including its shadow, for any output size. The export blends the result over the finished picture and the preview draws it as a texture of its own, so a zoom enlarges the page and not the face. A recording with a visible camera is never shared as the original file. The card prepares a finished copy right after Stop.

On Mac the camera movie uses the software encoder. At 5K and 60 fps the hardware encoder is busy with the screen, and a second movie made it [miss pictures](measurements.md#recording-with-the-camera). `src/macos/bubble.rs` shows the live picture in a panel of its own, which the capture leaves out like every other window of ours.

### Captions

A caption keeps the time of every word, not only its own start and end. Text and picture can't drift apart that way: a cut, a trim or a part that is too fast to hear also removes its words. Correcting the text spreads the old times over the new words.

`captions` in `src/analysis/scan.rs` listens to each audible track in rounds of up to 30 seconds. A round ends at the quietest moment of its last ten seconds, and both sides hear one second beyond it, so no word is split. A word belongs to the round that has its middle, because recognizers often count a pause as part of the next word. In a synthetic talk of 67 seconds, all 236 words of one uninterrupted pass came back in the same order.

`Caption::group` in the engine ends captions at sentences and pauses, and divides long sentences into parts of similar length. The label goes to the bottom of the crop, or of the part that a zoom shows. Shortcuts move up to make room for it.

### Shortcuts in a recording

`src/macos/typing.rs` listens to key presses only while a recording asks for it. It drops everything except shortcuts with ⌘ or ⌃ and keys like Esc, Return and the arrows, before anything else sees them. macOS holds back password fields by itself. The engine gets finished labels such as `⇧⌘S` through `Recording::press` and keeps them in the same side file as the clicks.

A caption is an ordinary text mark that exists only while it shows, so the preview and every export draw it the same way. A recording with captions is never shared as the original file, even without any edits.

### One look for every control

`src/theme.rs` has the window's colors for light, dark and increased contrast. The window follows the system and takes its colors from there, except for lines drawn on a capture. On Linux nothing hands us the system's choice, so `src/linux/taste.rs` asks the desktop's settings portal for dark, contrast and less motion, and listens for changes. The window reads it in `dress`, and `Panel` reads it for everything that floats. Everything that floats over other apps takes most of its colors from `src/shade.rs`. `src/ui/kit.rs` has the few controls every screen is made of. Each one gets a name and its shortcut when it is drawn, so an icon can explain itself in a tip.

`src/icons.rs` turns the path of an icon into coverage at the exact size, without an SVG library. The floating Mac controls use the same icons, so the bar and the cards match the window.

Our toolbar takes the place of the Mac title bar. AppKit moves the window's buttons back whenever it lays the window out, so `src/macos/chrome.rs` centers them again with every frame. Text uses the small cut of the system font and its letter spacing below 20 points. The large cut looks cramped at those sizes.

The size from Settings multiplies the display's scale factor, in `App::density`. Layouts and hit tests keep working in the same points, so nothing has to know about it. Window sizes grow with it, and the system's own window buttons don't. What floats on Linux takes the size when it opens. `Panel::bare` is for what has neither text nor controls.

### Tips

`src/tips.rs` knows the tips, which ones someone has seen, and how to tell parts of a page from the same picture taken twice. `src/app/tips.rs` waits for a quiet moment. A tip follows the long way and never comes first, so it needs no tour and no badges, and using a feature once keeps its tip away for good.

For the parts of a page it keeps one number for every 64 pixels of every row of the last picture. Two pictures are parts of one page if 100 pieces that exist only once in each have moved by the same distance. On a text page with 240 rows in common that were 1,638 pieces, and 18 at the next best distance. The numbers stay in memory and only until the next picture of an area.

### Text and its box

A box takes its size from the text in it, in the same step. With a width counted by hand, the next change to the words or to the text size leaves a box that is too small or far too wide.

- **Panels on the Mac.** `src/macos/text.rs` describes icons, gaps and words as a `Line`, which knows its width and draws itself. A `Pill` is a capsule around one. A `Label` is native text that takes the size it needs, or ends in “…” in the room it gets. The bar adds up the widths of its items and the panel follows.
- **The window.** `Canvas` in `src/draw.rs` only draws text into a box and returns the part it took. `Rect::after` and `Rect::before` give what is left beside it. Text ends in “…” instead of running over its neighbor. `text`, `center` and `right` are for our own words, which should always fit. `cut` is for names, notes and errors, which can have any length.

A debug build reports our own words that didn't fit with their file and line. It leaves out the words, because they could come from a recording. The largest text size also depends on the smallest display, so the bar never gets wider than the screen.

### Screen readers

`src/access.rs` describes the window with [AccessKit](https://github.com/AccessKit/accesskit), which covers VoiceOver, Narrator and Orca. Its MIT and Apache-2.0 licenses fit ours. A drawn window is one blank area to a screen reader otherwise, and each system has its own interface for this.

The description comes from the drawing itself: the controls register with their name, and the canvas remembers the text it drew. A new screen is readable without extra work. Nothing is collected until a screen reader asks, and a running clock updates it twice a second at most. Requests go through the same actions as the keyboard.

### Over a full-screen app

macOS only lets apps without a Dock icon show windows on the Space of another app's full-screen window. `chrome::come_along` looks for the backdrop macOS puts behind a full-screen window on our display. If there is one, Snipbara gives up its Dock icon until its window closes or is next opened on a desktop. If macOS renames that backdrop, we fall back to switching to the desktop.

### Settings and global shortcuts

Settings are one small text file next to the recovery folder, or under `$XDG_CONFIG_HOME` on Linux. It holds the shortcuts, the frame rate, the last selected area and other choices. A line that can't be read falls back to its default, so a damaged file never keeps Snipbara from starting.

`src/settings.rs` keeps the list of global shortcuts that work right now, and every label in the interface reads from it. Each stage asks for the shortcuts it needs. They stay registered while the stage changes size, because registering a key again while it is held would lose its release.

What can be set and what that says is in `src/prefs.rs`, the same on every system. On Linux and Windows `src/ui/settings.rs` draws it. Between captures it has our window to itself. While something is in the editor it lies over that, because a second window would need a second device for drawing. On Wayland the desktop owns the shortcuts, so that page asks the portal to open the desktop's own.

On the Mac the Settings window and the first run are real AppKit windows, not drawn ones. `src/macos/form.rs` lays out their rows. VoiceOver can read it and it follows the system's appearance. While a field waits for keys, all of our shortcuts are released so their keys can be typed. macOS reports a conflict only if the other app claimed its shortcut exclusively. It reports success even for its own screenshot keys, so Snipbara compares new keys with the system's list as well.

The first run ends when someone closes it or starts a capture. macOS wants the app reopened after screen recording is allowed, so the settings file says whether it is over, and the next launch goes on with the shortcut. A settings file from before it existed counts as finished.

Choices about new recordings, like rings around clicks, become an ordinary edit when the recording is complete. The original stays as recorded and everything can be changed later.

### Around the window on Linux

`src/linux/` talks to the desktop over D-Bus: `tray.rs` shows the icon, `keys.rs` asks the portal for the shortcut, `entry.rs` writes the menu entry and `door.rs` hands a second start over to the Snipbara that runs. They only put what someone wants into a queue. `src/app/desktop.rs` takes it from there on the main thread.

- One name, `com.amazynk.snipbara`, ties the window, the menu entry and the shortcut together. Since version 1.20 the portal refuses a shortcut to an app without an entry. A program from a terminal would also pass for the terminal, so `keys.rs` says the name first.
- Wayland lets no window hide or raise itself, and KDE never brings back a minimized one that nobody clicked. A new window does come to the front. `Pane` keeps that in one place, and `App::attend` replaces the window, because only the event loop can open one. The graphics device stays, so nothing that is drawn has to be loaded again.
- Without a tray, closing the window or the bar quits, or nobody could get Snipbara back. For the same reason the bar comes back by itself there after each capture.
- On Wayland only the desktop can share the screen, and it asks with a dialog of its own. It takes a moment to open and nobody can change how it looks, so `portal/screen.rs` in the engine asks the desktop to keep the choice. The settings file has the token for it. Windows aren't kept. A minimized one never sends a picture, and KDE takes another window with a similar title if the first one is gone.
- The desktop sends the pointer beside the picture. `capture/cursor.rs` draws it into a recording and leaves it out of a picture. When only the pointer moves there is no new picture, so it keeps the pixels that the pointer covers.
- The stream rests while someone chooses. Starting it again makes the desktop send the whole picture at once, or a recording of a screen where nothing moves would never begin.
- Starting over opens a second stream from the same share, and the old one goes on until that has a picture. Asking again would bring up the dialog in the middle of a recording, and a window can't be asked for again at all.
- The dialog used to give our own window time to disappear. Without it, the stream only starts once a window that was on the screen has had 0.4 seconds for that. A capture from the tray or the shortcut doesn't wait.

### Choosing on Windows and Linux

The frozen picture of the screen fills it and has the bar on it. Where something can float on Linux it is a surface of its own, see `src/app/overlay.rs`. Elsewhere, and with a screen reader, our window does it, which needs no special right on any desktop. Both hand the same presses to `src/app/choosing.rs`. `src/choose.rs` has the rules for a drag, a click and a step back, `src/bar.rs` says what the bar offers, and `src/ui/bar.rs` draws both. `Aim::here`, `Extra::here` and `Plan::WAITS` in `src/plan.rs` say what a system can do so far. The bar leaves out the rest.

On Mac a recording waits for its microphone, because macOS may be asking for permission. Nobody asks elsewhere, so a microphone that doesn't answer within 0.8 seconds counts as unplugged. The recording begins without it, and it joins when it comes back.

### What floats on Linux

`src/linux/float.rs` puts surfaces on the screen that no window could be: above every app, without the keyboard and not in the taskbar. It uses the layer shell and has a connection of its own, because winit can only make windows. The renderer of the window draws on them too, see `Canvas::draw_on`. GNOME has no layer shell, so nothing floats there.

Nothing may be drawn there before it is certain that no recording shows it. `Unseen` in `src/linux/veil.rs` is the proof, and drawing asks for it. It comes from KWin, from the place of the surface, or from nothing looking at the screen. KWin has no protocol for this, so a small script sets `excludeFromCapture` on our surfaces and answers for each one. An empty surface goes on the screen first, because KWin knows nothing of it before. The answer only has a size, so surfaces that are there at the same time have different widths.

Between captures `src/app/resting.rs` shows the bar, and our window is only there for the editor. The renderer still needs a window to begin with, so one is made at the start and goes before anybody sees it. When a capture starts, the bar stays until the choice covers it with the same bar at the same place. Without KWin's help it goes first, and the capture waits. A screen reader finds nothing in what floats, so it gets the window as before.

Before a capture, another script keeps our window out of the picture as well. So the window can stay until the choice covers it, and nobody sees it close. Afterwards other apps can record it again. Without KWin's help it minimizes first and the capture waits for that.

The answer says where all windows are, so `src/choose.rs` can light up the one under the pointer. That works for a picture, which is a part of the frozen screen. A recording has to follow its window, and only the desktop's own list can start that.

The pen draws on a surface over the recorded area, in `src/app/ink.rs`. What it draws becomes marks of the edit in `src/app/live.rs`, the same on both systems, and the recording never has it. KWin has to confirm that for this surface as well, so no line shows before that. It lies below the bar, which has to stay in reach.

A window rule or another script can insist on showing one of our surfaces. So our script reads `excludeFromCapture` again after setting it, and only then says that it is hidden.

Someone can hide a window from a recording. `src/choose.rs` knows which one, and `Veil::conceal` asks KWin to do it, together with the menus and dialogs that open later. The recording starts once KWin has answered for the last change, and without an answer it doesn't start. What is hidden is written to `hidden-windows` beside the recordings, so the next start can undo it after a crash. A window that someone has hidden in KWin's own settings stays hidden.

KWin blurs what is behind a panel through `ext-background-effect`. It is all or nothing, so a panel that fades in asks for it once most of it shows. `Shade::Frost` is the ground then, and `Shade::Glass` everywhere else.

KWin names its scripts by how many there are, and that number can already belong to one that still runs. So `veil.rs` starts whatever hasn't started yet and never asks for a script by its number.

All cards of a screen share one surface along one side of it (`src/app/corner.rs`), so they can pass over each other. Only the cards take clicks. Where they sit comes from `src/pile.rs`, how they move from `src/spring.rs`, what is on them from `pile.rs` and `bar.rs`, and what happens to a capture from `src/app/shelf.rs`. The Mac uses the same four with AppKit. The desktop says when the next picture of a motion is due, so nothing is drawn that nobody sees. A new picture crosses a surface over the whole screen on its way (`corner/flight.rs`), and every click goes through that one.

A look at a recording needs neither the editor nor a file. `Show` in the engine sends it through the loop of an export and stops before the encoder. It has two pictures ready and leaves out what would come too late, so the sound sets the pace. The surface wants the keyboard for itself, and KWin gives it back only to one that starts to want it. So the strip stops wanting it for as long as the look is there.

### How things move

A motion is described once and both systems follow it, because two versions drift apart. `src/spring.rs` has the springs, `src/way.rs` the way of a new picture to its card, and `src/pile.rs` where the cards sit. Its places are the ones of the right corner, and `Side::mirror` turns them into the left one. The Mac steps through them in `src/macos/glide.rs`, Linux in `src/app/floating.rs`.

- **Whole pictures.** A step is always a multiple of the time between two pictures. The desktop says when it wants the next one, but that message arrives a few milliseconds early or late. Steps measured with a clock trembled by up to 10 pixels. `Beat` turns the measured time into whole pictures and starts with exactly one.
- **Prepare first.** Whatever takes long happens before the first step or on a worker. `pile::Pictures` are made where the capture is saved. The strip on Linux once made all of its pictures small when it opened, and everything stood still for 0.2 seconds.
- **The bar takes its buttons along.** While the bar changes its width, each button keeps to the end that it stays closer to. New ones wait `ROOM` until there is space and then fade in.
- **One curve.** The flight has one curve for all of it. With one for each half, the picture braked in the middle. The card shows up under the picture when that has arrived.
- **In place.** The bar of a recording appears where the one for choosing just was, instead of coming from below again.

The captures from before are in `src/app/recent.rs` on both systems. `src/reel.rs` says where their pictures lie and how a wheel moves them, `recent/film.rs` and `src/ui/reel.rs` show them on Linux, and `src/macos/bar/film.rs` on the Mac. The surface asks for the keyboard and closes when that goes to another app.

A floating surface can load small pictures of its own with `Canvas::load`. They have their own place beside the large picture. When they took that place, the bar with the newest capture showed it instead of the frozen screen.

A file that someone drags out can still be on its way to the disk. `Parcel` hands it over as soon as it is there, on another thread, because the other app waits. These files are in `~/.cache/snipbara`. `/tmp` is in memory on many systems, so a long recording would fill it, and nothing from there gets into the trash.

### The log

`journal.rs` in the engine keeps one file with everything `note!` gets, every panic and the warnings of winit and wgpu. A graphics error is logged and no longer ends the app. On Linux, what other libraries print passes through it as well, and a handler writes down where a crash was. In a build without symbols that is an address. `addr2line -f -C -e snipbara ADDRESS` turns it into a place in the code. A session ends with a line of its own, so the next start knows if the last one didn't get there. A signal from logging out or Ctrl+C counts as an end.

### Tests that need AppKit on Mac

AppKit only works on the main thread, and cargo runs tests on other ones. `src/macos/testing.rs` starts the test program again, and that copy runs the one test before anything else. So the selection, the bar's companions and the menus can be tested without showing a window.

### One painter for the preview and the export

`crates/snipbara-engine/src/markup/` draws every mark on the CPU as a signed distance field and Core Text sets the labels on Mac. `Edit::patch` returns finished pixels for any part of a picture: redactions first, then blur, spotlight and drawings. Export asks for the whole crop. The desktop asks only for the areas that `Edit::damage` reports as changed and copies them over the frame on the GPU, so nothing is drawn twice and the two cannot drift apart.

This replaced the plan for a transparent layer or a separate compositor. A layer cannot hold blur, which depends on the picture under it, and a GPU compositor would have needed a second implementation for export without a window.

Rules that keep it correct:

- A pixel has the same value whichever part is requested. Filters always work on their whole shape.
- `Edit::turn` says how a picture is turned or flipped, and the crop and every mark are in pixels of the turned picture. `Edit::face` turns an `Original` for it, and `Original` knows how it is turned, so a redaction can't end up beside what it covers. Turning moves whole pixels, and the file on disk stays as it was captured. Recordings can't be turned.
- Filters and highlights read the picture after redaction and inside the crop, so they cannot reveal covered or cropped-out pixels.
- Large areas are painted in parallel bands. Timings are in [measurements](measurements.md#macos-engine-checks).

### Scrolling screenshots

On Mac, request the [maximum supported update rate](https://developer.apple.com/documentation/screencapturekit/scstreamconfiguration/minimumframeinterval) with a zero minimum interval. Keep only the selected source. Match the pixels actually displayed so PDFs, browsers and other scrolling windows use the same path. No browser extension, accessibility control or simulated input is required.

On Linux, a second stream would make the desktop ask again what to share. So the stream that showed the screen for the choice goes on, and `Feed::push` hands every picture of the area to the matcher and to nothing else. The pointer comes beside these pictures, so it is never in them.

Joining views means finding where two of them overlap. Windows make that hard: a list stands beside the page, a field covers its end, a caret blinks and a line says “Working…”. Web pages add more: a toolbar lets the page shine through, cards slide in and films play. So the whole view never moves as one, and comparing it as one fails however slowly someone scrolls.

- **Lanes.** A view is cut into 128 lanes along the way it scrolls. Each line keeps the mean brightness of every lane, over all its pixels, so two lines of a list that differ in one digit differ here too.
- **Tiles vote.** A view is also cut into small tiles. Each one says which places in the picture explain what changed in it. What stayed the same says nothing about a distance.
- **Only what one place explains is proof.** Lines that repeat are explained by several places, so they decide nothing. Two likely places are compared where one contradicts the view and the other agrees. If that doesn’t settle it, the matcher asks to go back. A wrong join is worse than a question.
- **Contradictions have a shape.** A film or a card that slides in contradicts the right place in one solid block. A wrong line of a list contradicts it right beside tiles that agree. Only the second kind counts against a place.
- **A film can scroll like the page.** The cards on some pages play recordings of other pages, which rest, move on by another distance and rest again. So what has changed on its own once counts sixteen times less for the rest of the capture than what never did. Captions between films are few, but they are never wrong. When all films start at once, most of the view is gone, as if a link had led somewhere else. The page goes on if it still shows in the same columns.
- **The picture remembers what to trust.** Every part of it knows whether it was still moving, was covered by a see-through bar or has been seen at rest. Later views replace the parts that nobody should trust.
- **What is beside the page is learned.** Parts that never move along are remembered with their place. They have no say from then on, and panels next to the page are cut off at the line between them.
- **Rows come from the middle.** A view takes over at a line in its first free stretch, away from bars, shadows and parts that aren’t painted yet. Both ends of the picture come from the views that got furthest, each in one piece. So a header and a field appear once.
- **Resting is not moving.** While most of the page stands still, only blank lines that got painted are filled in. A box that scrolls inside a resting page is followed if someone clicked it. If only the column next to the clicked part moves, an ad has opened above it.
- **The first step is the hardest.** Before a page has moved, nobody knows which bars stay in front of it, and they can hold more text than what shows between two films. Then an exact fit over at least half of the view decides.

Once the page is lost, only something that connects ends that. An empty view is as good as any other, and what loads there next can be from anywhere. The same picture again doesn't count either if there is next to nothing in it. The bar used to forget the loss at that point and went on saying that everything was kept.

When confidence drops, show the user which way to go back, but only after a third of a second and only if someone has scrolled, because a video changes a page as well. Finishing during a gap must return the connected portion with a warning.

A page that scrolls sideways is matched the same way with columns in place of rows. Both directions run at the same time until one has moved by half a viewport, because pages also bounce a little in the direction in which they don’t scroll. The empty strip that a bounce shows past the end is cut off.

Automatic scrolling is a separate thread in `src/macos/wheel.rs`. It sends trackpad gestures, because tools that smooth or reverse a mouse wheel leave those alone. It keeps the gesture open between steps, since macOS adds momentum when fingers leave in motion. Each step waits until all frames are matched. If the overlap is lost, it goes back until the picture connects again.

Keep the editor readable at any page length. Upload only the part around what is visible, keep crop and redaction in source coordinates, and stream large PNGs to disk on a worker.

A picture ends at `MOST_PIXELS`, a gigabyte in memory. macOS keeps freed memory for the next block of that size, so `src/macos/memory.rs` takes blocks above 128 MB from the system itself and returns them at once. Frames of a recording stay below that, because new memory for each of them slows an export down. Copied pictures go to the clipboard as a PNG. macOS refuses the raw pixels of a page this long, and makes a TIFF for the apps that want one.

### What changed between two pictures

`changes.rs` in the engine compares two pictures of the same place, and `src/analysis/since.rs` finds the earlier one. Comparing pixel by pixel fails twice: nobody drags over the same area again, and one new line moves everything below it.

So it first looks for how far things moved. It takes up to 300 squares with something in them from the newer picture and finds each one in the older picture, with a number for every square that follows from the one before it. The distance that most of them agree on counts, and what it doesn't explain gets another round. The shortest distance is how far the two areas are apart. Anything that fits one of the distances only moved.

What is left becomes boxes. A new row in a list ends with the same sign as the rows around it, so a tile that is there twice in one picture and once in the other belongs to the box beside it. A box goes around whole words, because a line through the middle of a number is hard to read. A text cursor that blinks is no change.

The earlier picture shows with its crop and its redactions, but without its arrows. `media/before.rs` paints it before anyone sees it.

### On-device recognition

Selection and Find share one scan of a still image. The quick shortcut reads a frozen region without creating a screenshot file. `src/analysis/` is the same on Mac and Linux. It gets lines, words and where they are from `src/macos/vision.rs` or `src/linux/reading.rs`. The reader gets overlapping bands of tall captures. The band containing the center of a detected line owns that line. A picture that someone turned is read as it is and as it was captured, because text is only upright in one of them. Covers from both count.

A drag over text cuts through letters and lines, and cut letters are misread or not found at all. `src/analysis/region.rs` therefore reads 64 pixels more on every side and keeps the lines and words that are mostly inside. An edge far from both ends of a long word, such as a web address, is meant to be there, and a second look at only the area itself decides which part it is.

A card can cover private details without the editor. `private` in `src/analysis/scan.rs` reads the picture after it has landed. It leaves out faces, which are often the point of a picture. Covering first takes back what the card gives to other apps, then stores an ordinary edit and prepares the file again. If the clipboard still has this picture, the covered one replaces it. `src/secret.rs` finds passwords and keys, because no service of macOS knows them. On Linux it finds phone numbers and street addresses as well.

macOS compiles its recognition models once for each app. On an M3 Max that takes 17 seconds each for the first picture, the first words and the first ones that are hard to read. The app reads `src/analysis/ready.png` in the background after its first start and after macOS changes, because someone who waits half a minute for one word thinks that it doesn't work.

Opening a tool pauses playback. Recording search starts decoding when the user enters a screen query. It samples the first and last frames of each kept range and approximately one frame per second between them. Speech search uses the audible tracks. A result seeks to the original tick and displays its time in the edited clip.

Speech goes through `Listener` in `src/speech.rs`. The Mac has a recognizer, Linux and Windows have none. So `src/speech/whisper.rs` starts the `whisper-cli` that someone installed. Linking whisper.cpp would bring a C++ build for every system and a model of at least 150 MB, and many who record for a coding agent have both already. It gets a WAV file in a private folder and writes the words with their times beside it. Its output is thrown away, because it repeats what was said. Sound goes there two minutes at a time, cut where it is quiet, so there is progress, little on the disk and an end soon after someone cancels.

On an M3 Max, `ggml-base.en.bin` needed 0.7 seconds for a synthetic voice of 34 seconds, 2.7 seconds for 206, and 2.0 seconds for the first one without the graphics card. Apple's `SpeechAnalyzer` needed 0.5 seconds with about the same mistakes. It only has an interface for Swift.

`Review::export` in the engine tells a recording to an agent. Strokes that show at the same time share a picture. Something that was only said or clicked gets one when no other picture is near and the screen looks different from the last, and at most 24 of those, because an agent has to look at each.

Linux has no service that reads text either. Tesseract is the one engine that every distribution packages with its data, under Apache-2.0, and that needs neither a graphics card nor a download by us. Newer ones read better, but come with a runtime and models of their own, which nobody can install with one command. The engine loads the library while it runs, in `letters/library.rs` of `crates/snipbara-engine`. So Snipbara starts without it, no package has to depend on it, and nothing is built.

Tesseract expects a scanned page, dark on white with letters 30 pixels high. A screen has light words on buttons, boxes and frames, and letters half as high. `letters/paper.rs` turns one into the other. Letters are short runs of one color and what is behind them long ones, so for every 8 pixels the longest runs around say what the background is. Its distance to that color makes a pixel dark. Frames, underlines and the edges of buttons are long and thin, and go. Then the picture is doubled. Parts of it are read at the same time, because Tesseract's own threads make it slower. It also allows those for each thread, so every one of ours turns them off for itself. The [measurements](measurements.md#reading-text-on-linux) compare it with Vision.

Privacy suggestions require confirmation. A scan of a paused frame produces fixed boxes for the entire video. Moving subjects still need manual review.

## Owners

The Cargo workspace has two packages. The desktop app depends on `snipbara-engine`. A capture session moves into a recording worker. Its ordered events distinguish an editable preview from a finalized clip. An export takes an immutable snapshot of the edits so subsequent changes cannot alter a running job.

| Owner | Responsibility |
| --- | --- |
| Desktop | `winit` event loop, native shortcuts, tray or menu bar, clipboard, drag and drop, permissions and window placement |
| UI | Custom `wgpu` drawing, text, focus and hit testing. Reuse the same controls across platforms. |
| Capture | Native source picker, frame and audio callbacks, timestamps, pixel scale, color space and capabilities. Keep OS handles and unsafe interop here and in the codec adapters. |
| Recorder | Crop to the selected area, synchronize audio and video, encode and write the file, maintain the seek index and recovery data |
| Editor | Original media plus a small list of kept time ranges, crop, independent track levels and annotations. One mapping from edited time to source time drives playback and export. |
| Recognition | `src/analysis/` owns temporary results and the scan worker. `src/speech/` owns listening. `src/macos/` adapts Vision, Speech and the region picker. Search reads a snapshot of the edit independently of playback. |
| Review | `src/feedback/` manages the current draft and queued saves. The engine's `review/` module persists marks and produces the Markdown and annotated images. |
| Export | Copy compatible samples or render the edits. Write to a temporary destination and publish the completed file atomically. |

Use Rust bindings to system APIs. The event loop handles input and presentation. The recording worker handles controls and audio capture while a separate encoder consumes a bounded queue of recent pictures. Preview decoding and export run separately at lower priority. Pass timestamps and buffer handles between them. The UI never waits for a codec, a disk write or a GPU readback. Avoid bundling a browser, UI framework or external encoder executable.

### One value for what goes on

`Now` in `src/app/state.rs` says what the app is doing, and it is exactly one thing at a time. Each variant owns whatever only it needs: the selection with its session, the recording with its clock and drawings, or the open capture with its editor, decoder and exports. Moving on replaces the value and drops the rest. Before this, about a hundred fields sat side by side on `App`, and going home reset 35 of them by hand. Whatever that list forgot turned up in the next capture.

- `App::go` replaces the value and arranges the window for it. `App::home` ends whatever goes on.
- `App::stumble` handles an error behind a button. A choice starts over, but a recording, a scrolled page or an open capture stays.
- `Shot` holds what a capture starts with and travels from the selection to the card or the editor. A setting that changes during a recording can't reach it.
- `Notice` is what the window says, with its kind. `Id` is which capture it is. Nothing compares a message or a title to decide what to do.

### What the compiler checks

A bug that came from a rule in someone's head gets a type, so the same mistake doesn't compile again. A test comes on top where behavior is involved. These are the rules that hold this way:

| Rule | How it holds |
| --- | --- |
| Nobody shows or shares a picture without its edit | A recorded picture is an `Original`. Outside the engine only `Edit` turns it into a `Frame`. The one way around that is called `uncovered()`, for the window, which draws the edit on top. |
| Other apps never get the path of a private original, or the same file under another name | `media::Still` and `Place::Kept` don't give it away. Clippy bans `fs::hard_link`. |
| Slow work never holds up the window | It asks for a `Work`, and only `jobs::work` hands one out. Clippy bans the one for tests. |
| The end of a thread is noticed, also after a panic | Clippy bans `thread::spawn`. `jobs::run` tells whoever waits. |
| A panic stays in its thread | Clippy bans locks that pass it on, in favor of `sync::nonpoison`. |
| Nothing from one capture reaches the next | `Now` owns it. |
| A new command, press or state has an answer everywhere | Those matches have no `_`. A debug build also says when a command had nothing to do. |
| The time in the recording and in the finished video don't mix | Source ticks are numbers, the other one is a `media::Position`. |
| Every change to an edit can be taken back | `Editor::edit` is `pub mut(self)`: everyone reads it, only the editor changes it. |
| An error is told, or says why it doesn't matter | Clippy refuses `let _ =` and a bare `.ok()`. `errors.rs` in the engine has the ways that are left. |
| The app survives a closed terminal and a full disk | Clippy bans `eprintln!`, which panics then. `note!` writes to the terminal and the log. |
| A window on Wayland comes back | Clippy bans `set_minimized`. `Pane` knows that only a new window comes to the front there. |
| The window never gets a smallest size above its largest | Clippy bans the three functions of winit. `Limits` sets them in the right order. |
| A panel on Linux never misses when its next picture is due | Clippy bans `Floats::felt`. `Panel::felt` is the only way to what the desktop says. |
| A list of every variant is complete, and every switch is on a page of Settings | `ALL` is as long as `variant_count` says. `Switch::group` places each one. |
| A search compares like with like | `macos::Typed` only compares with another one. |

Types can't tell whether a scrolled page was put together correctly, how something looks or feels, whether it is fast enough, or what macOS does next. That takes tests, measurements and a look at the screen.

### The toolchain

Snipbara is built with a nightly compiler because some of the features that let it reject whole kinds of mistakes aren't in a stable release yet. `rust-toolchain.toml` pins the date, so nothing changes by itself. To move on, change the date, run every check and look through the app once. `trim-paths` keeps the folders of whoever builds a release out of it.

| Feature | What for | Without it |
| --- | --- | --- |
| `sync_nonpoison`, `nonpoison_mutex`, `nonpoison_condvar` | Locks that a panic doesn't break for everyone else | `parking_lot`, or `lock()` with `PoisonError::into_inner` |
| `oneshot_channel` | A job sends one result, and the type says so | `mpsc` |
| `default_field_values` | A view names only what differs from the usual | `Default` and `..` |
| `mut_restriction` | A field that everyone reads and one module changes | A private field with a getter |
| `variant_count` | A list that has every variant of an enum | A number by hand |
| `trim-paths` (Cargo) | No folder or user names in a release | `--remap-path-prefix` |

If one of them changes or goes away, the last column takes its place without touching the design.

Most of the shared code runs on every platform, but a build on a Mac only sees one of them. Check the Windows build after every change as well. It needs nothing but the Rust target. Linux needs the PipeWire headers, so check it on Linux.

### Native paths

| Desktop | Screen and sound | Preferred video path |
| --- | --- | --- |
| macOS | [ScreenCaptureKit](https://developer.apple.com/videos/play/wwdc2024/10088/) for screen and system audio, Core Audio microphone input | Share pixel buffers with [VideoToolbox](https://developer.apple.com/documentation/videotoolbox/kvtvideoencoderspecification_enablehardwareacceleratedvideoencoder). Exclude our windows from display capture. |
| Windows | [Windows Graphics Capture](https://learn.microsoft.com/en-us/windows/apps/develop/media-authoring-processing/screen-capture), WASAPI mic and [loopback](https://learn.microsoft.com/en-us/windows/win32/coreaudio/loopback-recording) | Keep D3D11 surfaces with [Media Foundation](https://learn.microsoft.com/en-us/windows/win32/medfound/h-264-video-encoder). Only bridge to the UI for preview frames. |
| Linux, Wayland | [ScreenCast portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.ScreenCast.html) and PipeWire, mic and output monitor | Negotiate [DMA-BUF or shared memory](https://docs.pipewire.org/1.2/page_dma_buf.html). Prefer VA-API where supported. |
| Linux, X11 | X11 shared memory for regions and displays, XComposite for available windows, PipeWire audio | Reuse the Linux encoder and accept a bounded upload when needed. |

**Wayland comes first in prototyping.** Ask the desktop for a source, then let the user draw a region on a frozen preview of the authorized stream. Crop before anything reaches disk. Use restore tokens where supported. Offer a launcher action if the desktop lacks global shortcuts. When controls cannot be excluded, hide them and keep Stop reachable through a shortcut or desktop action.

Treat window capture, audio and cursor support as capabilities. Never silently widen a window selection to the desktop. Convert logical coordinates to source pixels once, round inward for privacy and pad odd encoder dimensions inside our own buffer. If a source changes size or disappears, stop safely and keep the captured portion.

## Where the time goes

**Before Record.** Stay asleep between events. Cache fonts, icons and common pipelines after the first launch. Prepare buffers and the encoder while the user selects. Open screen and audio streams only on user action. Show a recording state only once the first frame is accepted.

**During recording.** Return promptly from native callbacks. Use a small pool of reusable surfaces and bounded queues. Under pressure skip optional preview work and replace a waiting picture with the newest one. Hold the previous image up to the next timestamp. Keep audio capture independent of the encoder and use the private source tracks to catch up after a stall. Map both audio sources and video to one monotonic clock, correct gradual drift and subtract paused time once. Keep separate 48 kHz tracks for editing and write the default stereo mix to the recording. Use AAC on macOS and Windows and Opus on Linux. Keep audio cuts aligned to the original frame boundaries.

**At Stop.** Open the preview from the cached poster and timeline while the writer drains the encoder. Normal completion needs one pass. Retain the private original and separate audio until the user closes a saved clip or discards it. On Mac, and on Linux where it ends on a card, a capture from the screen is kept for 7 days.

**After interruption.** Use native MP4 fragments on macOS and Windows and a journal of offsets, durations and keyframes on Linux. Skip locked sessions. Rebuild into a fresh file, preserve the timing of each intact video sample and align the surviving audio tracks to that timeline. Keep the original if recovery is cancelled or fails.

**While editing.** Update handles on the next redraw. While scrubbing, show the nearest cached frame, cancel obsolete seeks and decode only the latest request from the preceding keyframe. Replace it with the exact frame on release. Bound preview memory by bytes. Skip thumbnail generation when capture or input needs the GPU.

**When sharing.** An untouched take is already an MP4. Copy its file reference after finalization and keep it alive for paste. Cancel a pending Copy if the user edits the clip before it completes. For edited clips, reuse the last export of the same revision.

- A change to volume or mute alone copies the original compressed video into a new MP4 with the new mix. If every input is silent, omit the audio stream. A separate export writes one WAV per audible track.
- For cuts, copy compressed samples only when the kept ranges decode independently and audio boundaries match. Otherwise render frame-accurately in the background. Never round a trim outward.
- Burn crops and redactions into new pixels, remove muted audio and rebuild thumbnails. Share the same crop, color and mask math between preview and export. Never fall back to sharing the original if export fails.
