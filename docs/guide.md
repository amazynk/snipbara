# Snipbara guide

Snipbara records your screen and takes screenshots on macOS, Windows and Linux. Record MP4 at 30 or 60 fps with optional microphone and system audio, or capture a PNG screenshot.

The systems don't all have everything yet. Where a difference matters, this guide says so. In short:

- **Mac** (macOS 13 or newer, M1 or newer) has everything here unless a part says otherwise.
- **Linux desktops where something can float**, such as KDE Plasma on Wayland, have a bar, cards, past captures, scrolling captures and text tools.
- **Other Linux desktops**, such as GNOME or X11, choose on a frozen screen and open the capture in the editor.
- **Windows** works like that too, without scrolling captures and text tools.

Keys are written for the Mac first and then for Windows and Linux, like **⌘C** / **Ctrl+C**. Where one key is named for both, **Return** on a Mac is **Enter** elsewhere.

## Contents

- [The first time](#the-first-time)
- [Taking a picture](#taking-a-picture)
- [Recording](#recording)
- [Cards and past captures](#cards-and-past-captures)
- [The editor](#the-editor)
- [Recordings](#recordings)
- [Text and private details](#text-and-private-details)
- [See what changed](#see-what-changed)
- [Turn a recording into a guide](#turn-a-recording-into-a-guide)
- [Scrolling captures](#scrolling-captures)
- [Keep the last minute](#keep-the-last-minute)
- [Notes for a coding agent](#notes-for-a-coding-agent)
- [Settings and shortcuts](#settings-and-shortcuts)
- [Linux](#linux)
- [Privacy and where files are kept](#privacy-and-where-files-are-kept)
- [Recovering a recording](#recovering-a-recording)
- [When something goes wrong](#when-something-goes-wrong)
- [Known limits](#known-limits)

## The first time

**On a Mac**, opening Snipbara puts a small bar at the bottom of the screen. Nothing else changes until you choose something, and the app you are using keeps its focus. **⇧⌘1** starts choosing right away from any app. A short introduction helps you allow screen recording and lets you open Snipbara at login. **Help → Welcome to Snipbara** shows it again.

The first capture makes macOS ask about screen recording. Turn on Snipbara in System Settings, then press **Reopen** on the small panel below it.

macOS asks for other permissions when you first use what needs them: the microphone, the camera, Input Monitoring for shortcut captions, Speech Recognition for captions if you don't have [Whisper](#whisper), and Accessibility for **Scroll for Me**. Settings has an overview of what macOS allows Snipbara to do.

**On Linux desktops where something can float**, opening Snipbara puts the same small bar at the bottom of the screen. **×** or **Esc** puts it away. Closing the editor, with its **×** or **Ctrl+W**, brings it back.

**On Windows and other Linux desktops**, choose **New Capture** in the window.

### Try it with the sample clip

Choose **File → Open Sample Clip** on a Mac, **Try the Sample Clip** in the menu of the tray icon on Linux, or **Sample Clip** in the window on Windows. The motion sample uses simulated audio. Turn on **Mic tone** or **System tone** to try recording and playback without opening your microphone or capturing desktop sound.

1. Drag a rectangle or leave the whole image selected. Press **Return** to record or **S** for a screenshot.
2. Press **Space** to pause or resume, then **Return** to stop. On a Mac, use the pause and **Stop** buttons on the bar.
3. Trim, cut and save it as [Recordings](#recordings) describes.

## Taking a picture

On a Mac, and on Linux desktops where something can float, choose **Picture** or **Recording** on the bar, or press **Tab** to switch. Then choose what to capture:

| Choice | Key | What you do |
| --- | --- | --- |
| **Area** | **A** | Drag over any part of a display. |
| **Window** | **W**, or **Space** while choosing an area | Click one. See below. |
| **Screen** | **F** | Click a display. |
| **Scrolling** | **L** | For [pages longer than the screen](#scrolling-captures). Pictures only. |
| **Text** | **T** | [Copy the words](#text-and-private-details). Pictures only. |

A picture is taken as soon as you let go or click. To adjust the area first, turn on **Settings → Adjust before taking a picture**. **Esc** goes back one step.

On Windows and other Linux desktops the screen stands still after **New Capture**. Drag over an area. A picture is taken when you let go.

### Getting the area right

- The magnifier shows every pixel. The arrow keys move the pointer by one, also while you drag (**Shift** for 10). **C** copies the color of the pixel below the pointer while you choose a picture.
- While dragging, hold **Shift** to keep the shape on a Mac, or for a square elsewhere. Hold **Option** / **Alt** to grow from the middle and **Space** to move the selection.
- For an exact size, type it, like `1280x720`, or a shape like `16:9`, and press **Return**. Clicking the size above the selection does the same.
- Your last area is outlined when you choose again. **Return** takes it. On a Mac **⌥⇧⌘1**, and on Wayland **Super+Alt+C**, captures it again without asking anything.
- On a Mac, with **Window** or **Screen** chosen, a drag takes only that part.
- **Enter** without an area takes the whole screen on Windows and Linux.
- On Linux the edges of windows attract the selection until you hold **Ctrl**.

### Windows

On a Mac, a picture of a window contains that window alone, even if something covers it, and keeps its rounded corners transparent.

On Wayland, **Window** opens the desktop's list of windows, for this one capture. On KDE you can point at a window for a picture instead: press **Window** or **Space** and click it. That picture shows what is on the screen there, also what covers the window.

On X11 and Windows the bar offers no window. Drag over it.

### Waiting before a capture

The timer on the bar waits 3, 5 or 10 seconds first, so you can open a menu or get ready to talk. On a Mac, **Start Now** skips the rest. On Linux desktops where something can float, press **D** for the timer. The screen is live until it runs out, and a picture shows what is there at the end.

## Recording

Choose **Recording**, then what to record. Adjust the area with its handles or the arrow keys (**Shift** for 10 pixels, and **Option** on a Mac or **Ctrl** elsewhere to change the size). Turn on the microphone or the computer's sound in the bar, and on a Mac your camera or your shortcuts too. Then press **Record** or **Return**. A picture uses the frozen screen and a recording starts from live frames.

On a Mac, a video of a window stays scoped to that window even when another app covers it. Closing or resizing the source ends the recording and keeps what can be played. While a window is being recorded, macOS shows a sharing symbol in its title bar, also in the recording. Record an area over the window to avoid that.

### While recording

On a Mac, and on Linux desktops where something can float, the bar shows the time and stays out of the recording. Drag it anywhere by an empty spot. Corners around the area show what is recorded. Elsewhere the recording runs in a small strip.

- The round arrow starts over with the same area and the same choices. That deletes the take. It asks before throwing away more than a few seconds. On Linux there is a short countdown before it starts again.
- The flag, **⇧⌘M** (**Ctrl+Shift+M** on X11 and Windows, **Super+Shift+M** on Wayland), marks the moment. Type a note if you like and press **Return**. See [notes](#notes-for-a-coding-agent).
- On a Mac and on KDE Plasma 6.6 or newer, the pen draws on the recorded area or the whole screen. Lines fade from the screen after a moment. In the editor they are marks like any other, so you can change or delete them. To scroll while the pen is on, scroll twice: the first one lifts the pen for a moment, the next one moves the page. **Esc** puts the pen down.
- **Stop** or **⇧⌘Return** ends the recording on a Mac. See [shortcuts](#settings-and-shortcuts) for the others.

KDE Plasma 6.6 and later keep the Linux bar out of the recording. Other desktops with the layer shell only show it beside the recorded area. The shortcut and a click on the tray icon always stop a desktop recording.

On a Mac you can also:

- Click the microphone, the speaker or the camera on the bar to mute or hide it, and again to bring it back. Muted sound is never written to disk, and a hidden camera is black in the original as well.
- Press the keyboard button before you start (**K**) to add the shortcuts you press as captions. Only shortcuts and keys like Esc, Return and the arrows are kept, never what you type.

### Keeping a window out of a recording

On a Mac and on KDE Plasma 6.6 or newer, a window can stay out of a recording. Choose **Recording**, point at the window and click **Hide Window** or press **H**. On KDE you can also click it with the other mouse button. You still see the window and can use it, but the recording shows what is behind it. Do the same again to let it in.

On a Mac, its menus and dialogs stay out as well once every open window of that app is hidden. On KDE they always do. If nothing can be hidden, the bar says why. When the recording ends, other apps can record the window again.

### Sound and camera

On a Mac the microphone starts on. On Windows and Linux both switches start off. Snipbara remembers your choice. If there is no microphone, the recording goes on without it and the editor says so. Snipbara opens the selected devices when you start recording. System audio may include other apps, even when you capture a small area. Screenshots never ask for audio access.

The bar, or the recording strip, shows a level meter for each input that is on. Each source gets its own 48 kHz track. Pause leaves the devices connected and leaves paused time out of both tracks.

- **Mac.** Open the packaged app to grant microphone permission. macOS asks when you first record with the microphone, and the recording starts after your answer. If you refuse, Snipbara offers to record without it. The microphone to use is in Settings. If it isn't connected, Snipbara uses the one macOS uses.
- **Windows.** Snipbara records the default microphone and playback device.
- **Linux.** PipeWire supplies the microphone and the sound of your output, on X11 and Wayland. Linux files use Opus audio in MP4, and some players only play AAC there. Mac and Windows files use AAC.

With your camera on (Mac), a round picture of you waits in the corner of the area. Drag it out of the way at any time. You see yourself as in a mirror while you record, and the video shows you the way others do.

### If something hiccups

If video encoding slows down, Snipbara drops waiting pictures and holds the last saved picture until the next one arrives. Motion can look less smooth during that stretch. The microphone and system audio keep their timing.

Snipbara follows the default audio devices. If a device disconnects after recording starts, the video and the other track keep running. Snipbara retries the input and fills the gap with silence. The bar or the strip says when it is reconnecting, and the editor warns you. If an input cannot start, check its permission or turn it off and try again.

## Cards and past captures

This is for the Mac and for Linux desktops where something can float. Elsewhere, a capture opens in the editor.

The capture flies to a card in the corner. It is already on the clipboard, so you can paste it right away. (**Settings → Copy captures right away** turns that off.) Click the card to edit it, or drag it into any app. The row below the picture copies, saves and edits, and **⋯** or a right click has the rest, such as Quick Look, pinning, copying the text and deleting. On a Mac it also shares.

After 9 seconds the card leans into the edge of the screen. Point at it to bring it back, or push it out of the screen to put it away. **Settings** lets it stay or close instead, and wait in the left corner. **Delete** can be undone for a few seconds, and then moves a copy to the Trash.

All of this also works while the editor is open. On a Mac the editor waits out of sight and comes back as you left it, with everything you can undo.

**Save** goes to:

- **Mac:** the folder macOS uses for its own screenshots.
- **Linux:** `Screenshots` in your folder for pictures and `Screencasts` in your folder for videos.

Or choose one folder for everything under **Settings → Saving**.

### Pinned pictures

A pinned picture stays above other windows. Drag it to move it and pull its corner or scroll to resize it. Point at it for the opacity, **Lock in Place**, copying, editing and unpinning. A locked one lets clicks through to the windows below, until you choose **Unlock Pinned Pictures** in the menu bar (Mac) or in the menu of the tray icon (Linux). **File → Pin Above Everything** pins an edited screenshot on a Mac.

### Recent captures

A strip at the bottom of the screen has everything from the last 7 days. **R** or the small stack on the bar opens it, and **Show All** above a card does too.

| | Mac | Linux |
| --- | --- | --- |
| Open it | **Capture → Recent Captures** (**⌘0**) or the menu bar | the menu of the tray icon, a right click on Snipbara in the taskbar, or `snipbara --recent` |
| Choose one | arrow keys | arrow keys |
| Show it larger, play a recording | **Space**, then the arrow keys go on to the next | the same |
| Edit, copy, save, delete | **Return**, **⌘C**, **⌘S**, **Delete** | **Enter**, **Ctrl+C**, **Ctrl+S**, **Del** |
| Search by name or words | just type, or **⌘F** | just type, or **Ctrl+F** |
| Go back | **Esc** | **Esc**, or a click anywhere else |

- A mouse wheel, a swipe or the arrows at both ends move the strip.
- Point at a picture to copy or edit it. **⋯** or a right click has everything else, with the keys for it.
- Drag a picture out of the strip into any app.
- Snipbara reads the words in the pictures once you type something, and forgets them when you close the search. If macOS could not read some of them, it says how many. Of a recording it reads up to twelve pictures from beginning to end, at least two seconds apart unless it is shorter than that, so it can miss words that were there only for a moment. Capitals, accents and curly quotes make no difference.

Originals stay privately on this computer, including whatever a redaction covers in the edited copy. The oldest go once they pass 10 GB. **Delete All…** in Settings deletes them all, and on a Mac so does the **⋯** menu of the strip.

## The editor

On a Mac the editor opens as large as the capture was on the screen, if there is room. Make its window larger or smaller and it stays like that for the next ones.

The tools are in the middle of the toolbar, and what the tool in your hand can do floats over the picture below them. Tools that belong together share a button, which remembers the last one you used.

| Tool | Key | Tool | Key |
| --- | --- | --- | --- |
| Select | **V** | Numbers | **N** |
| Arrow | **A** | Add a picture | **I** |
| Rectangle, oval, line | **R**, **O**, **L** | Blur, pixelate | **B**, **X** |
| Pen, highlighter | **P**, **H** | Spotlight, magnifier | **S**, **G** |
| Text | **T** | Crop | **C** |

### Marks

- Click a mark to select it, then drag it or its handles. **Option-drag** (**Alt-drag**) leaves a copy behind, and **⌘D** / **Ctrl+D** makes one. The arrow keys move it, with **Shift** by 10 pixels and with **Option** / **Alt** to change its size. **⌘]** and **⌘[** (**Ctrl+]** and **Ctrl+[**) put it in front of the others or behind them. **Delete** removes it.
- Hold **Shift** while drawing for 45° lines and squares. **1** to **7** pick a color, and on a Mac the circle with all colors opens any other. The dots and the slider beside them set the size.
- Drag the middle of an arrow or a line to bend it. An arrow can also be thin with an open head, or have a head at each end to show a distance. **A** picks the one you used last.
- Drag a corner of a label to make the text larger or smaller, and a side to choose where it breaks. Click a selected label, or press **Return**, to change its words. Double-click selects a word. **Return** finishes and **Shift-Return** starts a new line.
- The magnifier can be round, have corners, or show a place from somewhere else in the picture.
- Marks stay editable until you export, and the saved file has exactly the pixels you see.

### Crop, turn and combine

- **C** crops. Drag the frame, pick a shape such as 1:1 or 16:9, and press **Return**. **Esc** puts everything back as it was. Hold **Shift** to keep the shape while you drag and **Option** / **Alt** to keep the middle.
- **⌘R** / **Ctrl+R** turns a picture to the right and **⌘L** / **Ctrl+L** to the left. The crop bar has buttons to turn and flip it, and on a Mac the **Tools** menu does as well. Arrows and covered parts turn along, and words you added stay readable. Recordings can't be turned.
- **I** adds a picture. On a Mac you can pick one of your last captures there. You can also drop one on the editor or paste it with **⌘V** / **Ctrl+V**. It lies on top, so drag it where you want it and pull a corner to resize it. What you hide on it stays hidden when you move or copy the picture. On a screenshot, **Place Beside** puts it next to the capture instead. Both keep up to 2560 pixels of the picture.
- **Even Margins** crops a picture to the same space on every side. It shows up when the plain space around the content is uneven, also as **Even** while you crop.

### Backgrounds

The button beside **Share** (**⌥⌘I** / **Ctrl+Alt+I**) opens a panel. **Look** puts the capture on a background. Sliders set the space around it, the corners and the shadow, and it can have a fixed shape such as 16:9. Pick a color, a blurred copy of the capture or a picture of your own, which Snipbara keeps for next time. It works on recordings too.

**Save This Look** keeps a background with its space, corners, shadow and shape, to use it again with one click. **Use for new pictures** puts it behind every new picture right away, on the card and on the clipboard. The settings can turn that off again.

The panel also has **Review**, which finds words, private details and your notes.

### Copy, save and share

- **⌘C** / **Ctrl+C**, or **Return**, copies the result. A still is copied as an image and a movie as a file reference. Paste the movie before quitting Snipbara, or save a file if a destination does not accept file references.
- **⌘S** on a Mac saves where macOS keeps your screenshots. **Ctrl+S** on Windows and Linux saves a file.
- **Save…** (**⇧⌘S** / **Ctrl+Shift+S**) has the choices, with the estimated size: MP4 or GIF for a recording, PNG or JPG for a picture, how closely the JPG follows it, and a smaller size. Text on a plain page is usually smaller as a PNG, and photos as a JPG. Sharing and dragging use these choices too. A GIF has no sound.
- On a Mac, the share button in the toolbar and **Share…** under **⋯** on each card open the share menu. Drag the share button to pull the capture into a chat, an email or a folder. An edited clip that is still exporting arrives when it is ready. Dropped files stay available for an hour while Snipbara is running.

### Keeping your work

**Esc** puts down what you hold, one step at a time. After that it closes the editor, as long as you haven't changed anything. **⌘W** / **Ctrl+W** always closes it and keeps your edits. What you type still goes to the app you were in.

Snipbara keeps your edits with the capture while you work, so nothing is lost when you close the editor or the computer stops. Open it from the recent captures to continue. **File → Save Editable Copy…** (**⌥⌘S** / **Ctrl+Alt+S**) writes a `.snipbara` file you can keep or move to another computer. It contains the whole original, including anything you redacted and a camera you have hidden, so share the PNG or MP4 instead.

### Opening files

**File → Open…** (**⌘O** / **Ctrl+O**) opens such a file or any picture. On a Mac you can also choose **File → Open from Clipboard** or use **Open With** in Finder. On Windows and Linux, press **Ctrl+O**, or paste with **Ctrl+V** while nothing is open. On Linux, **Open a File…** is in the menu of the tray icon too. You can also drop a file on the window, except on Wayland. The file you opened never changes.

Other apps can start a selection on a Mac with the links `snipbara://capture`, `snipbara://window` and `snipbara://text`. A link never records or saves anything by itself.

## Recordings

### Trim

Drag the handles on the timeline. Or step with **←** and **→** and press **[** or **]** to keep the current frame as the first or last one. **Space** plays the selection.

To trim a long clip precisely, use the slider at the right, pinch over the timeline or press **⌘+** and **⌘−** (**Ctrl+** and **Ctrl−**). Scroll to move along it. **⌘0** / **Ctrl+0** shows the whole clip again. The timer shows the length that is left. On a Mac, trimming only the end usually avoids encoding the video again.

### Cuts and speed

- **Cut Pauses** takes out every part where nothing moves and nobody speaks, and leaves a moment before and after. A blinking caret or something that turns while a page loads counts as waiting. Clicks, notes, captions, zooms and marks with a time of their own stay. **Undo** brings all of it back, and each cut can be changed like any other.
- **Cut** (**⌘X** / **Ctrl+X**) takes out a part at the playhead. Drag its ends until the mistake is gone, or press **Bring Back**. **Shift-drag** over the timeline cuts exactly that.
- **Speed** makes a part faster or slower in the same way, from ½× to 8×. Click a part to change it again, and press **Delete** to undo it alone. Voices keep their pitch, and parts faster than 2× are silent.

### Zoom, pointer and marks

- **Zoom In** (**Z**) shows a part of a recording larger for a while, from the playhead. On a Mac and on Wayland it follows the pointer. The picture stands still while the pointer stays around one place and moves along with it otherwise. Drag the frame to keep it in one place instead, or its corners to change how much people see. Its row under the timeline sets when it shows, and **Delete** removes it. If a Mac recording has clicks, **Zoom In on Clicks** adds a zoom for each place.
- **Look** in the panel changes the pointer after recording, on a Mac and on Wayland. Hide it, make it larger or even out its movement. A Mac recording can also show where the mouse was clicked. Wayland doesn't tell that to any program. Until you change something, the pointer stays as it was recorded.
- A new mark shows for three seconds from the playhead. Blur, pixelate and Black Out cover the whole recording, so nothing shows up again later. Each mark has a row of its own under the timeline. Drag the ends of the row to change when it shows, or the middle to move it.
- **Follow Page** keeps the selected mark on what it covers while that scrolls or moves. Snipbara tells you when it loses the content and shows that moment.

### Captions and shortcuts

- **Sound** in the panel (**W**) writes captions from what is said, on a Mac or with [Whisper](#whisper), on the computer itself. Click one in the list or in the picture to correct it, or its row under the timeline to go there. Cutting out a mistake removes its words from the captions as well. Without Whisper, macOS asks for Speech Recognition the first time.
- If you turned on **Show Shortcuts, Not What You Type** (**K**) on the bar before recording (Mac), the shortcuts you press appear as captions. A switch in **Look** hides them again. macOS asks for Input Monitoring the first time.

### Camera

The recording keeps the camera picture separately, so you can still move it in the editor. Click it to resize it by the corners. **Look** has its size, three shapes, a switch that hides it and **Mirror**. macOS asks for the camera the first time. The camera is for Mac recordings.

### Sound

- **Sound** in the panel has a slider for each source, up to 150% for a quiet voice. Click the symbol beside it to mute or restore the source without losing the volume setting. The wave under the timeline shows where something is heard. Each drag is one undo step. Tab to a slider and use the arrow keys for 1% steps, or **Shift** with an arrow for 10%.
- **Save** and **Copy** include what you can hear, mixed in one stereo track. Silence both sources to remove audio from the MP4. A volume or mute change alone keeps the original video frames.
- **Save… → Save Only Sound…** asks for a folder. Snipbara creates a new folder inside it with a WAV file per audible track. The files follow the trim, the cuts and the volume settings. Muted and silent sources are left out.

## Text and private details

This works on a Mac and on Linux. On Linux it needs [Tesseract](#reading-text-on-linux).

| What you want to do | Mac | Linux |
| --- | --- | --- |
| Copy text without saving a screenshot | **⇧⌘2** over another app, or **Text** (**T**) on the bar | **Super+Shift+T** on Wayland, **Text** on the bar, or **Copy Text** in the menu of the tray icon |
| Select words in a picture or paused video | **⌘T**, or **Review → Select Text** in the panel | **Ctrl+T**, or the same |
| Copy the selected words | **⌘C** | **Ctrl+C** |
| Find words | **⌘F** | **Ctrl+F** |

- **Copy text.** Drag over it. The drag can be loose, or go straight across a line: words and lines that are mostly inside count as a whole. **Esc** cancels.
- **Select words.** Click a word or drag across several. **⌘A** / **Ctrl+A** selects everything.
- **Find in a screenshot.** Type. The panel lists every place. **Return** jumps to the next one and **Shift-Return** goes back.
- **Find in a recording.** On a Mac, choose **Screen** or **Speech**, then type. Click a place in the list, or **Play from Here** to watch from a match. Screen search looks about once a second and can miss brief text. Without Whisper, speech needs the packaged app, permission and a language that works on the device.

On a Mac, QR codes and barcodes are read too.

### Cover private details

- **Without the editor:** choose **Cover Private Details** in the **⋯** menu of a card or in the strip. Snipbara blacks out email addresses, phone and card numbers, street addresses, passwords and keys in the picture, in its file and on the clipboard. On a Mac, codes as well. The original stays, so the editor can move or remove the boxes.
- **For every new picture:** turn on **Look for private details in pictures** in Settings, and the card offers it by itself when there is something to cover.
- **In the editor:** in the panel choose **Look for Them**. Snipbara lists email addresses, phone and card numbers, street addresses, passwords and keys, and on a Mac also faces and codes. Clear what may stay, pick **Blur**, **Pixels** or **Black** and press **Cover**. One undo takes everything back.

**Check the result before sharing.** The scanner can miss details. For video it checks one paused frame. Each box you confirm covers the same spot for the whole clip, even if the subject moves.

To cover something by hand, use **Black Out**, the third choice next to blur. Blurred or pixelated text can sometimes be reconstructed, so only black hides it for good. All three cover the whole recording. If the private text moves, let the box follow it with **Follow Page** and play the clip before you share it. The shared file has the boxes burned in. The private original and the crash recovery files keep the original pixels until the take is released.

Recognition runs on your computer, when you ask for it. Only the switch for private details reads every new picture. Screen searches respect crops and covers. Both searches in recordings skip cuts and trims, and the one for speech also skips parts that play too fast to be heard. Speech uses audible tracks only and removes temporary pieces of audio as it goes, of about half a minute or, with Whisper, two. **Esc** closes the tool and drops its search results.

On a Mac, Snipbara uses Apple's Vision framework, on the device, through [objc2-vision](https://crates.io/crates/objc2-vision). No model files or outside service come with Snipbara. macOS prepares it once for each app, which can take a minute. Snipbara has that done after its first start, with a small picture of its own.

## See what changed

This is for the Mac and Linux. Take a picture, change something, and take the same place again. **Show What Changed** in the **⋯** menu of a card, in the strip or in the panel of the editor compares the two and puts a box around everything that is different.

- You don't have to hit the same area. A new line that moves the rest of the page counts as one change.
- **Space** or a click on the picture switches between now and before.
- **Outline** draws the boxes, and you can move or delete them like any other mark.
- **Put Both in One Picture** makes a new capture with both, named **Before** and **After**. What you had covered or cut off in the earlier one stays that way.

It looks through the pictures of the last seven days, on your computer.

## Turn a recording into a guide

1. Record yourself doing the task on a Mac.
2. Open the recording and choose **Note Every Click** under **Review** in the panel. Every click gets a numbered step with a picture from just before it and a name like *Click "Apply"*. It tells clicks, double clicks, right clicks and drags apart. The names come from the text on the screen, which your Mac reads by itself.
3. Read through the steps and correct their text, reorder them or delete some. **Cancel** takes all of them back.
4. Under **Share Notes**, choose **Copy** beside **Guide** for one picture that you can paste into a chat, or **Save…** for a web page. It is a single file that also works offline and prints well. Its name becomes the heading. A click on a picture shows the whole screen instead of the close-up.

Notes that you add yourself work as steps too, on every system. Cuts, crops and anything you covered are left out of both, but the text of a step stays as it was written, so read it once more after covering something.

## Scrolling captures

This works on a Mac and on Linux desktops where something can float, such as KDE.

1. Choose **Scrolling** on the bar. Click the part that scrolls, or drag over it. Lists and panels beside it are left out of the picture.
2. When the bar says **Scroll the page**, scroll the website, chat, PDF or document yourself, in any direction and as slowly as you like. The bar shows the height captured so far. You can turn around without adding the same part twice.
3. If the bar says that was too fast, scroll back the way it tells you until it catches up, then go on. **Done** puts the connected part on a card. So does **⇧⌘Return** on a Mac, or the capture shortcut on Linux. **×** throws it away.
4. Click the card to open the editor. Scroll or drag the scrollbar to look around. Use **B** to hide something, **⌘C** / **Ctrl+C** to copy or **⌘S** / **Ctrl+S** to save a PNG.

On a Mac you can also click **Scroll for Me**, and Snipbara scrolls to the end and finishes. **Stop Scrolling** hands the page back to you. macOS asks for the Accessibility permission before it allows this.

A header, a field to type in or a round button over the page shows up once, at the end where it belongs. Snipbara needs to recognize some of the page from one view to the next, so large jumps, blank stretches, identical rows and videos that fill the view can interrupt it. Films in the page, cards that slide in and see-through toolbars are fine. Scroll either up and down or sideways, and keep the window size and zoom fixed.

A picture can have up to 268 million pixels, which is about fifty screens of a large window. Snipbara stops there and keeps the page up to that point. A JPG can't be longer than 65,535 pixels, so save very long pages as a PNG.

## Keep the last minute

A bug rarely waits until you press Record. Turn on **Remember the last minute** in the settings, and Snipbara keeps the last minute of your screen. When something happened, that minute lands on a card like any other recording. In the editor you can pull its start further back, up to two more minutes if Snipbara had been running for that long. This is for the Mac and Linux.

| | How to keep it |
| --- | --- |
| Mac | **⌥⇧⌘Return**, or **Keep the Last Minute** in the menu bar |
| Linux | **Super+Alt+Return** on Wayland, the menu of the tray icon, or `snipbara --last` |

It is off until you turn it on. It records no sound, and everything stays on this computer and is deleted again after a few minutes unless you keep it, also after a crash. With two displays, you get the one with the pointer. It rests while you record or capture a page.

macOS shows its usual sign that the screen is being recorded, and stopping it there turns this off. On Linux, the desktop asks whether **Super+Alt+Return** may keep the minute. KDE shows a red dot in its panel and, unless you change that in its settings under **Notifications**, holds back notifications as long as any app captures the screen.

## Notes for a coding agent

A coding agent can't watch a recording. Snipbara turns one into something it can take in: what you said, and pictures of what you pointed at.

1. Turn on the microphone and record a window or an area.
2. Talk about what you see. Circle things with the pen on the bar while you talk, on a Mac and on KDE.
3. Stop, and click **Copy for Agent** on the card. Paste it into your coding agent.

That's all it needs. It gets everything in the order it happened:

- What you said, on a Mac or with [Whisper](#whisper). Speech becomes text on your computer and nothing leaves it. Without Whisper, macOS asks for permission the first time. The sound of your computer is left out, so a video or a call in the recording doesn't get mixed up with your words.
- A picture of everything you drew, with a close-up and its place in pixels.
- Your flags and notes, with their pictures.
- Where you clicked, on a Mac.
- A picture for what you only talked about, as long as something new was on the screen.

If nobody says or does anything in a recording, it gets a few pictures from beginning to end.

The words are in what you paste. The pictures are files on your computer, so the agent has to run there. They stay until you quit Snipbara. To keep them, open the recording and choose **Save…** beside **Coding agent** under **Review**. An agent on another computer needs that whole folder, with `review.md` in it.

The button is on the card of a recording that has your voice, a drawing or a flag. You'll find **Copy for Agent** in the menu of every recording as well, and in the editor under **Review**, or press **⇧⌘C** / **Ctrl+Shift+C**. The editor hands over what is left after your cuts, with the crop and everything you covered. Words from a muted microphone, or from a part that plays faster than 2×, are left out.

### Whisper

If you have [whisper.cpp](https://github.com/ggml-org/whisper.cpp), Snipbara uses it for everything that turns speech into text. It needs no permission, knows many languages and runs on your computer. On Linux and Windows it is what makes speech work at all.

On a Mac, two lines in the terminal set it up. The model is about 150 MB:

```sh
brew install whisper-cpp
curl -L --create-dirs -o ~/.cache/whisper/ggml-base.bin https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin
```

Snipbara looks for `whisper-cli` in your `PATH` and for models called `ggml-….bin` in `~/.cache/whisper`, `~/.cache/whisper.cpp`, `~/.local/share/whisper.cpp` and `~/whisper.cpp/models`. If there are several, it takes the most accurate one. [Larger models](https://huggingface.co/ggerganov/whisper.cpp) understand more and take longer. Models with `.en` in their name only know English.

Without Whisper, a Mac uses its own speech recognition. If you have both and prefer that one, turn off **Turn speech into text with Whisper** under **Settings → Recording**.

### Flags and typed notes

You can also mark a moment and type what should change there.

1. Press **⇧⌘M** on a Mac, **Ctrl+Shift+M** on X11 and Windows or **Super+Shift+M** on Wayland, or click the flag, at each moment you want to talk about. The mark is kept right away. Type what should change and press **Return**, or keep working and add the note later. Without one the field goes away after 5 seconds and the mark stays. The keyboard goes back to your app. On Linux, the field for the note needs a desktop where something can float. Without it the mark is kept all the same.
2. Stop recording. **Review** in the panel lists your notes, and **Add a Note** adds one at the playhead. Click its text, its flag on the timeline or press **M** to edit a note or its strokes. Browse with **↑ ↓**, reorder with **⌘↑ ⌘↓** (**Ctrl** on Windows and Linux), or delete one with the trash icon. **Done** keeps the changes. **Cancel** takes all of them back, also the notes you just added.

Cuts and trims filter and retime marks. Check the text of your notes separately for sensitive information. Strokes of a note stay out of the MP4.

On a Mac, **Note Every Click** writes these notes for you, one for each click in the recording, with the name of what you clicked. That gives an agent the exact steps to a bug.

**Voice notes** are optional, on a Mac. Open a note and choose **Write notes from the mic** to fill blank notes with speech recognition on the device. Without Whisper, this needs the packaged app, speech permission and a supported language. It uses up to two seconds before each mark and ten seconds after, stopping at cuts, trim ends and the notes next to it. It skips the system track, a muted microphone, excluded marks and text that is already there. Check the results before choosing **Done**.

If you mute the mic, set its volume to zero, play it faster than 2×, or cut or trim any part of a transcribed stretch, the review leaves that text out. Undo restores it. Replace the whole note to make it independent of the audio. Older microphone recordings have no timing information for notes, so any audio cut or trim excludes their original notes.

If a mark fails to save, press the shortcut again, or click the arrow that replaces the flag. If it is still unsaved when you stop, the editor says so until **Try Again** works. The current mark and one waiting mark stay in memory while recording goes on. Saving only part of a review leaves the other marks flagged as unsaved.

## Settings and shortcuts

Open the settings with **⌘,** on a Mac and **Ctrl+,** elsewhere. On Linux, **Settings…** in the menu of the tray icon and a right click on Snipbara in the taskbar open them too.

| Setting | Mac | Linux | Windows |
| --- | --- | --- | --- |
| Adjust before taking a picture | yes | yes | yes |
| Text size, up to 1.5 times larger, including the controls on the screen | yes | yes | yes |
| Frame rate, 30 or 60 fps | 60 to start with | 30 to start with | 30 to start with |
| A background behind new pictures | yes | yes | yes |
| Copy captures right away | yes | yes | |
| Look for private details in pictures | yes | yes | |
| Corner for new captures, and what becomes of them | yes | yes | |
| GIF for every new recording | yes | yes | |
| Folder to save in | yes | yes | |
| Delete recent captures | yes | yes | |
| Remember the last minute | yes | yes | |
| Keep drawings editable | yes | yes | |
| Show tips | yes | yes | |
| Open at login | yes | yes, waits in the tray | |
| Global shortcuts | change or turn off | **Change…** opens the page of your desktop | |
| Microphone to use | yes | | |
| Show clicks, show shortcuts you press | yes | | |
| Keep notifications out of recordings, hide desktop icons | yes | | |
| Peeking capybara | yes | | |
| Overview of what macOS allows | yes | | |

On a Mac, notifications stay out of recordings until you turn that off. A screenshot shows notifications as they are on screen. A recording with click rings or as a GIF has to be written again before you can paste it, so it takes longer to be ready. The card then says how far it is. With drawings it is quicker, because only those seconds are written again. On a Mac that already happens while the recording runs, unless the picture is 5K at 60 fps.

Turn off **Keep drawings editable** to draw right into the recording. It is then ready at once, however long it is, but you can't move or delete what you drew.

The settings also lead to Snipbara's website, its [Discord](https://amazynk.com/discord/?source=snipbara) and other apps from Amazynk. Nothing is fetched by Snipbara. Your browser opens the page when you click.

### Tips

Now and then a short tip comes up on a Mac or Linux, right after you did something the long way. Take the same area twice, collect parts of a page, cover three things by hand or take a picture again after something changed, and Snipbara says what would have been faster. Each one comes once, at most one a day, and never while you capture. **Settings → Show tips** turns them off.

### Global shortcuts

These work while another app is in front.

**Mac**

| Command | Keys |
| --- | --- |
| Capture | **⇧⌘1** |
| Copy text | **⇧⌘2** |
| Same area again | **⌥⇧⌘1** |
| Keep the last minute | **⌥⇧⌘Return** |
| Finish a recording | **⇧⌘Return** |
| Mark a moment | **⇧⌘M** |

Change them or turn them off in **Settings**. A new shortcut needs ⌘ or ⌃ and one more modifier, or a function key. **Delete** turns a shortcut off while its field waits. Settings warns you if macOS or another app already uses the keys. Some apps don't announce their shortcuts, so if nothing happens when you press yours, try different keys.

Each shortcut is only active while it can do something. The first four work between captures, the last two while recording. The one for the last minute needs its switch in Settings. The one to finish also works during a countdown and a scrolling capture.

**Linux**

| Command | Wayland | X11 |
| --- | --- | --- |
| Capture | **Super+Shift+C** | **Ctrl+Shift+1** |
| Finish a recording | **Super+Shift+C** | **Ctrl+Shift+Enter** |
| Mark a moment | **Super+Shift+M** | **Ctrl+Shift+M** |
| Copy text | **Super+Shift+T** | |
| Same area again | **Super+Alt+C** | |
| Keep the last minute | **Super+Alt+Return** | |

On Wayland the desktop asks once whether Snipbara may have these shortcuts, and you can choose other keys there or later in its settings. **Super+Alt+C** records the same area if that was your last choice. Any desktop can also run `snipbara --capture`, which does the same as the capture shortcut.

**Windows**

| Command | Keys |
| --- | --- |
| Finish a recording | **Ctrl+Shift+Enter** |
| Mark a moment | **Ctrl+Shift+M** |

Windows has no global shortcut to start a capture yet.

### Keys in Snipbara

The tool keys are in [The editor](#the-editor) and the keys of the bar in [Taking a picture](#taking-a-picture).

| Command | Mac | Windows and Linux |
| --- | --- | --- |
| Copy the capture | **⌘C** or **Return** | **Ctrl+C** or **Enter** |
| Save | **⌘S** | **Ctrl+S** |
| Save with choices | **⇧⌘S** | **Ctrl+Shift+S** |
| Save an editable copy | **⌥⌘S** | **Ctrl+Alt+S** |
| Open, paste | **⌘O**, **⌘V** | **Ctrl+O**, **Ctrl+V** |
| Undo, redo | **⌘Z**, **⇧⌘Z** | **Ctrl+Z**, **Ctrl+Y** |
| Duplicate, in front, behind | **⌘D**, **⌘]**, **⌘[** | **Ctrl+D**, **Ctrl+]**, **Ctrl+[** |
| Turn right, left | **⌘R**, **⌘L** | **Ctrl+R**, **Ctrl+L** |
| The panel | **⌥⌘I** | **Ctrl+Alt+I** |
| Select text, find | **⌘T**, **⌘F** | **Ctrl+T**, **Ctrl+F** (Linux) |
| Copy for a coding agent | **⇧⌘C** | **Ctrl+Shift+C** |
| Play, step | **Space**, **←** **→** | **Space**, **←** **→** |
| First and last frame to keep | **[**, **]** | **[**, **]** |
| Cut at the playhead | **⌘X** | **Ctrl+X** |
| Zoom In, Sound, notes | **Z**, **W**, **M** | **Z**, **W**, **M** |
| Zoom the timeline | **⌘+**, **⌘−**, **⌘0** | **Ctrl+**, **Ctrl−**, **Ctrl+0** |
| Show the saved file in Finder | **⇧⌘R** | |
| Settings | **⌘,** | **Ctrl+,** |
| Close | **⌘W** | **Ctrl+W** |
| Quit | **⌥⌘Q** | **Ctrl+Q** |

### The menu bar on a Mac

Snipbara stays in the menu bar. Start a capture there, even with the window closed, or open one of the last three captures. The menus at the top of the screen have every tool and command of the editor. During a recording the menu bar shows the elapsed time with Pause, Mark and Stop. **⌘W** closes the editor and leads back to the bar. **Esc** does the same if you only looked at a capture. **⌘Q** closes every window, and the shortcuts keep working. **Quit Snipbara** in the menu bar, or **⌥⌘Q**, really quits.

### Without a mouse

Screen readers can read and press every control. The timeline has three sliders for the playhead and both ends of the clip, which move one second per step. Tab goes through the buttons in a window and Return presses one. On the Mac bar, Tab switches between **Picture** and **Recording**, and choices have their own keys. Drawing and cropping still need a mouse. To select an area on a Mac without one, press Return in the overlay to take the last area, or the whole screen, or type a size first.

## Linux

### In the tray

Without the bar and the window Snipbara goes on in the tray, where the desktop has one. KDE does, GNOME needs an extension. Click the icon for the bar, or for the window where nothing can float. Its menu starts a capture, opens the settings, a file or the sample clip, brings back a recording that was cut short, shows or copies the log and quits. While you record, the icon has a red dot, and a click on it stops. Without a tray, closing the window quits.

### Sharing the screen on Wayland

The desktop asks what to share. Choose a screen and leave **Allow restoring on future sessions** checked, as KDE calls it. After that, a capture starts right away with the same screen. With more than one display, **Other Screen** on the bar changes it.

### The menu entry and commands

Snipbara adds itself to the menu of the desktop when it starts, in `~/.local/share/applications`. Wayland desktops need that entry for the icon and the shortcut. The menu of the icon in the taskbar and KRunner have these actions. In KRunner, type a few letters of one.

| Action | Command |
| --- | --- |
| Take a Picture | `snipbara --picture` |
| Record the Screen | `snipbara --record` |
| Capture the Same Area Again | `snipbara --again` |
| Keep the Last Minute | `snipbara --last` |
| Copy Text from the Screen | `snipbara --text` |
| Recent Captures | `snipbara --recent` |
| Settings | `snipbara --settings` |

### Reading text on Linux

Snipbara uses [Tesseract](https://github.com/tesseract-ocr/tesseract), available under Apache-2.0. Many desktops with KDE have it already. Without it everything else works, and the first time you want to copy text Snipbara gives you the command to install it:

| System | Command |
| --- | --- |
| Debian, Ubuntu, KDE neon | `sudo apt install tesseract-ocr` |
| Fedora | `sudo dnf install tesseract tesseract-langpack-eng` |
| Arch | `sudo pacman -S tesseract tesseract-data-eng` |
| openSUSE | `sudo zypper install tesseract-ocr tesseract-ocr-traineddata-english` |

It reads English and the language of your desktop, if its data is installed too, such as `tesseract-ocr-deu` for German on Debian. Phone numbers and street addresses are found by rules of our own there, so it recognizes fewer of them than macOS.

### What Linux needs

PipeWire 0.3.50 or later, libopus and a Vulkan driver. Wayland needs shared memory buffers.

## Privacy and where files are kept

Snipbara needs no account. Your captures stay on your computer until you send them somewhere yourself. Recognition of text, faces, codes and speech runs on the computer.

| What | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Recordings and crash recovery | `~/Library/Application Support/Snipbara/Recovery` | `%LOCALAPPDATA%\Snipbara\Recovery` | `~/.local/state/snipbara/recovery` |
| Screenshots of the last 7 days | `~/Library/Application Support/Snipbara/Recent` | | `~/.local/state/snipbara/recent` |
| Settings | `~/Library/Application Support/Snipbara/settings` | `%LOCALAPPDATA%\Snipbara\settings` | `~/.config/snipbara/settings` |
| Log | `~/Library/Logs/Snipbara/log.txt` | `%LOCALAPPDATA%\Snipbara\log.txt` | `~/.local/state/snipbara/log.txt` |

On Linux, `$XDG_STATE_HOME` and `$XDG_CONFIG_HOME` move these if you have set them.

On a Mac, and on Linux desktops with cards, what you capture from the screen stays for 7 days, up to 10 GB. Elsewhere, closing a saved clip or confirming that you discard it releases the recording.

The private originals still have whatever you covered. So do the recovery files and `.snipbara` files. Share the exported PNG or MP4.

## Recovering a recording

If Snipbara or the computer stops in the middle of a recording, open Snipbara again and choose **Recover**. On a Mac the bar offers it. The editor opens with the video that survived and separate controls for the audio. Recovery can be cancelled and tried again. Use **Save** to keep the movie and **Save Only Sound…** to keep separate WAVs. **Discard** asks for confirmation.

Recovery also restores saved marks, notes and their order. If Snipbara cannot read the notes, press **Try Again**. Leaving that recovery keeps the original take and its screenshots available. Strokes you were still drawing, pending writes and changes still open in the notes editor may be lost. Check crop, trim and redaction again after recovery. Discarding the recording removes its private mark files.

Unsaved edits and the last incomplete piece of video can be lost. A crash before the first complete piece can leave nothing to play. Recovery needs free space for a rebuilt movie.

## When something goes wrong

Snipbara keeps a log of what it did and what failed. It never has recognized text or pictures, but an error can name a file. Nothing is sent anywhere. To send it to someone, open its folder and drag the selected file into a message:

- **Mac:** choose **Help → Show Log in Finder**, or **Settings → General → Log** while only the icon in the menu bar is there.
- **Linux:** choose **Show Log File** in the menu of the tray icon, or **Copy Log for a Bug Report** and paste it. Both are also under **Settings → Help**.
- **Windows:** press **Settings** at the top of the first screen and choose **Help**.

The files are listed [above](#privacy-and-where-files-are-kept). A log that has grown too long starts over, and the older part is next to it as `log.old.txt`. On Linux it also says where in the code a crash was.

Ask on [Discord](https://amazynk.com/discord/?source=snipbara) and report bugs in [the issues](https://github.com/amazynk/snipbara/issues). Security problems go privately, as [SECURITY.md](../SECURITY.md) describes.

## Known limits

- **Not tried yet.** The [Mac checks](measurements.md#macos-engine-checks) used synthetic tones, a native system-audio cue and isolated test windows. Physical microphone capture, device swaps, permission prompts, Windows, GNOME, X11, and two displays or 125 and 150 % scaling on Linux still need hands-on checks. Check that the controls stay out of a recording on your desktop before recording sensitive material.
- **Windows** has no cards, past captures, scrolling captures, text tools or global shortcut to start a capture yet.
- **Linux** recordings have no camera, shortcut captions or click rings. X11 recordings have no pointer. A screen reader gets the choice in a window.
- **Disk space.** Each audio input uses about 11.5 MB of temporary storage per minute while you edit. Export the separate tracks before closing the clip if you want to keep them. WAV export supports up to 4 GiB per track.
- **A lost source** ends the capture, and Snipbara tries to finish the part that can be played. That includes stopping it with the red dot of the desktop.
- **Video** uses H.264 by default. On a Mac, a side above 4,096 pixels or a pixel count above 4,096 × 2,304 selects HEVC. Some people you send it to may need a player that reads HEVC. Odd sizes are padded by one pixel. The Linux encoder accepts padded sizes of at least 16 × 16 and at most 36,864 blocks of 16 × 16 pixels, roughly 4K.
- **The file system** has to support hard links. Quitting removes temporary clipboard files.
