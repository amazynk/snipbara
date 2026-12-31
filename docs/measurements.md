# Measurements

What we have measured in Snipbara, with the machine and date of each check. Most are single runs on synthetic content, so small differences mean little. [How Snipbara is built](architecture.md) explains the designs behind them.

## Track controls

17 December 2026 · Apple Silicon Mac.

With the sample microphone at 59% and system audio at 30%, we trimmed the start and saved both the MP4 and separate WAVs. The two WAVs each contained 412,000 stereo sample frames. Combining them matched the decoded MP4 audio with zero samples of offset.

## Sync checks

- The cropped and trimmed 60 fps recording decoded successfully. Its 16,644 video frames and stereo AAC track both started at zero and ended at 4:37.400.
- Across two 60 fps runs with 12 pauses each, 59 of 60 synthetic flashes aligned with their tones within one frame. One differed by two frames (33 ms). The offset did not grow across the runs.
- A separate mixer check passed 100 pause boundaries with delayed packets. All 24,000 expected sample frames matched and no paused samples survived.

## macOS engine checks

20 December 2026 · Apple M3 Max, 48 GB, macOS 27.2.1 · Rust release build. These are individual runs. Media inspection used FFmpeg and ffprobe outside the app. The app still runs without them.

### Motion and backpressure

A separate native test window moved five bars. ScreenCaptureKit recorded just that window at 60 fps. For each decoded frame, the checker reduced the image to 256 × 144 and compared the bright bar positions with the previous frame. This detects repeated pictures even when a file contains 60 samples per second.

| Mac window | Earlier capture at a 60 Hz limit | Final capture at a 90 Hz limit | Final encoded samples |
| --- | --- | --- | --- |
| 3840 × 2160, H.264 | 432 changes in 480 intervals | 477 in 479 | 480 in 8.000 s |
| 5120 × 2880, HEVC | 427 changes in 477 intervals | 474 in 476 | 477 in 7.950 s |

The faster input limit gives the 60 Hz recorder a newer picture to sample. Both final clips had two adjacent pairs with no detected change. The test used moving bars, so these results do not establish performance for games or a full display. Resizing the test window ended capture with a warning and left 2.13 seconds playable. Closing a separate target also preserved the captured segment.

In separate load checks, the source cycled six preallocated high-motion images and supplied two synthetic audio tracks. No live display was involved.

- **Codec choice.** The same 5K packed input yielded 156 encoded pictures in 399 ticks with H.264 and 382 with HEVC. Mac captures now select HEVC for very large frames. Playback requires a compatible decoder.
- **Queue depth.** With native pixel buffers the single waiting slot held the previous image for 6 of 399 ticks at 4K and 16 of 399 at 5K. Allowing two waiting pictures gave 1,801 of 1,801 encoded ticks at 4K and 1,800 of 1,800 at 5K over about 30 seconds each. This counts encoder submissions, not distinct source pictures.
- **Forced stall.** Blocking the video writer for 2.4 seconds at each size left 275 pictures for 399 ticks. The previous picture covered the other 124 ticks. Both MP4s had 6.650 seconds of video and audio. Cross-correlation against the source WAV mix found zero samples of lag at four points including during and after the stall. Motion still freezes during the stall.

### Painting marks

22 December 2026 · M3 Max, macOS 27.3 · Release build · Best of five runs on a synthetic page. Each time covers copying the changed area and painting it, without the GPU upload.

| Repaint | 3840 × 2160 | 5120 × 2880 |
| --- | --- | --- |
| One arrow of ordinary size | 0.8 ms | 1.2 ms |
| Arrow from corner to corner | 3.2 ms | 4.6 ms |
| Spotlight, which dims the whole picture | 2.1 ms | 3.4 ms |
| Blur over 2500 × 1400 pixels | 4.7 ms | 4.8 ms |
| 18 marks of every kind but spotlight, whole picture | 11.6 ms | 14.4 ms |

Before large areas were split between cores, the last row took 29.9 and 42.4 ms.

The same run painted 1200 × 700 pictures tile by tile, with and without a crop, and compared every tile with the whole picture and the export. All bytes matched. So did repainting only the reported areas after each of 23 edits. In the app, an arrow set to show from 3.25 to 7.58 seconds appeared in the exported MP4 at those times, and the file kept all 530 frames.

### Drawings in a recording

On a MacBook Pro with M3 Max, a release build, from Stop until the file was complete. The recordings were made for this and had circles drawn on them at 30 fps.

