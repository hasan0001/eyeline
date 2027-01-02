# eyeline API

One port, plain HTTP/1.1 and WebSocket. Defaults: `127.0.0.1:7878`.

Flags: `--port`, `--bind`, `--monitor`, `--max-edge` (1280, the longest side of a working frame), `--cpu-budget` (5.0, percent of one core),
`--token`, `--allow-input`, `--shm NAME`, `--window`, `--bar`, `--background`, and the three live video options below.

`eyeline --bar` opens Eyeline's floating bar, a Mac app of its own inside Eyeline.app, or brings the open one to the
front, and ends. It exits 1 and says why when the bar is not there. `EYELINE_BAR` names another place for the bar.

## Rules for every request

- Send `Authorization: Bearer TOKEN` with every request. A WebSocket may use `?token=TOKEN` instead. The token is
  in `~/.eyeline/token` (Windows: `%USERPROFILE%\.eyeline\token`), 64 hex characters that eyeline makes at its
  first start and keeps. The directory is mode 0700 and the file 0600 on Unix; if others could have read it,
  eyeline makes a new one. `--token T` uses T instead and leaves the file alone. eyeline prints the file's path on
  stderr, never the token.
- Requests that carry an `Origin` header are refused (403), so a web page cannot drive the service.
- Send `X-Eyeline-Client: <name>` so the owner sees who is watching. Without it, eyeline shows the
  `User-Agent`, then "unknown". Names are cut to 40 characters.
- The one page allowed is eyeline's own, at `GET /`. It may use `/control/*` and `/live`, and needs the control
  key: new at each start, in `~/.eyeline/control-PORT`, readable only by the owner. An AI client should never read it.
- A second start on the same port leaves the first one running and exits 0. If another program holds the port,
  it exits 1.
- At most 64 clients are served at once; the next one gets 503. The owner's window always gets through.

## Reading frames

`GET /health`, `GET /presets`, `GET /stats` return JSON. `/stats` has `version` (of the engine that runs), `rss_mb`, `cpu_pct`,
`capture_fps_effective`, `capture_running`, `capture_error`, `frames_captured`, `frames_dropped_interval`,
`frames_unchanged`, `frames_published`, `encodes`, `encode_cache_hits`, `clients`, plus
`input`, `cpu_budget_pct`, `demanded_fps`, `governor_limit_fps`. `capture_error` is `null` while capture
works; when capture fails to start or stops (for example, macOS Screen Recording permission is missing) it holds
the reason until the next capture session starts successfully.

On macOS no picture shows the windows of Eyeline's floating bar (bundle id `dev.eyeline.bar`), neither the still
pictures nor the live video, also when the bar opens while the screen is being captured.

`GET /frame` returns a JPEG. Parameters: `preset`, `max_w`, `max_h`, `q`, `max_bytes`, `fps`,
`after` (seq), `wait_ms` (default 0), `min_change` (0 to 1). Values override the preset.

| Header | Meaning |
|---|---|
| `X-Seq` | frame number, grows by 1 per published frame, begins again at 1 when eyeline starts |
| `X-Width`, `X-Height` | size of the JPEG sent |
| `X-Change` | fraction of the screen that changed since `after` (1 without `after`) |
| `X-Screen` | `x,y,w,h` of the monitor in input units |

With `after=N`, the call waits up to `wait_ms` for a frame newer than N that changed at least
`min_change`; 204 means it timed out. An N above the newest number is from before a restart of eyeline: the call then
answers as if everything had changed. With no frame yet (capture was stopped), the call waits for the
first one, up to `wait_ms` or 3 s. Capture keeps running for 2 s after each call.

`GET /frame?app=NAME` is a picture of that app's window alone, also while other windows cover it. `NAME` is the
app's name or bundle id. The same sizes and presets count; `after` does not go with it (400). The answer has
`X-Window`, the number of the window, in place of `X-Seq`, and `X-Screen` is where the window lies. To act on a place in
it, send that number as `window`, with `w` and `h`. An app without a window that can be shown, such as a minimised one,
gets 409. It took about 0.1 s for each picture.

