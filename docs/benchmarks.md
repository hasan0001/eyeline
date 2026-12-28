# eyeline benchmarks

**All of this was measured before version 1.1, and nobody has measured it again.** Since then the program file has grown to about
45 MB, because two small models are in it. They need up to 80 MB of memory more while somebody talks to the eye.

All numbers from one machine: Apple M4 Mac mini, 10 cores, 24 GB, macOS 27.3,
one 1920x1080 display, measured 2026-12-21 while the machine was in
normal use (load average 2 to 5). CPU is percent of ONE core, so 1% here is 0.1% of
the whole machine. RSS and CPU are read from outside the process with `ps`
(`bench/bench.py`), not from the engine's own report. Rerun with
`python3 bench/bench.py --bin target/release/eyeline --soak-min 5`.

## Live video and the connector (2026-12-22)

One run on the same machine, release build, on a screen in normal use.
Memory is the footprint that Activity Monitor shows, read with `footprint`; CPU is
percent of one core.

| Scenario | Memory | CPU |
|---|---|---|
| Nobody watching, freshly started | 4 MB | 0% |
| 1 live video viewer (1920x1080, 19.8 pictures/s, 1.5 Mbit/s) | 27 MB, peak 31 | 3.3% |
| 3 live video viewers | 26 MB | 1.2% |
| 3 live video viewers and 1 picture viewer | 63 MB, peak 64 | 2.8% |
| After everybody left | 23 MB | 0% |
| An AI that looked and then watched through the connector | 32 MB | 1.6% |
| The connector itself, one for each AI app | 3.3 MB | 0% |

- The pictures a second follow the screen: a still screen sends almost none. CPU follows
  it too, which is why three viewers can cost less than one did a minute earlier.
- First picture through the connector, with the engine not running yet: 0.44 s.
- Program file at that time: 1.64 MB.

## Engine, end to end (bench/bench.py, 30 s per scenario)

Two runs, one per column pair. Run 1 was on a mostly still desktop; run 2 (after
the review fixes) on a busier one, so run 2 is the realistic number.

| Scenario | RSS run 1 | CPU run 1 | Frames run 1 | RSS run 2 | CPU run 2 | Frames run 2 |
|---|---|---|---|---|---|---|
| No client connected | 7.2 MB | 0.00% | | 7.3 MB | 0.00% | |
| HTTP, Claude preset, 1 fps, only on change | 68.1 MB | 1.09% | 14 | 68.5 MB | 2.01% | 30 |
| WebSocket, local preset, 2 fps | 61.0 MB | 0.89% | 9 | 69.2 MB | 3.23% | 40 |
| WebSocket, 1920 px, q 80, 10 fps | 69.1 MB | 1.28% | 12 | 69.5 MB | 3.64% | 48 |
| No client, after the clients left | 22.8 MB | 0.00% | | 23.2 MB | 0.00% | |
| Soak, WebSocket 2 fps (5 min, then 3 min) | 69.2 MB | 1.04% | 89 | 69.6 MB | 4.09% | 309 |

- RSS trend over the soaks: +0.17 and +0.52 MB per minute, inside the noise. No growth.
- Fresh encode latency (resize plus JPEG, cache miss): p50 3.6 ms, max 4.3 ms, 15 requests.
- Binary at that time: 1.24 MB, no runtime.

**What limits these numbers.** The frame columns show the screen's change rate
was the limiter: the 10 fps row got 12 and 48 frames in 30 s because the screen
did not change more often. CPU tracks changed frames: run 2's soak sent 1.7
changed frames a second at 4.1% of a core.

**Why a live frame costs more than the per-frame test below.** A profile of a
2 fps stream (macOS `sample`, symbolized build, 18 s) put about half the engine's
samples in image resizing, a quarter in JPEG, and the rest in xcap's BGRA to RGBA
copy, buffer zeroing and tile hashing. Live frames cost about 20 to 25 ms of CPU
each versus 5 to 6 ms in the test, for three reasons: the `local` preset resizes
a second time (1280 to 1024) at encode; the resizer was doing alpha premultiply
and divide passes on opaque pixels (now off, see below); and the engine runs at
low priority, so macOS likely schedules it on the slower efficiency cores
(inferred, not measured), which is what keeps it out of the way of heavy apps.

**Against the targets.** Idle under 50 MB: 7.3 MB. Normal under 200 MB: 70 MB.
CPU under 5% of a core: 1 to 4%. Near-zero idle CPU: 0.00%, because capture is
off with no client.