| Recording | Encoded at the end | Encoded while it runs |
| --- | --- | --- |
| 3456 × 2168, 141 s, 15 circles | 16 s | 0.97 s |
| 3456 × 2168, 24 s | 6.6 s | 1.0 s |
| 5120 × 2880, 24 s | 13.1 s | 1.4 s |

With **Keep drawings editable** off, a recording was complete about 0.2 s after Stop. At 5120 × 2880 and 60 fps, drawings are still encoded at the end.

### GIF and size estimates

22 December 2026 · M3 Max, macOS 27.3 · Release build · Two synthetic 8-second clips of moving text at 2560 × 1440 and 30 fps, and a 4-second test pattern at 5120 × 2880 and 60 fps. One run each.

| Export | Size | Time |
| --- | --- | --- |
| GIF at 1280, three clips | 4.9, 11.5 and 6.5 MB | 1.0, 1.9 and 1.8 s |
| GIF at 1280, smaller file | 1.9, 5.6 and 2.3 MB | 0.6, 1.0 and 1.3 s |
| MP4 at 1280, smaller file | 1.4, 1.7 and 1.4 MB | 0.4, 0.4 and 1.3 s |

Pillow and FFmpeg decoded six GIFs to identical pictures, with every picture at the right moment and a total length equal to the recording. The average color error against the recording was 1.3 to 3.7 of 255 levels. Resized MP4s had all 240 frames and matched FFmpeg's own scaling with an SSIM of at least 0.997, or 0.972 for the test pattern with its fine checkerboard.

The first size estimates measured four fixed moments of a clip. They were close on the clips above, which move all the time, but not on recordings that mostly stand still. The current ones follow the changes in the picture. Both were compared with real exports at 1280 pixels wide:

| Clip | GIF, four moments | GIF, now | MP4, four moments | MP4, now |
| --- | --- | --- | --- | --- |
| Web page with clicks, 11.5 s | −51 to +10% | −11 to +5% | −13 to +4% | −9 to +20% |
| From the recorder, mostly still, 9.4 s | +9 to +103% | −14 to −6% | −44 to −3% | −5 to +9% |
| Scrolling text, 8 s | −4 to +1% | under 1% | +10 to +33% | −17 to +20% |
| One minute, mostly still | −66 to +40% | −21 to +5% | +7% | +7% |
| The web page at 5120 × 3200 | −7 to +9% | −4 to +3% | not measured | not measured |

Each range covers a plain export and ones with zooms, a restyled pointer and a background. A GIF estimate now takes 0.1 to 1.6 seconds and used to take 0.1 to 0.8. MP4 went from 0.2 to 0.8 up to 0.3 to 2.1 seconds. MP4 sizes vary by 10 to 20% between two exports of the same clip, so those estimates can't get much closer.

### Separating the pointer

22 December 2026 · M3 Max, macOS 27.3, 5K display at 120 Hz · Release build · A test window with still and scrolling text while the pointer moved in loops, stopped and jumped.

- **Second stream.** The main stream delivered 80 pictures a second at 5120 × 2880 without it and 82 with it. Both are above the 60 we record. WindowServer used about 50% of a core either way.
- **Recording.** A 5120 × 2600 window gave 213 distinct pictures in 213 frames, and the recorder used 16.5% of a core. Four seconds at 2400 × 1600 finished 81 to 95 ms after Stop.
- **Completeness.** Five of six recordings had the clean pixels for every frame. One missed a single frame of 241.
- **Result.** With the pointer hidden, nothing but codec noise was left over the still text, apart from that one frame. A partial repaint gave the same bytes as a full one at 36 moments. The exported video matched single rendered frames with an SSIM of 0.996.
- **Size.** 210 to 290 KB for three to five seconds, of which about 100 KB is the pointer's image.
- **Damage.** Of 36 cut off or altered files, 24 were still usable, 12 were ignored and none stopped the recording from opening.

The pointer was moved by a program and the clicks were added to the file by hand. The packaged app also saved clean pixels for all 675 frames of a display recording, but the redrawn result was not inspected. A real mouse, other pointer shapes and an M1 are still to be tried.

### Zooming into a recording

22 December 2026 · M3 Max, macOS 27.3 · Release build · One synthetic 2400 × 1600 recording of 243 frames with clicks added by hand.

Two suggested zooms covered both places that were clicked. The scale changed by at most 4.4% between two frames. The full-size export kept all 243 frames and took 1.2 seconds. At 1280 pixels, MP4 took 0.6 seconds and GIF 1.6 seconds. A 2× zoom scaled back down differed from the original by 0.56 of 255 levels on average, and by 38 at most. The preview uses the GPU's own scaling, so its edges look slightly softer than the export.

### Following content

