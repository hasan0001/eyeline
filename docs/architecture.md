# eyeline architecture

eyeline is a small local service. It captures the desktop, keeps only the newest
frame, and hands that frame to any AI client in the format the client asks for.
It can also click and type for the AI. On macOS it does so in the background where an app
allows it, so the owner keeps their pointer and the app in front. Where only the real mouse
will do, it waits until the owner's hands are still.

## Facts that set the design

Sources: `docs/research.md` (provider and OS research) and `docs/benchmarks.md`
(measurements on one Mac).

- Eyeline connects to no AI service. It is a local
  streaming engine, and an AI comes to it: over HTTP, WebSocket, shared memory or the
  MCP connector.
- Claude, Ollama, llama.cpp and LM Studio take images per request, not video. Programs
  and models that read video want a stream. So there are two outputs: JPEG frames on
  demand, and one H.264 stream that every viewer shares. Each runs only while used.
- The video comes from the hardware encoder (ScreenCaptureKit into VideoToolbox), so it
  costs little memory and CPU. Windows has it too, Linux not yet.
- Token cost depends on how many frames you send and their pixel size, not on
  bytes. Sending fewer frames (only on change) and smaller frames is the whole
  cost lever.
- Claude computer use rejects oversized screenshots, so the engine resizes every
  frame and maps click coordinates from frame space back to the screen.
- An event-driven capture stream costs about half the CPU of polling
  screenshots (0.37% vs 0.76% of a core at 2 fps on an M4). The expensive part is
  resize plus JPEG: about 19 ms of CPU per 1080p frame. So encoding is lazy.
- xcap 0.10 gives an event-driven recorder on macOS and Windows (ScreenCaptureKit,
  Windows.Graphics.Capture or DXGI) with no Swift or C
  toolchain. It does not expose dirty rects, so eyeline computes its own tile
  diff, which costs well under 1 ms per frame.

## Two shapes considered

| | A. Push pipeline | B. Latest-frame slot, pull on demand (chosen) |
|---|---|---|
| Flow | capture, diff, encode every frame, broadcast to every subscriber | capture, diff, store raw frame in one slot; each consumer encodes at its own size and rate |
| Work with no client | full pipeline runs | capture is stopped, zero work |
| Slow consumer | queue grows or frames drop per queue | never queues; it always gets the newest frame |
| Different sizes per client | one encode per client per frame | one encode per frame a client actually takes, cached |
| State owners | capture owns frames, each queue owns copies | the slot owns the only frame |

B wins: each piece of state has one owner (the slot), there is one way to get a
frame (wait for a newer one), and callers know only their own wants.

## Core types

```rust
// hub.rs: the one place frames live
pub struct Frame {
    pub seq: u64,              // increases by 1 per published frame
    pub captured: Instant,
    pub width: u32,            // working size, after the engine downscale
    pub height: u32,
    pub rgba: Vec<u8>,         // tightly packed RGBA
    pub tiles: Box<[u64]>,     // hash per tile (TILE_COLS x TILE_ROWS), for per-consumer change
    pub screen: ScreenGeom,    // where this frame sits on the screen, for click mapping
}
pub struct ScreenGeom { pub x: i32, pub y: i32, pub width: u32, pub height: u32 } // in input-API units
pub struct Change { pub ratio: f32, pub bbox: Option<[u32; 4]> } // vs the frame a consumer last took

pub struct Hub { /* Mutex<Option<Arc<Frame>>> + Condvar, demand table, counters */ }
impl Hub {
    pub fn publish(&self, frame: Frame);
    pub fn wait_after(&self, seq: u64, timeout: Duration) -> Option<Arc<Frame>>;
    pub fn join(&self, fps: f32) -> Demand;   // drop = leave; capture runs while any Demand lives
}
impl Frame { pub fn change_since(&self, older: Option<&Frame>) -> Change; }

// encode.rs: lazy, cached, per request
pub struct View { pub max_w: u32, pub max_h: u32, pub quality: u8, pub max_bytes: Option<usize> }
pub struct Encoded { pub jpeg: Arc<Vec<u8>>, pub width: u32, pub height: u32 }
pub fn encode(frame: &Frame, view: &View) -> Encoded; // cache keyed by (seq, view)

// input.rs (cargo feature "input"; on by the owner's switch, or --allow-input for one run)
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action { Move{x,y}, Click{x,y,button,count}, Drag{from,to,button}, Scroll{x,y,dx,dy},
              Type{text}, Key{key}, Wait{ms}, OpenApp{front}, Open{path,front} }
pub struct Step { app, modifiers, mode, what: Do }       // the same in points of the desktop, with a Place
pub struct Outcome { by: Background | Mouse, result: Done | Sent }

// quiet.rs: the same steps without the real mouse and keyboard
impl Quiet { pub fn act(&mut self, step: &Step, aimed: Option<&App>, stops: &mut dyn Stops) -> Result<Done, No>; }
pub enum No { NeedsFront(String), Refused(ActError) }    // NeedsFront: nothing was sent, so the real mouse may do it
```