eyeline remembers roughly how the windows looked in the pictures that a client got, told apart by `X-Eyeline-Session`, and
stops steps that would go wrong because a window looks different by now (see "Steps that go wrong"). Ask with `unseen=1`
for a picture that your AI does not get.

`GET /stream` is a WebSocket. Send `{"op":"config","preset":"local","fps":2,"min_change":0.01}`
(same names as above); the server answers `{"type":"config",...}` and sends the newest frame again in the new
size. The same names work in the URL (`/stream?preset=local&fps=2`) to skip the default-size first frame. It then sends, per frame, a text
message `{"type":"frame","seq","width","height","change","bytes","screen":[x,y,w,h]}` followed by a binary
JPEG. `change` is measured against the last frame this client was sent. A client that sets
`min_change` above 1 receives no frames but keeps capture running, which keeps `--shm` fresh.

While the owner has paused eyeline, no screen is captured. `/frame` answers `423` with
`{"error": "eyeline is paused by its owner"}`, and a request that is already waiting ends the same way. The
answer comes at once, so wait a second or more before trying again. `/stream` clients get `{"type":"paused"}`
when a pause starts and `{"type":"resumed"}` when it ends.

`settings.json` in `~/.eyeline` holds what the owner chose: `paused`, and `allow_input` for the mouse and keyboard. Keys
eyeline does not know are ignored. eyeline reads the file when it starts, and takes a change made by hand at once, with
one exception: `allow_input` from `false` to `true` is ignored until the next start. Only the button in the owner's
window switches it on in a running engine. This does not hold back an AI that can run commands or change files as the
owner: it can change the file before the next start, start an engine with `--allow-input`, or read the control key and
press the button itself. Against that, only the permissions of the AI's own program help.

## Live video (macOS and Windows)

`GET /live` is the screen as H.264 High in Annex B form, from one hardware encoder that all viewers share.

- As plain HTTP, the body is the bare video. It ends when the owner pauses. To watch it with ffplay:

  ```bash
  ffplay -headers "Authorization: Bearer $(cat ~/.eyeline/token)" -f h264 http://127.0.0.1:7878/live
  ```

- As a WebSocket, each binary message is one picture: a 20-byte big-endian header, then the video data. The
  header is flags u32 (bit 0 set: decoding can start here), time in microseconds u64, width u32, height u32. A
  text message `{"type":"waiting","reason":"..."}` says why no picture comes. Send the text `key` to get a
  picture that decoding can start from. A still screen repeats its picture every 500 ms.

A viewer that falls behind skips to the newest picture that decoding can start from. `--live-fps`, `--live-edge` and
`--live-mbps` set the most pictures a second (30), the longest side (1920) and the bit rate in megabits (6).

## What can be pressed

`GET /elements` lists what a person could click or type into and can see in a window. With `app=NAME` it is that app's
window, also a covered one, else the app in front. `only=tabs` lists its tabs alone, which is quicker in a browser with
many. It does not need the owner's leave to act, and answers 423 while eyeline is paused.

```json
{"app": "Mail", "window": "Inbox", "picture": {"w": 1200, "h": 800, "window": 812},
 "elements": [{"id": 17, "role": "button", "label": "Archive", "value": null,
               "x": 554, "y": 85, "w": 80, "h": 26, "enabled": true, "focused": false}]}
```

- `x` and `y` are the middle of the control, in pixels of the picture that `/frame` gives with the same parameters
  (`preset`, `max_w`, `max_h`, `app`). `picture` is the size of that picture.
- At most 250, in reading order. A `value` is cut at 80 characters, and that of a password field is never told.
- For a tab, `focused` says that it is the one shown.
- The rows of a table on a page are listed as a whole, and besides them what can be filled in there: fields, menus and boxes.
- `page` is `true` for what belongs to the page in a browser, and is left out for the browser's own controls.
- `texts=1` adds `texts`, all the words that stand in the window, line by line.
- `opened=1` is for a page that has only just opened: a browser shows it before it names what is in it, so the list is
  waited for up to 1 s.
- With `app` and `says=WORDS`, the answer is only `{"says": true}` or `false`: whether these words stand anywhere in that
  window, also where nothing can be clicked.