22 December 2026 · M3 Max, macOS 27.3 · Release build · Two synthetic 2560 × 1440 clips, 8 seconds at 30 fps. A page scrolls smoothly, flicks one line out of view and brings it back under a fixed header. One clip has varied text and the other a table whose rows differ in a few digits.

From 24 slightly different starting boxes in each clip, the mark sat on the exact pixel in every frame it called certain. It reported the two or three frames in which the line slides under the header, and at most two others. One search took about 1.8 seconds.

### Scrolling screenshots

These checks used local synthetic windows on the M3 Max. The durations below describe the programmed scrolling motion, excluding capture setup and PNG export.

- A 1,440 × 1,040 WebKit window showed a list with repeated labels, changing numbers and fixed bars at both ends. Scrolling 19,120 physical pixels over 2.7, 0.95 and 0.68 seconds produced pixel-identical 1,440 × 20,160 PNGs in the final runs. A cropped capture matched the corresponding region of the full image.
- A native image view displayed a generated PDF at the same viewport size. Continuous scrolling and sixteen 700-pixel jumps both produced 1,440 × 12,240 PNGs. The largest color difference was 3 on an 8-bit channel.
- A 5,000-pixel jump triggered the reconnect prompt. Finishing there returned the original 1,040 rows with a warning. Returning to 380 pixels from the start yielded 1,420 rows. Closing or resizing the source retained the connected portion. An injected permission failure before the first frame produced no image.
- Separate in-memory text fixtures from 740 × 600 through 5,120 × 2,880 matched the source pixels in both directions, including backtracking and jumps of 80% of the viewport. These checks exercise the matcher independently of frame delivery.
- The editor reached the bottom of the 20,160-row page using the scrollbar. A redaction at row 18,813 covered the same content in the preview and the exported PNG.

#### Very long pages

24 December 2026 · Apple M3 Max, macOS 27.3 · release build · a synthetic chat page seen through a window of 2,972 × 1,688 pixels. A test program did the joining, without a screen.

| | Limit before | Limit now |
| --- | --- | --- |
| Longest picture | 22,580 rows, 13 screens | 90,317 rows, 53 screens |
| Joining one view, at any length | 2.7 ms | 2.8 ms |
| Finishing and writing the PNG | 0.14 s, 8 MB | 0.6 s, 33 MB |
| Most memory on the way | 0.4 GB | 1.6 GB |
| Memory left after closing it | 0.4 GB | 0.26 GB |

- Saving the longest page with a redaction near its end took 0.9 seconds. The file showed the redaction and was the same in every other row.
- macOS refused the raw pixels of that page on the clipboard. As a PNG it took 0.4 seconds, and what came back was the same in every row. The PNG takes 1 to 34 ms for pictures up to 2,972 × 2,600.
- Reading its text took 9 seconds.
- macOS kept 1.3 GB after the longest page was closed, until blocks above 128 MB went straight back to it. `MallocLargeCache=0` does the same for all sizes, but a GIF export then took 4.5 instead of 3.4 seconds.

#### Chat windows and lists

On 24 December 2026 a capture of a chat app asked to scroll back however slowly it was scrolled. The matcher compared whole lines, and the list beside the conversation never moves. We rendered such a window at 2,880 × 1,800, with a list, a header and a field over the end, and moved the conversation up under them. Every picture is compared with the page pixel by pixel.

| Views that asked to scroll back | Before | Now |
| --- | --- | --- |
| Whole window, 3 px between views | 153 of 160 | 0 of 160 |
| Whole window, 40 px between views, with a caret and a “Working…” line | 153 of 160 | 0 of 160 |
| Whole window, 400 px between views | 10 of 17 | 0 of 17 |
| Four lists that differ in a few digits, with random jumps, where a fifth of the view was still there | 122 | 0 |

- 4,800 replays over the four lists joined nothing in the wrong place. Neither did 480 random runs over chat windows and web pages with late images, photos, videos, dark colors, floating bars and sideways scrolling.
- Where a fast scroll turns around before the page has painted, the last few pixels at that end can stay blank. Over a smooth photo the picture can end up to 14 pixels early.
- A WebKit window with a real list, field and caret was scrolled at 1 to 40 points per event. A PDFKit window was scrolled at three speeds. None asked to scroll back. The PDF pictures agreed with each other in every row, and the others with stationary captures except where a floating button stood in those.
- One view took 4 to 5 ms at 2,880 × 1,800, up from 2 to 3 ms, and 5 to 7 ms at 5,120 × 2,880, up from 4 to 5 ms. The next section has the current numbers.

#### Web pages with toolbars, films and cards that slide in