## The two ways to act

`input/worker.rs` is the only thread that acts, one request at a time. For each step it asks `quiet.rs` first, and only
when that says `NeedsFront`, which means that nothing was sent, it takes the real mouse. Once anything was sent, no other
way is tried: an app that answers with an error or not in time may have done it all the same.

What `quiet.rs` tries, in this order (macOS; `quiet/windows.rs` and `quiet/linux.rs` hold what the other two offer):

| | Native apps | Chrome and its relatives, Electron | Safari | Apps that draw their own controls |
|---|---|---|---|---|
| click | at a place on something larger than a control, such as a board or a map in a page: a click sent to that spot, or the real mouse; else the control's own press, a row's selection, the focus of a field; else the real mouse | the same, else a click sent to that window (from version 157 on) | the control's own press | real mouse |
| right click | sent to that window | the menu of the control there | the same | real mouse |
| type | text put where the cursor of the field is | the value of a plain field; an editor gets real key codes sent to the app | the same | real mouse and keyboard |
| shortcut | the menu item that has it, found by its key | the same | the same | the same |
| scroll | its scroll bar, or a wheel event sent to that window where the bar cannot be moved | the next part of the page is asked to come into view | a wheel event sent to that window | real mouse |

- `quiet/ax.rs` wraps Accessibility, `quiet/mac.rs` finds windows and sends events, `quiet/menu.rs` finds menu items,
  `quiet/elements.rs` lists controls and remembers them by number, `quiet/trees.rs` wakes the pages of Chromium apps
  when one is asked about and lets them sleep after a minute, `quiet/areas.rs` finds what "scroll down" means.
- Only public calls of macOS are used. A click that is sent to a window is made by `NSEvent`, which keeps the number of
  the window and the place in it.
- `apps.rs` knows who is in front and brings apps forward. Some apps come forward by themselves when one of their
  controls is used; the worker then puts the owner's app back in front, unless the owner pressed something meanwhile.
- `hand.rs` holds the newest news of eyeline's own hand for the bar, which draws it.
- Every rule is tested on a fake desktop (`input/fake.rs`, `quiet/fake.rs`). What only a real one can show is in
  `scripts/live/check.py`, which works in windows of its own.

## Steps that go wrong

The AI plans a row of steps from one picture, and the window may be another one before the last of them. The engine sees to
it by looks alone, whichever AI it is and whatever kind of app.

- `scene.rs` makes a fingerprint of a picture: for each square of 8 points how much stands out there from what is around it
  (letters, lines), and how much of that is red. Surfaces do not count, so a marked row or a chosen cell looks the same. It
  takes about 1.5 ms and 70 KB. Two of them are compared in blocks of 5 by 5 squares, with the contrast evened out.
- `input/guard.rs` remembers one for each window that an AI got a picture of, six for each AI, and watches the steps of a
  request in the worker: `before` a step the window has to look as it is known, with what the AI's own steps have changed,
  and `after` it the change has to be where it belongs. Before it stops anything because the window looks different, it
  waits until that has come to rest.
- `input/pause.rs` ends a `wait` as soon as the window is ready, by the same looks.
- On macOS the window that was looked at last is kept for 2 s (`sck.rs`), because asking for all windows takes longer than
  the picture.
- The limits were set on drawn boards, forms, tables and pages in a light and a dark theme, each in a picture of the window
  and of the whole screen. The rules are tested on a board that the fake desktop draws (`input/guard/tests.rs`).

## What flashes

An AI sees single pictures, seconds apart, so what lights up and goes again in between never reaches it. `changes.rs` writes it down while
somebody watches, and only then.

- The capture thread hands it each picture as it comes, 30 a second and past the limit of the governor. It looks at the colour of each
  square of 8 points and keeps when that changed, in small numbers and never the picture.
- `changes/told.rs` puts squares that turned together into places, leaves out what moves all the time, and says the rest in few words.
  `changes/watching.rs` is one request that watches: from before its first step, so that nothing is missed between the press and the look.
- `changes/news.rs` tells a step what has just appeared in an area, so that the step can press it without the AI (`click` with `area`).
- All of it is forgotten when nobody watches any more.

## Orders without the AI

Each turn of an AI takes seconds, so the eye first asks the engine what a sentence means (`POST /order`).

- `orders/builtin.rs` reads the orders that everybody gives in much the same words, part by part from left to right. Each
  part has to fit to its last word. What is left over goes to the AI, and a word that takes back, asks or points at the
  screen makes the whole sentence one for the AI. `orders/sites.rs` has the pages with a name, `orders/words.rs` the words.
- A page is opened by its address and not typed, because a browser completes what is typed ("face" and Return open
  facebook.com). Where something has to be typed there, `quiet.rs` takes back what the browser has added.
- `orders/early.rs` presses in the first short pause what they call by its name, if it only opens or shows something. The ear hears the
  whole sentence once more at its end, so the eye asks about the name again then.
