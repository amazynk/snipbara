<div align="center">

<img src="packaging/icons/snipbara.png" width="128" height="128" alt="Snipbara's icon, a capybara leaning on a screen">

# Snipbara

**Just show them.**

Take a screenshot or record your screen. Drag over it, drop it in the chat, done.<br>
Free for Mac, Windows and Linux.

[Download](https://github.com/amazynk/snipbara/releases/latest) · [Website](https://amazynk.com/snipbara/) · [Guide](docs/guide.md) · [Discord](https://amazynk.com/discord/?source=snipbara)

[![CI](https://github.com/amazynk/snipbara/actions/workflows/ci.yml/badge.svg)](https://github.com/amazynk/snipbara/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/amazynk/snipbara?style=flat-square&color=009e9c&label=release)](https://github.com/amazynk/snipbara/releases/latest)
[![Licence: MIT](https://img.shields.io/badge/licence-MIT-009e9c?style=flat-square)](LICENSE)
[![Discord](https://img.shields.io/badge/chat-Discord-5865f2?style=flat-square)](https://amazynk.com/discord/?source=snipbara)

<a href="https://amazynk.com/snipbara/#film"><img src=".github/assets/film.jpg" width="100%" alt="Watch the film. A capybara jumps into a lake at sunset, beside the words Just show them."></a>

</div>

## Drag. And you've got it.

<img src=".github/assets/snip.webp" width="100%" alt="Dragging over a map, the picture lands in the corner of the screen, gets dropped into a chat, and a friend answers: ohhh, got it">

Your picture waits in the corner, already copied. Paste it, or drag it straight into the chat.

<table>
<tr>
<td width="50%" valign="top">
<img src=".github/assets/trim.jpg" alt="A recording in the editor. Yellow handles on the timeline keep the five seconds that matter.">
<h3>Record your screen, and keep only the good part</h3>
Pull the yellow ends together. Or press <b>Cut Pauses</b>, and every bit where nothing happens is gone. Save it as MP4 or GIF.
</td>
<td width="50%" valign="top">
<img src=".github/assets/point.jpg" alt="A red arrow points at a house on a map, with a label that says right here!">
<h3>Point at what matters</h3>
Arrows, boxes, numbers, a highlighter, a magnifier, your own handwriting. Change any of it later.
</td>
</tr>
<tr>
<td valign="top">
<img src=".github/assets/hide.jpg" alt="A booking page with the email address, phone number, card number and address blacked out">
<h3>Hide what doesn't</h3>
Snipbara looks for emails, phone numbers, card numbers, addresses and passwords, and covers them in one click. Have a look before you share, it can miss one.
</td>
<td valign="top">
<img src=".github/assets/words.jpg" alt="A photo of a wooden sign, and the same words pasted into a note">
<h3>Lift the words right out of a picture</h3>
A sign, a slide, an error that won't let you select it. Drag over it and paste the words.
</td>
</tr>
<tr>
<td valign="top">
<img src=".github/assets/page.jpg" alt="A long web page as one tall picture">
<h3>Get the whole page</h3>
Scroll, and Snipbara puts it together into one long picture. Chats and PDFs too.
</td>
<td valign="top">
<img src=".github/assets/minute.jpg" alt="A capybara floats in a lake. In the corner of the screen waits a card with the last minute.">
<h3>And that moment you just missed? You didn't.</h3>
Snipbara can remember the last minute of your screen. Something happens, you press the keys, and it's yours. It's off until you turn it on.
</td>
</tr>
</table>

### Talking to Claude, Codex or another coding agent?

Record your screen, say what's wrong and circle it. Then click **Copy for Agent** and paste. It gets your words and a picture of everything you pointed at. If you have Whisper, Snipbara uses it. Otherwise your Mac writes down what you said by itself.

There's more in there: captions, zooms, your camera in the corner, pinned pictures. The [guide](docs/guide.md) has all of it.

## Get it

| | Download | Then |
| --- | --- | --- |
| **Mac**<br>macOS 13 or newer, Apple silicon | `.dmg` | press <kbd>⇧</kbd> <kbd>⌘</kbd> <kbd>1</kbd> |
| **Windows**<br>10 or 11, 64-bit | `Setup.exe` or `.zip` | click **New Capture** |
| **Linux**<br>best on KDE Plasma, needs PipeWire and Vulkan | `.AppImage`, `.deb` or `.tar.gz`, for x86 and ARM | press <kbd>Super</kbd> <kbd>⇧</kbd> <kbd>C</kbd> on Wayland, <kbd>Ctrl</kbd> <kbd>⇧</kbd> <kbd>1</kbd> on X11 |

**[Go to the downloads →](https://github.com/amazynk/snipbara/releases/latest)**

The Windows files aren't signed yet, so Windows will ask if you're sure. `SHA256SUMS` on the same page lets you check them.

### What works where

This is the first release, and not every system has everything yet.

| | Mac | Linux with KDE Plasma | Other Linux | Windows |
| --- | :-: | :-: | :-: | :-: |
| Screenshots, recording, trimming, drawing | ✓ | ✓ | ✓ | ✓ |
| Copy text, find private details | ✓ | ✓ | ✓ | |
| The last minute | ✓ | ✓ | ✓ | |
| The bar, cards, past captures, whole pages | ✓ | ✓ | some | |
| Camera, captions, step-by-step guides | ✓ | | | |

Reading text on Linux needs [Tesseract](docs/guide.md#reading-text-on-linux). The guide lists the [known limits](docs/guide.md#known-limits).

## Your screen is your business

No account, no ads, nothing uploaded. Reading text, finding private details and writing captions all happen on your computer. Your captures go where you send them and nowhere else.

## Say hi

Got an idea, or did something break? Tell us on [Discord](https://amazynk.com/discord/?source=snipbara) or [open an issue](https://github.com/amazynk/snipbara/issues/new/choose). Better yet, show us.

Found a security problem? Please report it [privately](SECURITY.md).

## Build it yourself

```sh
git clone https://github.com/amazynk/snipbara.git
cd snipbara
cargo run --release
```

[HACKING.md](HACKING.md) says what your system needs first. [CONTRIBUTING.md](CONTRIBUTING.md) is for sending changes, and [docs/architecture.md](docs/architecture.md) explains how it all fits together.

## More from Amazynk

Snipbara is made by [Amazynk](https://amazynk.com), the people behind [Zynk](https://zynk.it), which sends files of any size to anyone. These are free too:

<table>
<tr>
<td align="center" width="16%"><a href="https://amazynk.com/specular/"><img src="packaging/icons/family/specular.png" width="64" alt=""><br><b>Specular</b></a><br>photos</td>
<td align="center" width="16%"><a href="https://amazynk.com/pagebara/"><img src="packaging/icons/family/pagebara.png" width="64" alt=""><br><b>Pagebara</b></a><br>PDFs</td>
<td align="center" width="16%"><a href="https://amazynk.com/baler/"><img src="packaging/icons/family/baler.png" width="64" alt=""><br><b>Baler</b></a><br>archives</td>
<td align="center" width="16%"><a href="https://amazynk.com/haul/"><img src="packaging/icons/family/haul.png" width="64" alt=""><br><b>Haul</b></a><br>downloads</td>
<td align="center" width="16%"><a href="https://amazynk.com/foundling/"><img src="packaging/icons/family/foundling.png" width="64" alt=""><br><b>Foundling</b></a><br>lost files</td>
<td align="center" width="16%"><a href="https://amazynk.com/spacebooster/"><img src="packaging/icons/family/spacebooster.png" width="64" alt=""><br><b>Spacebooster</b></a><br>full disks</td>
</tr>
</table>

## Licence

[MIT](LICENSE). The parts by others are listed in [THIRD-PARTY-LICENSES.md](THIRD-PARTY-LICENSES.md).