On 25 December 2026 a capture of a gallery page lost its overlap in two browsers, and so did a PDF with little on its pages. The toolbar lets the page shine through, pictures of the page play films, and cards fade in while they slide. We recorded 20 scrolls over real pages and PDFs in WebKit and PDFKit windows and replayed them. The tests draw 22 pages with the same difficulties and compare every picture with the page.

| | Before | Now |
| --- | --- | --- |
| Drawn pages that come out right | 7 of 22 | 22 of 22 |
| One view at 2,880 × 1,800, scrolled slowly | 4.7 ms | 6.1 ms |
| One view, scrolled fast | 3.4 ms | 3.8 ms |
| One view, only a caret blinks | 4.2 ms | 1.6 ms |
| One view, a “Working…” line moves | 5.8 ms | 4.7 ms |

- 16 of the 20 recorded scrolls came out complete. The others miss blank rows, except one with extreme flicks. That one asked to scroll back.
- 600 replays over the four lists joined nothing in the wrong place. In 21 of them a jump by whole rows of the list was taken for resting.
- These are replays and test windows. The first captures in the browsers themselves, below, showed what was still missing.

#### In real browsers and in Preview

On 28 December 2026 the release build captured the same gallery page in Chrome and Brave, and a PDF with 168 pages in Preview, on an M3 Max. The films on the cards show other pages that scroll, so they move like the page does but by another distance. They also start all at once, and after a hard flick the page is empty until more has loaded.

| | Before | Now |
| --- | --- | --- |
| Recorded scrolls over five pages in Chrome that come out complete | 5 of 10 | 10 of 10 |
| Slow captures in Chrome, right after coming from another site | stopped halfway | 6 of 6 complete |
| Brave, 15 to 900 px a second | not tried | 12 of 12 complete |
| Brave, about 4,400 px a second | not tried | 1 of 3 complete, 2 without the last 220 rows |
| Flicks in Brave past the end of what had loaded | said that everything was kept | 9 of 9 asked to scroll back |
| Extreme flicks in Preview | 1 of 3 put page 16 after page 2 | 5 of 5 asked to scroll back |

- The PDF pictures were compared with the pages themselves, in strips of 120 rows. At normal and high speed every strip with text on it was within 2 rows of its place, down and up, over as many as 16 pages in one flick. Two nearly empty pages lack up to 174 blank rows.
- The fastest scrolls in Brave end where cards are still fading in. Two views of the same card then differ in every pixel, so nothing connects. The bar asks to scroll back.
- Scrolling back after the request picked the page up again and went on.
- In a flick over more than 100,000 rows a second, Preview itself shows torn frames, with one page running into the next. A picture taken there can have them too.
- The drawn pages are 26 now. All engine tests take 10 seconds.

#### Fast scrolling in PDFKit