- What they do not know goes to the AI in that same pause, also an order of several steps whose first one takes an AI. Nothing of it is
  said or done before the sentence is over, but for one thing: when they have been silent for 0.6 s (1 s where the words could go on), what
  only opens or shows something is done at once (`app/mind/src/early.rs`). Then the AI is at work, and
  what they say next is told to it. Nothing is done so for words that speak of sending, deleting or typing. A click counts only on a control
  that the AI was told of with this order, by its whole name and kind, since the connector presses "Delete album" for "album".
- Every AI writes its steps as lines of its answer, such as `> click 211` (`app/mind/src/lines.rs`), and does not call `act` for them. A
  call is only heard of when all of it is written, and the AI is asked once more after it. A line is done as soon as the next one
  shows that it is not the last (`app/mind/src/hands.rs`), by a connector of the eye's own, so the engine looks after these steps as
  after all others. The last step goes out together with `done`, so that they are told only what was seen to work. When something
  goes wrong, the rest is dropped and the AI hears it. For a script, a grid or a place in a picture it still has `act`. The idea
  is from BUA Dive (MIT, github.com/AliSharjeell/BUADive); none of its code is in here.
- `app/mind/src/skills.rs` keeps a job that the AI has carried out as a skill, also one that types, sends or has many steps, which the
  routines below leave to the AI. It is made of what the AI did (`past.rs`), by the names of the controls and with blanks for what was
  typed. It is never done without the AI: an order that is much alike gets the steps along as a note under it. `POST /order/wrong` with
  `all` deletes them too.
- `orders/record.rs` keeps what the eye's AI does for a sentence, `orders/routines.rs` makes a routine of it. A typed text
  becomes a blank or ends the routine, so nothing that somebody wrote gets onto the disk.
- `orders/tests.rs` has a long list of sentences that sound like orders and must do nothing.

## Threads

1. **Capture thread.** Sleeps while no `Demand` exists. When one appears it starts
   the xcap recorder at the highest fps any consumer asked for, capped by the
   governor. Each frame: drop it if it came sooner than the effective interval,
   downscale to the working size (inside a `--max-edge` square, so the long edge is capped in either orientation),
   hash tiles, and publish only if a tile changed.
   When the last consumer leaves it stops the recorder and frees its buffers.
2. **Server.** One listener on 127.0.0.1; one thread per connection (clients are
   few). HTTP and WebSocket share the port.
3. **Governor.** Once a second it reads the process CPU time. Over budget (default
   5% of one core), it lowers the effective fps; well under, it raises it back
   toward what consumers asked for.

4. **Input.** The worker above. It starts when the owner first lets AIs act.
5. **Main.** On macOS it takes the events that the system sends to every app, because an app
   that does not counts as not responding. It sleeps until one comes.

The process runs at lowered scheduling priority, so heavy apps such as After
Effects, Resolve, Blender or a game win every contest for the CPU.

## API

- `GET /health`, `GET /stats` (RSS, CPU, fps, frames published and dropped, encodes, cache hits).
- `GET /presets`: provider presets (size, quality, fps, byte cap, token formula).
- `GET /frame?after=SEQ&wait_ms=..&min_change=..&preset=..&max_w=..&q=..`: long-polls
  for a newer frame that changed at least `min_change` since `after`, returns
  JPEG with `X-Seq`, `X-Width`, `X-Height`, `X-Change`, `X-Screen` headers.
- `GET /stream` (WebSocket): the client sends `{"op":"config",...}`; the server
  pushes a JSON frame header then the binary JPEG, only on change, at the
  client's fps. The client sends `{"op":"act",...}` on the same socket.
- `GET /frame?app=NAME`: a picture of one window alone, also a covered one. `unseen=1`: not for an AI.
- `GET /elements`: what can be pressed in a window, with a number for each.
- `POST /act`: one action or a list, each in the background or with the real mouse. The answer says which, and with `look`
  that the steps were stopped because the window went another way. With `watch` it says what flashed or changed after them.
- `GET /changes?seconds=N`: the same without a step. `POST /changes/end`: the user begins to speak, so nobody watches on for the eye.
- `POST /halt`: "stop", said by the user. Nothing more is done until they say something new.
- `GET /hand`: where eyeline's own hand is and what it does, for the bar.
- `GET /done`: what the bar's AI used last, by role and label, so that the bar can learn it and knows which app that was in.
- `GET /` and `/control/*`: the owner's window. Pause, resume, quit, and the switch for the mouse and keyboard
  need the control key, which no AI client is given.
- `GET /live`: the shared H.264 stream (macOS and Windows).
- The macOS app only starts the engine as a separate process, opens the window and ends, because macOS does not
  start an app again while it runs. Before it uses the control key, it asks `GET /hello?nonce=` for a hash that
  only the holder of the same key can make.
- `--shm NAME` (Unix): the newest working frame, raw RGBA, in POSIX shared memory
  behind a seqlock header, for local models in the same machine. No encode. The segment is sized for
  `--max-edge` x `--max-edge` at startup and never resized.

## Out of scope for the first core

A GPU downscale path for still frames, live video on Linux,
multi-monitor selection beyond an index flag. Out for good: calling an AI service from
the engine.
