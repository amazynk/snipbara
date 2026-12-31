# Roadmap

Snipbara is for an everyday job: record a bug, cut out the false start, point at the problem and
drop the clip into a conversation. It stays free and open source, needs no account and does its
work on your computer. Here is what comes next and why. There are no dates.

## Next

### The Mac by hand

Much of the Mac app has been checked with synthetic content and through the accessibility
interface, and not yet by a person with real devices. That comes first.

- A real microphone and camera, their permission prompts and an unplugged device.
- Dragging a capture into chat apps, Mail, Finder and browser uploads, because they accept
  different things. Also over full-screen apps, with a mouse and a trackpad.
- VoiceOver. Recording and trimming work through the accessibility interface, but drawing and
  cropping still need a mouse.
- Real clicks for click rings, step notes and zoom suggestions.
- Speech Recognition on a real voice, including denied permission.
- An M1, the oldest Mac we support.

### Speed and quality of recording

A recorder has to be quick and must not lose pictures. The targets below are for a warm app and
a 1080p60 recording.

| Interaction | Target at the 95th percentile |
| --- | --- |
| Shortcut to first visible response | 50 ms |
| Record to first accepted frame, with permission already granted | 150 ms |
| Stop to a preview with working trim handles | 100 ms |
| Drag to visible handle movement | One display refresh, 8.3 ms at 120 Hz |
| Release a trim handle to the exact frame | 100 ms |
| Stop to a pasteable, unchanged 30-second clip | 300 ms |

The [first results](measurements.md#from-shortcut-to-file) meet the first and the last row. An
exact frame at 5K takes 53 ms in the median and up to 125 ms, so the slowest seeks miss their
target. Still to do: measure from input to the screen, record through sleep, display changes and
low disk space, and record the real screen after the app has been napping.

### Windows

Snipbara builds for Windows, but nobody has run it on a real Windows yet. That is the first
step. Then come the bar, the choice on the screen and the cards that the Mac and KDE have,
followed by text tools and scrolling captures, and the things a Windows app should do:

- Capture controls in the [notification area](https://learn.microsoft.com/en-us/windows/win32/shell/notification-area),
  with Stop reachable when the icon is hidden.
- [Snap Layouts](https://learn.microsoft.com/en-us/windows/apps/desktop/modernize/ui/apply-snap-layout-menu),
  export progress in the taskbar and changes of [display scale](https://learn.microsoft.com/en-us/windows/win32/hidpi/high-dpi-desktop-application-development-on-windows)
  during a drag.
- Show in File Explorer, right-click menus, visible keyboard focus and dropping clips as files.

### Linux

Snipbara should feel like a part of the system it runs on. KDE comes first, then GNOME with what
it allows.

- Show the camera in recordings, and record the pointer on X11.
- Show clicks, once a desktop tells other programs about them.
- Read QR codes and find faces. Both need something besides Tesseract.
- Hide a window while a recording runs.
- A package for each system, so Snipbara arrives, updates and leaves like any other app.
- Use the desktop's [file chooser](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.FileChooser.html),
  and support drag and drop without shell extensions.
- Keep a capture that isn't saved yet when the shortcut starts the next one.
- Draw again after the graphics driver has restarted.
- Let a screen reader work with what floats. Now it gets the choice in the window.

### Maybe

- Shortcuts actions on the Mac. Until then, links like `snipbara://capture` start a selection.
- Sharing links that upload to storage you own. Dragging a file into a chat covers most sharing.
- Sending a capture to a phone with [KDE Connect](https://kdeconnect.kde.org).

## Open checks

- Speech in a real recording with both tracks, a muted track and a phrase that crosses a segment
  boundary.
- The text picker with **⇧⌘2** across displays with different scales and over full-screen Spaces.
- Face suggestions, with someone who has agreed to it.
- Choosing on a real X11 desktop, and two displays or 125 and 150 % scaling on Linux.
- The tray, the shortcuts, the window that comes back and the kept screen on GNOME.
- KDE Plasma before 6.6.
- Scrolling captures in browsers, PDF viewers and chat apps on Linux.
- Notes for a coding agent on real bugs, with more than one agent.

## Not planned

- **Our own cloud or accounts.** We would have to pay for servers and look after other people's
  private recordings.
- **Recording that starts by itself.** Snipbara records only when you start it, or keeps the last
  minute after you turned that on.
- **Sending captures to an online recognition service.** Recognition stays on the computer.

## Checking the work

Use synthetic content and try each change by hand. For editor changes, compare the saved file
with the preview. Every real bug gets a small automated test that fails without its fix, and so
does an especially subtle risk, such as a removed frame appearing in an export.