On the M3 Max and a 120 Hz display, a native PDFKit window showed [a 100-page paper](https://arxiv.org/abs/2611.21254) at 50% zoom and 2× backing scale. Each viewport held two pages. The reference combined 50 stationary captures without overlapping them. An exact result required all 612 × 79,200 pixels to match in RGB. Timings cover the 98 page heights of motion. They exclude startup, the final settling interval and PNG export.

- Profiling the original release engine across 1,553 frames found no queue drops. The worker took 1.16 ms per frame at the median and 1.92 ms at the 95th percentile. PDFKit took a median of 49.1 ms to draw page 21.
- In one 3.002 s run, the join kept 9,058 white pixels just above the seam. The next frame had the correct pixels 11.2 ms later. The matcher now anchors on painted content and can refresh a blank edge when the body stays still. All nine previously failing sequences matched the reference on replay.
- The fastest target with five exact live runs and no misses went from 4.25 s to 2.25 s. The updated engine matched all 18 runs at targets of 2.25 s or longer and four of five at 2.00 s. The fastest exact run took 2.003 s. One run each at 1.80, 1.75 and 1.50 s lost overlap. All four incomplete captures raised a warning.

#### Manual scrolling of long pages

20 December 2026 · M3 Max, 120 Hz display. A viewer drove the motion. We reopened each exported PNG and compared it with stationary captures at known offsets. Times exclude setup, settling at the bottom and saving.

| Workload | Result |
| --- | --- |
| 100 PDF pages in 2.25 s | Five exact PNGs in five runs |
| [Rust Book chapter](https://doc.rust-lang.org/book/ch04-01-what-is-ownership.html) in Chrome in 0.5 s | Five exact PNGs in five runs |
| Sticky header and 28 lazy-loaded charts in Chrome in 1 s | Five full PNGs with a one-level difference at 395 of 46,786,048 pixels each |

The local chart page delayed each image response by 90 ms. At 0.5 s Snipbara returned full height with an overlap warning in all three runs, but 23 charts had missing detail. Preloading the charts produced the same pixels as the one-second captures in all five repeats. Height alone cannot establish completeness.

### On-device tools and editor performance

These were Snipbara checks on an M3 Max running macOS 27.3. The inputs were generated locally.

| Check | Observation |
| --- | --- |
| Region OCR | The first accurate scan took 35.9 seconds. A sample of the worker showed it waiting for Apple's Neural Engine compiler. A later run of the same 700 × 187 region took 136 ms. These timings exclude selecting the area and writing the clipboard. Since 24 December 2026 the app has macOS prepare this after its first start, which takes 51 seconds in the background. In a copy that macOS had never seen, the first text then took 0.12 seconds instead of 34. |
| Recognition quality | Vision's fast mode changed phone punctuation and lost Turkish accents on a small text fixture. The accurate mode preserved those details. |
| Scrolling screenshot | On a 1,200 × 4,780 image, Find located all three expected occurrences. The line crossing a scan boundary appeared once. A warm scan took about 300 ms. |
| Privacy | The scan suggested the planted email, phone number and postal address. The exported PNG matched the rendered preview pixel for pixel. Re-scanning the edited crop excluded the covered text. Face detection still needs a positive example. |
| Recording search | An offscreen demo found the expected text in a kept section, sought to that frame and skipped the removed section. Simulated speech timestamps exercised both tracks across a cut. The unbundled app rejected speech before prompting. Real transcription and the global shortcut over another app remain unverified. |
| Editor CPU work | In a release build at 924 × 650 points and 2× scale, preparing a frame after a playhead step took 215 µs in a baseline run and 45–50 µs in two runs with the new tools and cached glyph advances. The harness skipped GPU submission and presentation. These figures measure CPU preparation only. |

### Reading text on Linux

Checked on 30 December 2026 with a release build in a virtual machine with 8 cores on an M3 Max, Tesseract 5.5 and English. Three pictures show a KDE desktop at 100%, three show pages at twice the size. The numbers are the words that Apple's Vision found in the same picture. Some of the rest are mistakes of Vision.

| Picture | Tesseract alone | Snipbara | Time |
| --- | --- | --- | --- |
| A shop and a page of text, 1920 × 1080 | 82% | 94% | 0.4 s |
| Settings and a text editor, 1920 × 1080 | 91% | 92% | 0.9 s |
| Code and a dark terminal, 1920 × 1080 | 53% | 90% | 1.0 s |
| A whole page, twice the size | | 98% | 0.7 s |
| Two parts of a page, twice the size | | 97% and 93% | 0.3 s |

### Recording with the bar on screen

23 December 2026 · Apple M3 Max, macOS 27.3 · signed release bundle · 2972 × 1688 pixels of a window that changes with every refresh, at 60 fps with the Mac's sound. The bar, the corners around the area and the capybara's light were visible and animating.

One 10.9-second recording lost 0 of 653 ticks, and no picture repeated the one before it. With the bar waiting on screen and nothing else going on, the app used 10 ms of CPU time in 15 seconds.

### Recording from the background

22 December 2026 · Apple M3 Max, macOS 27.3 · signed release bundles recording the 960 × 540 motion sample at 60 fps. Each lost tick repeats the previous picture. Lateness is the gap between a tick's deadline and the recorder waking up.

**Cause.** The recorder sleeps until each tick, and macOS relaxes the timers of an app with no visible window. App Nap then set in 38 to 60 seconds after hiding. A video encoder in the process holds the nap off, so a recording that starts awake stays awake. One that starts while the app is napped loses its first half second, until the encoder is running. The system log shows WindowServer releasing its `AppDrawing` assertion just before the app enables the nap, and the kernel's suppression flag matched the late wakes.

| Start recording while napped | Lost ticks | Latest wake |
| --- | --- | --- |
| Before, two tones | 30 of 317 | 197 ms |
| Before, silent | 35 of 319 | 196 ms |
| Raised thread priority alone | 27 of 316 | 198 ms |
| Activity assertion alone | 2 of 336 | 16 ms |
| Both, two tones | 0 of 326 | 4 ms |
| Both, silent | 0 of 333 | 4 ms |

The recorder now holds an activity assertion until the file is finished and raises the priority of its clock thread. Scrolling capture holds the assertion too because it runs no encoder. A 71-second hidden recording lost 0 of 4,285 ticks, with wakes at most 2.2 ms late. The nap returned after Stop.

**Under load.** With 14 busy processes and six recorders at once, the earlier build lost 5 of 2,272 ticks across visible and hidden runs with zero, one and two tracks. Its latest wake was 19.5 ms. The new build lost 0 of 2,274 with a latest wake of 5.1 ms. The number of tracks made no consistent difference.

**Screen capture.** A hidden recording of an animated test window kept all 444 ticks and decoded to 444 frames. That run was launched from a shell, where macOS kept the looser timers despite the raised priority. Measure timing in the packaged app.

An earlier hidden harness lost 63 of 121 ticks with wakes up to 164 ms late. It was not kept, so whether it was napping can't be confirmed. Its silent run lost none, while silent runs here were affected equally.

### From shortcut to file

22 December 2026 · M3 Max, macOS 27.3, two displays · Release build.

| Step | Time | Target |
| --- | --- | --- |
| New Capture to the overlay handed to the window server, first run and warm | 11.5 and 11.1 ms | 50 ms |
| The same command to the frozen picture on both displays, first run and warm | 178 and 133 ms | none |
| Stop to a finished file, takes of 5, 30 and 31 seconds | 151, 148 and 155 ms | 300 ms |

The first two rows are one run each in the app, started from the menu. They leave out the shortcut's own delivery and the display refresh. The last row used the synthetic source at 960 × 540 with two sound tracks and no window, with all three takes running at once. Between 5 and 31 seconds the length made no difference. [Longer takes](#long-takes) need a little more.

### Dragging on the timeline

22 December 2026 · M3 Max, 120 Hz display, release build. A test driver moved the playhead 120 times a second for 2.5 seconds over a 3.9-second sample clip. One run per size.

| Clip | Time between handled moves, median / p95 | Picture upload, median / max | Exact frames shown |
| --- | --- | --- | --- |
| 960 × 540 | 8.3 / 9.3 ms | 1.3 / 2.0 ms | 51 |
| 3840 × 2160 | 8.3 / 10.3 ms | 2.8 / 5.0 ms | 110 |
| 5120 × 2880 | 8.3 / 9.6 ms | 4.4 / 5.5 ms | 14 |

Handling a move took under 0.3 ms. Each run had one or more gaps of 22 to 29 ms. Cached thumbnails cover the wait for an exact frame. Decoding is the limit at 5K, where a backward seek opens a new reader. These times stop at presentation and exclude display latency.

### Following the playhead

22 December 2026 · M3 Max, macOS 27.3 · Release build · A synthetic 4-second clip at 60 fps with a keyframe every 20 frames. A driver without a window moved the playhead 120 times a second for 1.8 seconds and compared it with the newest picture the editor would accept. One run each, so small differences mean little.

| Movement at 5120 × 2880 | Within two frames, before | Now | Median distance, before | Now |
| --- | --- | --- | --- | --- |
| Backward at normal speed | 0% | 89% | 60 frames | 0 |
| Backward at double speed | 0% | 16% | 121 | 9 |
| Forward at double speed | 5% | 88% | 27 | 0 |
| Back and forth over one second | 25% | 92% | 13 | 0 |
| Sweeping over the whole clip | 15% | 9% | 76 | 15 |

At 3840 × 2160 the same five rows went from 0, 0, 25, 30 and 24% to 93, 45, 84, 89 and 19%.

Reaching one frame means decoding everything since its keyframe, which took 53 ms in the median and up to 125 ms. The old code discarded those pictures and insisted on the exact one. Now the decoder delivers them 1280 pixels wide, a cache of 192 MB keeps them and reading continues in the direction of the drag. A sweep faster than the decoder shows keyframes, so it lands within two frames less often but stays much closer overall. Releasing the pointer loads the exact frame at full size. In the app, a fast drag over the 5K clip showed eight keyframes with an arrow drawn on them and then the exact frame.

While hidden, a recording with both level meters used to draw 57 frames in three seconds. It now draws none.

### Playing fast parts

Pictures per second in the preview on the M3 Max, from 2.5 seconds of a moving 60 fps test pattern. The playhead always keeps the right time, so a slower decoder only shows fewer pictures.

| Speed | 2560 × 1440 | 5120 × 2880 |
|---|---:|---:|
| 1× | 60 | 60 |
| 2× | 60 | 60 |
| 4× | 60 | 11 |
| 8× | 45 | 12 |

At 5K the video decoder can't get through 240 pictures a second. Exports don't skip a picture they need. In a numbered test clip every frame of six exports, from ½× to 8× and mixed with cuts, was the expected one.

### Recording with the camera

23 December 2026 · M3 Max, macOS 27.3 · Release build · 12 bars moving on a 5120 × 2880 display, recorded at 60 fps for five seconds, with a synthetic face of 1280 × 720 at 30 fps as the camera. Two runs each. CPU is a share of one core and includes drawing that face.

| | Ticks without a new picture | CPU |
|---|---:|---:|
| No camera | 0 and 0 of 303 | 16 to 17% |
| Camera, hardware encoder | 19 of 303 and 21 of 304 | 39 to 40% |
| Camera, software encoder | 0 and 0 of 304 | 39 to 40% |

The missed pictures came in bursts every 0.8 seconds. Recordings now use the last row. In a take with a pause of 1.1 seconds, the shapes on both movies stayed within about 20 ms of each other. A process that was killed after a few seconds came back with 300 ticks of the screen and 281 of the camera, whose last picture then stays. No real camera has been tested yet.

Playing a 960 × 540 recording with its camera took 50% of a core, and 40% with the camera hidden.

### Waiting in the menu bar

25 December 2026 · M3 Max, macOS 27.3 · Release build · Two displays, 3456 × 2234 and 5120 × 2880.

Without a window or the bar, Snipbara used 0.03 seconds of processor time in 20 seconds and about one wakeup per second, with 85 MB of memory. Choosing an area and canceling once left 227 MB behind, because macOS keeps freed pictures for the next one. Now they go back after five seconds without a capture, and the frozen picture on the screen no longer needs a copy of its own. That takes 171 MB while someone chooses and 85 MB again afterwards. After a short recording with a card on the screen it was 102 MB. Colors of the frozen picture differed from the screen by at most 2 of 255 steps.

### Remembering the last minute

30 December 2026 · M3 Max, macOS 27.3 · Debug build of the app with the optimized engine · Two displays, 3456 × 2234 and 5120 × 2880, with nothing moving on them.

| | Every picture encoded | Longer pictures instead |
| --- | --- | --- |
| Processor time of Snipbara, in percent of one core | 14.7 | 3.5 |
| The same of the system's encoder | 4.7 | 0.4 |
| Written per second for the larger display | 1.3 MB | 0.2 MB |

At the usual bit rate and with three whole pictures per second it had been 4.6 MB for both displays. With the switch off, Snipbara used no measurable time. These are single runs of about ten seconds, and a screen where a lot moves costs more. A release build has not been measured.

A kept minute from the larger display was ready to paste within 0.8 seconds. Before its pictures were copied instead of encoded again, that took more than four.

### Saving after a trim

30 December 2026 · M3 Max, macOS 27.3, and Ubuntu in a virtual machine on it · Optimized engine without the app · Synthetic stripes like lines of text that scroll half of the time. The start is cut off in the middle of a group of pictures, and in the last column so is a part later on. One run each.

| Recording | Everything encoded again | Only the start cut off | Start and a middle part |
| --- | --- | --- | --- |
| Mac, 1600 × 1000, 60 seconds at 30 fps | 7.3 s | 0.14 s | 0.22 s |
| Mac, 1920 × 1080, 10 seconds at 60 fps | 2.8 s | 0.17 s | 0.28 s |
| Mac, 5120 × 2880, 5 seconds at 60 fps | 3.6 s | 0.56 s | 0.92 s |
| Linux, 1600 × 1000, 60 seconds at 30 fps | 22.1 s | 0.29 s | 0.42 s |
| Linux, 1920 × 1080, 10 seconds at 60 fps | 8.0 s | 0.37 s | 0.56 s |
| Linux, 2560 × 1440, 5 seconds at 60 fps | 5.4 s | 0.64 s | 0.99 s |

The first column also has a dark spot of one pixel, which makes the renderer draw every picture. ffmpeg decoded all files without an error, and they had the same number of pictures.

### Saving with drawings

31 December 2026 · M3 Max, macOS 27.3 · Optimized engine without the app · Synthetic lines of text that scroll all the time, with two sound tracks. One run each. "Drawing" covers a sixth of the recording, "short drawings" one second of every four.

| Recording | Before, any edit | Drawing | Short drawings | Crop |
| --- | --- | --- | --- | --- |
| 2282 × 2148, 20 seconds at 30 fps | 7.4 to 7.6 s | 1.0 s | 2.2 s | 3.9 s |
| 5120 × 2880, 4 seconds at 60 fps | 2.6 to 2.7 s | 0.7 s | 0.6 s | 2.6 s |

A recording of 51 seconds at 2282 × 2148 had drawings on 347 of its 1,534 pictures. The card said "Finishing" for 17 seconds. The same length and drawings now take 2.6 seconds, and the other 1,187 pictures decode to the same bytes as in the recording.

**Cause.** One drawing sent every picture through the encoder. With sound, AVFoundation also set that up for a live recording. A C program that only calls VideoToolbox showed the limit of the chip at 2282 × 2148:

| Encoder | Pictures per second |
| --- | --- |
| H.264 for a live recording | 80 |
| H.264 for a file, with or without the preset for speed | 142 to 145 |
| H.264, two or four at once | 137 to 157 |
| HEVC for a file | 157 to 160 |
| HEVC for a file, speed before quality | 255 to 263 |

So only pictures with something on them go through it, in the mode for files. H.264 describes both modes in the same way except for the number of pictures that a decoder keeps, and the larger number is right for both. Above 4096 × 2304 the recordings are HEVC, where the live mode is the faster one: a crop at 5120 × 2880 took 2.6 seconds with it and 4.5 without.

### Long takes

23 December 2026 · M3 Max, macOS 27.3 · Release build · The synthetic source at 960 × 540 and 60 fps, with two sound tracks and a synthetic camera. Three runs of four seconds and one of each other length.

| Length | Ticks without a new picture | Memory at the end | Stop to finished files |
|---|---:|---:|---:|
| 4 s | 0 of 244 | not measured | 223 to 227 ms |
| 3 min | 0 of 10,803 | 112 MB | 290 ms |
| 10 min | 0 of 36,004 | 115 MB | 469 ms |

The ten-minute take ran before the camera movie was finished alongside the main one, and builds were running at the same time, so its last value is too high for the current version. That change took a short take from a median of 261 to 224 ms. Picture, camera and both sound tracks were all 600.067 seconds long. Memory reached 114 MB within 75 seconds and then stayed there. None of this used a real screen or a real camera.

### Sync and recovery

- **Two clocks.** A 60 Hz synthetic run with 48,012 Hz and 47,988 Hz sources and 72 pauses kept 37,229 intervals over 10 minutes 20.48 seconds, including one held interval. Both WAVs had 29,783,200 sample frames. All 1,567 tone starts agreed to within 1 ms between inputs. For 1,562 detected flashes the nearest microphone onset differed by 16 ms at the median, 31.3 ms at p95 and 40 ms at worst. Mean offset went from 17.9 ms in the first 100 flashes to 16.3 ms in the last 100. This check preceded the queue change.
- **Native system sound.** A separate Mac window played a quiet 660 Hz test signal and displayed a matching cue. The test build replaced captured PCM with a one-bit marker per 20 ms packet before writing. All 16 visible starts matched markers across two pauses. Offsets ranged from −6.8 to +15.6 ms. Packet granularity and display timing limit the precision of this check.
- **Interrupted writes.** Exiting the recording process mid-take recovered 380 intervals with 6.333 seconds of video and audio, including a separate 5K HEVC run. An injected disk-full error on PCM writes left 100 recoverable intervals with matching 1.667-second tracks. Cancel and retry worked and a pre-existing destination survived. The disk itself was never filled.
- **Input faults.** Injected startup denial, disconnect, silence from a stalled microphone callback, reconnection across pause and persistent failure exercised the input supervisor. Video continued after an active input failed. These simulations leave physical microphone and output hot-plug checks open.

### Editing and saving

**Cutting pauses.** 30 December 2026 · M3 Max, macOS 27.3 · Release build, one run. Looking through 8.7 seconds of a 2420 × 1740 recording at 60 fps took 0.12 seconds with four readers. Opening a reader for the whole rest of the file each time took 1.2 seconds.

**Trimming the end.** With a 960 × 540 sample and both tones, five exports keeping 220–224 ticks took a median of 696 ms before the Mac compressed-copy path and 20.9 ms after. Each run used a fresh recording of about 4.15 seconds. Packet hashes, timestamps and durations matched the exact source prefix in all five outputs. On a 5K HEVC recording with a forced stall, two trims at picture boundaries took 37–39 ms. Trimming inside the hold used the slower renderer and ended both streams at precisely 100 ticks. These numbers compare two Snipbara builds.

The same cut list drove MP4 and WAV output. After trimming, merging overlapping cuts and cropping, both exported WAVs exactly matched the expected 128,800 kept stereo samples. A muted version contained no audio stream. The mask interiors stayed dark in all 161 frames of both movies and black in the PNG. A rapid Undo, Redo and Save initially reordered commands on macOS. After the fix, the saved PNG and all 208 decoded frames of a second app export contained the restored mask.

One 960 × 540 synthetic recording took 145 ms from starting an authorized session to the Started event. The preview event reached the caller 1.5 ms after Stop and the MP4 finished in 144 ms. These are engine events. Input to display, energy, sustained capture and crashes were not measured. First-use permissions, physical microphone capture, route changes and M1 performance remain unverified.