- An `id` stays good until the control is gone. After that it is refused with 409, never guessed.

Browsers and apps built with Electron tell what a page holds only after they are asked to, which costs them processor
time. eyeline asks only the app that a request is about, and tells it to stop after a minute without another request.
The first list of such an app can take a few seconds, the next ones do not.

## Acting (403 until the owner allows it in the window, or with `--allow-input`)

`POST /act` takes one action or an array. Over the WebSocket: `{"op":"act","id":1,"actions":[...]}`,
answered by `{"type":"ack","id":1,"ok":true,"did":[...]}` or `ok:false` with `error`.

| Action | Fields |
|---|---|
| `click` | a place, `button` (left, right, middle), `count` (1 to 3) |
| `type` | `text`, and a place if it should go somewhere certain: at `x` and `y` it clicks there first |
| `key` | `key`, a letter or a name such as `enter`, `tab`, `escape`, `left`; `playpause` is the media key |
| `scroll` | `dx`, `dy` (steps, positive down or right; one is 40 points on macOS, else a notch of the wheel), and a place |
| `drag` | `from: [x,y]`, `to: [x,y]`, `button` |
| `move` | `x`, `y` |
| `open_app` | `app`: starts it, or gives it a window, behind the ones that are there |
| `open` | `path`, or `name` for what it is called: shows a folder or opens a document, with `app` in that app. Or `url`, the whole address of a page (`https` or `http`): it opens in a new tab of `app` or of the default browser |
| `wait` | `ms`, the longest time (the waits in one request add up to at most 10000, else 400) |

A place is one of these:

- `element`, an `id` from `/elements`. The surest, because nothing can have moved.
- `name`, what the control says, and `role` if several say the same, such as `{"type":"click","name":"Inbox","role":"tab"}`.
- `x`, `y`, pixels in the image that the client holds. `seq` is the frame it looked at (default the newest), or `window`
  the window of a picture taken with `app`. `w`, `h` are the size of that image (default the frame's working size; a
  client that was sent a smaller JPEG passes its `X-Width` and `X-Height`).

With `name` and without `element`, `within` (seconds, at most 20 for all of a request) lets a control still come. It has to be called
exactly so, and is used as soon as it is there and not greyed out. Other clients go on meanwhile.

A `click` with `area: [x, y, w, h]`, a part of the image, presses whatever newly appears there, one after the other: `times` is how many at
most (1 to 60, without it 1) and `within` how long for all of them (at most 30 s, without it 10). It ends sooner when nothing new comes,
when something large opens, at the owner's hands or first word, and before anything that sends, buys or deletes. The answer tells in `says`
how many there were, and why it has ended. Its `result` is `done` when there were as many as `times`, and else `sent`.

`open` with a `name` looks for what is called exactly so, then for the same words with other signs between them, then for
names that contain them. What is hidden, thrown away or put away by programs does not count. If several fit equally well,
nothing is opened (409), and the answer names their paths. On macOS the index of Spotlight is asked, elsewhere the folders of
the user are gone through for at most 3 s.

`type` into a closed box of choices, such as a menu in a form, takes the choice that is called so, without opening the box.
A line break after it and a Return are left out there, because in a browser they would send the form as it is. If the box
does not go to that choice, the answer says what it holds (409).

A `wait` ends early, as soon as the window is ready. It goes by the window that is meant at that moment, so one that opens
during the wait counts.

- The window has to have changed since the step before the wait, and then to have rested for 0.25 s, or in a browser after a
  click or Return for 0.6 s with something on the page. In a browser a change in its bar alone does not count.
- After `open_app` nothing has to change: a window that has something in it and rests is ready. One that opens only now has to
  rest for 0.6 s, and after `open` the window that was there already for 1 s, because the file may open in another one.
- After a `type` only what changes outside the line of the text counts. It has to rest for 0.6 s, and as long as the window
  shows clearly less than before the text was typed, such as a list that is being searched, the wait goes on.