## Per-frame cost (worst case: every frame changed)

`cargo test --release pipeline_cost -- --ignored --nocapture` runs the whole
per-frame path 50 times on a real 1920x1080 screenshot, at normal priority.

| Step | Before | After `use_alpha(false)` |
|---|---|---|
| Downscale to 1280x720 plus tile hash | 2.62 / 2.67 / 2.67 ms | 1.96 / 1.99 / 1.98 ms |
| JPEG encode at 1280x720, quality 70 | 3.23 / 3.11 / 3.32 ms | 3.27 / 3.25 / 3.31 ms |
| Total per changed frame | 5.85 / 5.78 / 5.99 ms | 5.23 / 5.25 / 5.29 ms |

Medians of 50 iterations, three runs per side, run alternately. Skipping alpha
handling (screen pixels are opaque) cut the downscale by 25% and the frame by
about 10%, with no overlap between the two sides.

A screen that changes on every frame (a video playing) costs a few ms of CPU per
frame times fps. Above `--cpu-budget` (5% of a core by default) the governor
lowers the frame rate; under a synthetic load with a 2% budget it stepped 10 to
7 to 4.9 to 2.4 to 0.5 fps and returned when the load stopped. The JPEG encoder
is now the larger cost; it is pure Rust with no SIMD path on Apple Silicon.

## Capture method (throwaway probe, before the engine was written)

| Method | 2 fps | 10 fps |
|---|---|---|
| Event-driven stream (xcap VideoRecorder, ScreenCaptureKit) | 0.36 / 0.38% | 1.47% |
| Polling screenshots (xcap capture_image) | 0.76 / 0.76% | 3.16% |

Two runs each at 2 fps, one at 10 fps, 15 s each, CPU of the capturing process
only. The macOS compositor's own cost was too noisy to compare on a machine in
use. The event-driven stream won and is what eyeline uses.

## The floating bar

From the end of a sentence's text to the first words of the answer, with a 1280x800 picture of the screen attached,
effort low, through the login of each AI's own program. Medians.

| | First words | Answers measured |
|---|---|---|
| Claude Code, Sonnet 5.6 (used) | 0.84 to 0.98 s | 4 rounds |
| Codex, gpt-6.1-terra (used) | 1.7 s, 1.0 to 1.9 s | 10 |
| Codex, gpt-6-luna | 0.9 s, 0.9 to 1.3 s | 10, some of them with other steps than asked for |

Clicks from that picture alone, without calling `look`, in a drawn mail window: a toolbar button, a list row, an 18 pixel
close button, and a text field plus typing. Both hit all four with one call of `act` each. From the request until it had
clicked and said so: Claude 2.5 to 3.1 s, Codex 4.3 to 6.7 s. The clicks were recorded and not carried out, so moving a
real mouse comes on top.

The same window and tools in a normal Claude Code session (Opus 5.5 with other plugins installed, one run each):

| Task | Normal session, first words / done | Bar with Claude, first words / done |
|---|---|---|
| What does Tom want? | 6.0 / 9.0 s | 0.9 / 1.1 s |
| Click on Archive | 8.1 / 10.7 s | 0.9 / 2.7 s |
| Open the mail from Omar | 6.1 / 9.0 s | 0.9 / 2.5 s |
| Close the window with the little x | 7.5 / 10.4 s | 1.1 / 2.7 s |

Spoken instead of typed, the voice begins 2.2 to 2.9 s after the last word (6 questions, synthetic speech): about 1 s to be
sure that the sentence is over, 1 s until Claude's first words, and the rest until its first sentence is whole.

## Where the remaining memory goes, and the next optimization

Most of the 60 to 69 MB while streaming is frame buffers: the capture layer
delivers native 1920x1080 RGBA (8.3 MB each, a pool of two) before eyeline
downscales to 1280. Asking ScreenCaptureKit for the working size directly would
remove the native buffers, xcap's BGRA to RGBA copy and the downscale step. xcap
only offers native or logical size, so that needs a small macOS-specific capture
path. Expected saving: about 15 to 20 MB and 2 to 3 ms per frame. Not done yet.
A faster JPEG path (libjpeg-turbo, or Apple's hardware JPEG encoder through
ImageIO) is the other lever; libjpeg-turbo needs CMake and a C compiler to build,
which works against easy installs.

## Not measured

Windows and Linux on real computers, Retina and multi-monitor setups, and real mouse and keyboard input.