- A part that goes on moving where it is, such as a film, an advertisement or a spinner, holds nobody up once the wait has
  taken 1 s, if the rest of the window is calm and has something in it. There may be two of them, and they may cover 70 % of
  the window. In the bar of a browser it means that the page still loads.

If none of this comes about, it takes its whole time, and so does the `wait` of a task in the background.

A `scroll` without a place moves what a person would mean: the area under the owner's pointer if that is over the window,
else the one with the keyboard, else the largest that has more to show, and in a browser the page. A `click` without a
place goes to the middle of the window.

Every action may also add:

- `app`, a name or bundle id. The action then goes to that app or nowhere, also when its window is covered.
- `modifiers` (ctrl, shift, alt, meta), held during a mouse action or a `key`.
- `mode`: `background` never uses the real mouse and keyboard and answers 409 with the reason when only they would do;
  `mouse` uses nothing else.
- `front` on `open_app` and `open`: bring it to the front, for a user who asked to see it.

### In the background, or with the real mouse

On macOS eyeline first tries to do each action straight in its app: through the control itself, through the menu item
that has the shortcut, or as an event for that window alone. The owner's pointer does not move, the app in front stays
in front, and the owner can go on working in another app. What an app offers no way for goes with the real mouse and
keyboard: most drags, places in apps that draw their own controls, such as a canvas or a timeline, and hovering. eyeline
waits until the owner's hands are still, brings the app forward, does it, and puts the pointer and the owner's app back.
On Windows and on Linux with X11 it does so for buttons, lists and text fields; the rest goes with the real mouse and keyboard.
On Wayland only what `/elements` lists can be used.

The answer says for every action how it went:

```json
{"ok": true, "did": [{"by": "background", "result": "done"}, {"by": "mouse", "result": "sent"}]}
```

`done` was seen to have happened. `sent` was delivered, and nothing proves yet what came of it, so look. An error has
`did` too, for the actions before the one that failed. eyeline never repeats an action that may have happened, and
neither should a client: look first. When nothing has changed after `sent`, the app may have ignored a click while it was
in the background, which it does not tell; then do it with `"mode": "mouse"`.

### Steps that go wrong

Before a step at `x` and `y`, the window has to look as in the last picture that the client got, near the places where the
steps go. After each step of a row, which is more than one step with an entry or a place among them, eyeline looks whether
it worked. When something is wrong, the rest is left out:

```json
{"ok": false, "look": true, "did": [{"by": "background", "result": "sent"}],
 "error": "STOPPED after step 1 of 9: something red appeared, which usually means that this was wrong. ..."}
```

The status is 409. `look` says that nothing more should be done before the client has got a new picture; the next steps are
then judged by that one. The reasons:

- before a step: the window looks different, because something opened, loaded or moved. Nothing of that step was done.
- after a step: nothing appeared where a text was typed; red letters or a red frame appeared; or the window changed far
  beyond the step, such as a message. A list that opens right at a field is no reason until the next step at a place.

What does not count: colours of chosen cells and rows, a frame around a field, a clock, short notes at the edge, the wave
under a misspelt word, red surfaces such as buttons and the letters that one turns into, rows that light up (the same letters on another ground, also where the lines of a table vanish), an animation that ends within 1.5 s, and what a button by its name, a
shortcut or Return opens. What changes again and again by itself, such as a chat, stops the steps once and not again. In
apps that draw their own canvas, such as After Effects, red is no reason. Where the system gives no picture of a window,
its steps go on unwatched.

The first entry of a row is watched for 0.45 s, and the others for as long as the app took for its last word on the first.
Beside `actions` a client may give:

- `check`: `false` leaves all of this out.
- `tells`: `true` for whoever tells the user at once that it is done. The last step is watched for up to 0.8 s, whatever it opens
  is right, and its `result` is `done` only if something was seen to come of that very step. If others went before it, the window
  first comes to rest, for 0.8 s at most, so that what they bring about does not count for it.
- `claims`: `true` beside `tells` if the user is told something that cannot be taken back or that they rely on: it is deleted,
  sent, bought or saved. The same goes without it for a last step on a button that is called "Send", "Delete" or the like. Then
  `result` is `done` only if the thing itself was seen to go from its place: what was chosen before, or the text from its field.
  Where nobody knows what was chosen, the button has to go, and the page to hold fewer words than before. A menu or a question
  that only closes, a button with another name and another page are no proof.
- `loads`: `true` for whoever looks at the window right after the steps. When the last one is a click on a link, the answer comes only
  when the page that it opens is there, 2.5 s later at the latest. Else a picture shows a page that is still loading.
- `before` and `more`, for a script that sends its steps in parts: how many went before these, from which the steps are
  counted, and whether more may come, so that the last one is watched too.

### What changes, in words

A flash, a message that goes again or the order in which things light up is over before anybody can look. So beside `actions` a client
may give `watch`, 1 to 20 seconds. The screen is watched from before the first step until that long after the last one, and the answer has
`changes` as well:

```json
{"ok": true, "did": [{"by": "background", "result": "done"}],
 "changes": {"says": "Watched for 3.0 s.\n1.0 s: A at 412, 300 turned white for 0.3 s", "looks": 90,
             "list": [{"at": 1.0, "for": 0.3, "place": "A", "x": 412, "y": 300, "w": 110, "h": 110, "from": "blue", "to": "white", "yours": false}],
             "picture": {"w": 1254, "h": 784, "window": 812}}}
```

- `says` is all of it in few words, for an AI. `list` has at most 30 changes, the largest ones. `looks` is how many pictures were looked at.
- Times are seconds after the last step. A place keeps its letter. `x` and `y` are its middle, in pixels of the picture that `/frame` gives
  with the same parameters (`preset`, `max_w`, `max_h`, `app`), which go into the address of `/act`. With `app` only that window counts.
- `for` is missing when the place did not go back to how it was. `yours` marks what a click, a drag or a scroll of the client itself has
  changed.
- What moves all the time, such as a film, a clock or the owner's pointer, is left out.
- When the screen gives no picture or another window lies over this one, the steps are done all the same, and `says` tells that nobody
  could watch.

`GET /changes?seconds=N` watches in the same way without a step and answers with what stands in `changes`, or with 503 when the screen gives
no picture. Over the WebSocket, `act` takes `watch` and `app` as well.

`POST /changes/end`, without a body, is for an eye whose owner begins to speak: what its conversation watches ends at once with what was
seen until then and `"early": true`, also what begins within the next second. Tasks in the background and other clients watch on.

### Who gives way

- While the owner works in another app, nothing in the background stops for them.
- In another window of the same app only what leaves their keyboard and menus alone is done beside them, such as pressing
  a button or filling a field. The rest waits as for the real mouse.
- In the very window that is meant, and for the real mouse and keyboard, eyeline waits until the owner's hands have been
  still for 0.7 s, looks at the place again and goes on by itself. `/stats` then says `"input":"human"`, and WebSocket
  clients get `{"type":"takeover","by":"human"}`. After 10 s of waiting in one request the answer is 409, and the next
  request may start as soon as the hands are still.
- An owner who takes the mouse (more than 4 px) or presses something while an action with the real mouse is half done
  ends it with 409. The error says how much of a text was typed. On Windows and Linux only a move of the mouse counts.
- Pause, the switch in the owner's window, a client that hangs up or closes its sending side, and the end of eyeline
  stop everything at once, checked before every action and every piece of a text, and during a `wait`. No client can lift
  any of this.

### Where keys go

Keys and text reach the app that they name, else the one that the same client last clicked, opened or named. A client is
told from the others by its `X-Eyeline-Session` header, any text of its own; the connector sends one. All clients without
it count as one. Once another client has acted, choose the app again. Nothing is typed while a password field has the
keyboard, and never into one.

Eyeline's own floating bar is for the owner alone: `open_app`, typing and keys for it get 409, and so does a mouse
action on a place that it covers. No picture shows the bar, so the error says what is there and what to do instead.

Actions run one request at a time. A second request of the same client while its first is still running gets 409 with
`busy` in the error; send it again once the first has answered. A request of another client waits up to 20 s for its turn.

### Several tasks at once

A client that does several things at the same time says with `{"actions":[...],"task":{...}}` which of them acts, over
HTTP and over the WebSocket:

```json
{"actions": [{"type": "click", "app": "Notes", "name": "New"}],
 "task": {"id": "a1", "name": "Write the list", "running": ["a1", "b2"]}}
```

- Without `task`, or with an empty `id`, it is the conversation with the user. Everything else is a task in the background.
- An app belongs to whoever acts in it first: to a task until its `id` is missing in `running`, or without `running` for 90 s
  after its last action there, and to the conversation for 8 s. Until then the others get 409, and the error says who has it.
  Clients without a session, and the bar with what the user has just said, are never refused.
- A task in the background never gets the real mouse or keyboard and brings nothing forward. Its `wait`s, and up to 25 s of
  waiting for an owner who is at work in the same window, keep nobody else from acting.

### Stop

`POST /halt` is the user's "stop". What is going on ends after the key or the click that is just on its way, held keys and
buttons are let go, and whatever waits is refused. Nothing is put back, neither the pointer nor the app in front. The rest
gets 409 with "The user said stop. Do nothing more until they say something new.", and `tell_me_when` ends with the same
words.

An eye and its AI, which are the sessions `bar` and `eye-...`, get the same answer to everything new until the stop is taken
back. Other programs may go on with their next action, because nobody there could take it back.

- `POST /halt` with `{"off": true}` takes it back, once the user has said something new. Wait for its answer before you send
  the next action. What was going on when the stop came is not resumed.
- `{"task": "a1"}` stops only the task of the eye with this `id`, and `{"task": ""}` only the conversation with it, while
  tasks and watches in the background go on. Each stays stopped until it is named with `"off": true`.
- `GET /halt?task=&after=&wait_ms=` answers `{"halted": false, "count": 3}`. With `after`, the `count` of an earlier answer,
  it waits up to `wait_ms` for the next stop of that task or of everything. The connector of an eye asks with `new=1` when it
  starts, so that a stop that came before does not hold it.

Taking a stop back allows nothing else: the owner's switch, the pause and the rules for passwords stay as they are.

### Orders that need no AI

`POST /order` says what a sentence asks for, if there is no doubt. It does nothing yet, and takes at most about 0.3 s:

```json
{"text": "Search YouTube for hedgehogs and play the first one", "front": "Safari", "is_over": true}
{"id": 7, "steps": [{"type": "open", "url": "https://www.youtube.com/results?search_query=hedgehogs", "front": true}],
 "doing": "Searching YouTube for hedgehogs", "done": "searched YouTube for \"hedgehogs\"", "rest": "play the first one"}
```

`front` is the app in front at that moment, and `is_over` says that nothing more will be said. `steps` go to `/act` as they
are. `rest` are the words that they do not deal with, always the end of `text`, for an AI. `{}` means that an AI has to hear
the sentence, and `{"more": true}`, only while it is not over, that the next words may make an order of it. A `hint` can stand
beside any of these: one line for the AI, such as the files that could be meant.

An eye that can press things sends `"presses": true`. Then an order of several steps is carried out one by one: "open Slack, go to
the design channel and open the files tab". With `"again": true` in the answer, ask for `rest` as soon as the steps are done, and
not an AI, since then the screen is another one. A step that they take back ("open Slack, no wait, open Notes") is left out.

With `"flows": true` they are still speaking, and `text` holds only the words that will not change any more. The first step comes
as soon as two words of the next one have been said, so that Slack opens while they say the rest. Until then, and for what is
typed, asked, deleted, sent or taken back, the answer is `{"more": true}`.

In a pause, where `is_over` is `false`, the answer can already press something that only opens or shows, if nothing else on the screen can
be meant. Then `rest` is its name and `again` is `true`: ask for it once more when the sentence is over, since the ear may have heard
another word by then. If nothing is left to do, `done` is `nothing more` and the only step a `wait` of 1 ms.

Known are, in English:

- a page by its address or by the name of one of about 100 well-known sites, also "in Safari", and "in Firefox, ..." before all of
  it, and two of them in one sentence: "open YouTube and Gmail"
- a search of the web, of YouTube, Google Maps, Wikipedia, Amazon, GitHub, Gmail and others. "Search for ..." alone only where
  the browser in front has an empty new tab, or after an order that opens one
- a folder or file, if exactly one is called so. Without the word "folder" or "file" not by one word of everyday life. The usual
  folders of the person and the trash
- going back to an app that runs, and quitting one of those that ask before anything is lost
- about 60 shortcuts, each only in apps where it is known to mean that: tabs, windows, reload, bookmarks, zoom, save, print, paste,
  bold, something new in the app in front, the views of the Finder and of the calendar, the next slide, "find ... on this page"
- the key that plays and pauses, when they say what goes on: "pause the music"

Questions, words that point at the screen or the talk ("this", "it", "the last one"), and sentences that take something back
or say when are left to the AI.

#### Learnt from the AI

From an `/order` that was answered with `{}` on, eyeline keeps in memory what the eye's AI does for it, at most 40 steps. Then
the eye says how it went:

- `POST /order/learn` `{"text": "...", "reply": "Done."}`: it was carried out, and nobody has objected. `{"learnt": true}` if a
  routine was made of it. `text` has to be the one that `/order` was asked last.
- `POST /order/wrong` `{}`: what was used or learnt in the last 60 s was not what they wanted, and is forgotten. With
  `{"all": true}` everything is.

The next `/order` with the same words, or with others in their blanks, answers with the steps. What only opens something is
used once it was right one time, everything else after two. If the AI had more to say or to do at the end, `rest` is the
whole sentence. The routines lie in `~/.eyeline/routines.json`, for the owner alone and at most 300, and there is no file while
there are none. A typed text is never in it: where it stood in the sentence there is a blank, and a routine ends before a
text that was not said, except for a plain web address. It also ends before a click on something without a short name that
stays, before anything that sends, buys, deletes or agrees, before passwords, scrolling, dragging and the real mouse.

A sentence that is only much like a routine is answered with `{}` and a `hint` that shows the AI what worked before.

### Eyeline's hand

`GET /hand` answers at once with what eyeline's own hand does, `GET /hand?after=N` once there is news since `seq` N or
after 20 s:

```json
{"seq": 41, "x": 812.0, "y": 340.5, "doing": "click", "app": "Mail", "by": "background"}
```

`x`, `y` are points of the whole desktop, from the top left of the main display. `doing` is `click`, `type`, `scroll`,
`drag`, `key`, `open` or `still`. The news comes right before the action, which does not wait for anybody to draw it.

`GET /done?within=N` says what the eye's own AI did in the last N milliseconds, the oldest first, so that the eye can do it by
itself when the owner says the same again, and knows which app the AI has worked in last when another one is in front. It is kept in
memory only, at most 64 actions:

```json
{"done": [{"doing": "click", "app": "Mail", "role": "button", "label": "Archive", "worked": true},
          {"doing": "key", "app": "Mail", "key": "k", "modifiers": ["meta"], "worked": true}]}
```

`role` and `label` are those of `/elements`, and are missing for a click on a mere place and for a password field. The text of a
`type` is never told, nor what a task in the background or any other client did.

## Shared memory (unix)

`--shm NAME` keeps the newest working frame in POSIX shared memory `/NAME`. The header is 64 bytes,
little endian: magic `EYLN`; version u32 (1); seqlock counter u64 at offset 8 (odd while writing);
width, height, stride, format u32 at 16, 20, 24, 28 (format 1 is RGBA8); frame seq u64 at 32; pixels
from offset 64. Width and height are 0 while nothing is captured. Copy the pixels, then read the counter again and keep the copy only if it was even and
unchanged. The segment is sized once at startup for `--max-edge` x `--max-edge` pixels and never resized or recreated, so
a reader that opened it keeps seeing new frames. The segment is only refreshed while some client keeps capture running.

## The connector

`eyeline mcp` speaks MCP on stdin and stdout. Its tools are `look`, `elements`, `wait_for_change`, `watch` and `act`, and where
the bar is installed `open_bar`, with an optional `mind`, `claude` or `codex`. The bar gets it as `--mind claude`.

After a page was opened, `act` also names what can be filled in there, in a text that begins with `To fill in there`, if the page has a field and
names it within 1.5 s.

When the engine stops a row of steps, `act` answers with the new picture of that window and one text that begins with
`STOPPED`, not with an error. A script ends there, and what it printed is told too. The same goes for a step that is refused and that nobody
can put right without a look, such as a control that is gone or greyed out. Everything else that goes wrong has `isError`. Go by that and not
by the first words, since only some of it begins with `Not done`.

The steps that a stop has left are kept for 3 minutes, and the answer ends by saying how many. `{"rest": true}` does them, after the
`actions` beside it if there are any, with the `done` and the `watch` of the act that they are from. They go through the same checks as any
others. The rest ends before a step that may send, buy or delete something, as far as its words tell: also before a click on an `element`
whose name nobody has told the connector, before a shortcut that does more than choose, copy, save or open, and before a click at a place
that comes after all that is typed. Nothing is kept when the window had changed before the first step, because the steps were written for
what was there before. The rest is refused when the window has another size since. A script that was stopped on its way has none, but
the steps at its end are kept like any others. A few steps of another act in between change nothing in it. But it is gone after a script,
after a step that opens something, after as many steps as were left, and when nobody knows how far it came. If nothing is left, the `actions`
beside it are done alone, and the answer says so.

A step of `act` may fill many cells of a board, a table or a form of even cells: `{"type": "type", "grid": [left, top, right, bottom],
"rows": ["..6", "3.."]}`, with the outer edges in pixels of the picture. Each cell has a letter, or a longer text between two `|` or in a
list of its own. A point leaves it as it is. It counts as one step for each cell that is filled, in reading order. Rows that can be meant
in two ways, such as with a blank for a cell, are refused before anything is done. A script does the same with
`type([left, top, right, bottom], rows)`. It may think for 15 s between two steps.

| Variable | Meaning |
|---|---|
| `EYELINE_URL`, `EYELINE_TOKEN` | another engine and its token |
| `EYELINE_APP`, `EYELINE_BAR` | another place for the engine and for the bar |
| `EYELINE_SEES=1` | the program that runs the connector shows the AI the screen itself, as `GET /frame?preset=claude` gives it. `act` then takes pixels in a picture of that size without a `look` before it |
| `EYELINE_TELLS=1` | that program tells the user at once what `act` has done. `act` then takes `done`, the words for it. If all steps went well, and the last one was seen to work or changed the window, a text part of the answer begins with `They have just been told: ` and these words as a JSON string, for the program to say |
| `EYELINE_READS=1` | that program gives the AI pictures as files, and to open one is another step. `look` and `act` then also tell the words in the window, and a refused step tells them and what can be pressed there instead of the picture. Of apps that keep passwords neither is told, only that they do, and by that `eyeline-mind shows-picture` leaves their pictures where they are. When the AI was told the words of that window less than 3 minutes ago, and no other's since, it gets only what is new in them and what has gone, unless it asks with `look` |
| `EYELINE_REST=FILE` | where that program writes down an act that it has held back because the user began to speak: `{"args": <its arguments>, "at": <seconds since 1970>}`. `act` with `"rest": true` then does that one if it is newer than what a stop has left, and removes the file. Without arguments, `{"args": {}, "at": ...}`, that act was given up, and what an older stop has left is not done either. A script is run anew, up to a step that may send, buy or delete something |
| `EYELINE_WAITS=1` | that program lets a tool go on in the background and tells the AI what came of it. The AI then gets `tell_me_when` too, which watches an app or a file for up to 25 minutes, and `act` takes the `task` of `POST /act` from the program |
| `EYELINE_WAITS=FOLDER` | for an AI whose program cannot do that. `tell_me_when` answers at once and writes what is wanted into this folder, as a JSON file. The program watches the folder, runs a connector of its own with `EYELINE_WAITS=1` and tells the AI what that one says |

`act` also takes two arguments that stand in no list, because they are not for an AI but for the program that runs the connector: `before`, how
many steps of the same answer went before these, and `more: true` when others follow at once. Then it answers without a picture and without
waiting for the window to come to rest. With `done` or `watch`, `more` changes nothing.
