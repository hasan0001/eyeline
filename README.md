# Eyeline

Your AI can write an email, but it cannot see the window you are stuck in. Eyeline shows it your screen and, if you allow it,
lets it click and type there. It works with the AI program you already have: Claude Code, Codex, or Google's Antigravity CLI.

![Four states of the floating eye: it hears an order, searches the web, answers aloud, and asks before it runs a command](docs/eye.png)

There are two parts, and you can use the first without the second:

- **The engine**, one Rust program of about 45 MB. Any AI app that speaks MCP can look at your screen through it, press buttons,
  fill in forms and open files. On a Mac it does that in the background, in a covered window too, while you go on working in
  another one. Other programs can use the same over a local address.
- **The eye**, a small thing that floats on your screen. You talk to it, it sees what you see, does what you say and answers
  aloud. "Open the folder Invoices" needs no AI at all and happens
  at once.

Eyeline itself has no account, no API key, no telemetry and no server.

## Read this first

You are giving an AI eyes and, perhaps, hands. So this is what you should know before you start it:

- **What leaves your computer.** The engine sends nothing anywhere. But the AI that you connect gets pictures of your screen and
  the text of your windows, covered ones too, and its maker's servers see them. The eye sends what it hears to the one AI that you
  chose, unless it can do it alone. With your words go the names of the buttons in front and in the app that it used last, its
  notes about you, the date, and where your home folder is, which mostly has your name in it. ChatGPT also gets your time zone.
  With a model that runs on your computer, all of this stays there.
- **Which AI gets pictures.** Only the one that you chose. A picture of the screen goes along when your words seem to need one,
  and many steps that the AI takes in an app bring it a new one. It can also look by itself at any time. AIs other than Claude and
  ChatGPT also get one with questions and longer jobs. Your AI app may keep the pictures in its own history. For the eye, Claude
  Code and Codex are told not to, and Eyeline deletes its own talks with Antigravity when they are over. What Antigravity gets,
  Google also uses to improve its products, and people there may look at it, until you switch that off in Antigravity's settings
  ([its terms](https://antigravity.google/terms)).
- **The microphone is on** as soon as you have chosen an AI for the eye, and again at every start, also if you had switched it off.
  Click the eye to switch it off. Your voice is turned into text on your computer, but that text can go to the AI, also when somebody
  else said it.
- **It learns your voice.** The downloads work out from your first orders, six at least, whose voice it is. The eye says so once,
  afterwards, and then listens only to you. It keeps numbers that describe your voice, and no sound. From then on **Only my voice**
  stands in the menu. Switch it off, and the eye listens to everybody again, but the numbers stay. To delete them, quit the eye and
  delete `my-voice.json` and `my-voice-live.json` ([where they are](#what-it-keeps)). After that it can learn a voice anew.
- **It may begin before you have finished.** When you pause in the middle of an order, something may already open or show. A plain
  button that you have named, or a shortcut such as Save, can go out then too. What types, sends, buys or deletes waits until you
  have finished.
- **The camera is off** until you choose "Click with my eyes" in the menu of the eye, and off again after every start. You choose
  which camera, as in Zoom: a webcam or the one of OBS, for example. While it is on, its light is on, if it has one. The pictures
  are looked at on your computer and forgotten at once: none is saved, and none goes to the AI. The AI is only told which button
  or place your eyes rest on, when you say something like "this". What is kept, in `~/.eyeline/eyes.json`, is a few dozen numbers
  for each camera.
- **Anybody in the room can give it orders**, as long as it does not know your voice, and later it can still take somebody else
  for you. Once you have allowed clicking, a visitor or a film could make it click, type or send something.
- **Clicking and typing are off** until you allow them, in Eyeline's window or, on Windows and Linux, when the eye asks. No tool that
  an AI gets from Eyeline can allow them. An AI that can run commands on your computer could still find a way around that.
- **Once they are on, nothing asks before a click.** The AI can then press Send, delete something in the Finder or open a web
  address, and an address can carry text from your screen away. It is told to do only what you ordered, and that is all that holds it.
- **The Allow button** of the eye is for commands and changed files only, and it is a courtesy, not a wall: Codex runs commands that
  only read without asking, and another program of your own may ask nothing at all. Antigravity asks because of a rule that Eyeline
  puts into the folder where it works. Should it do something without asking all the same, Eyeline stops it, but only after that
  one thing. **Work without asking** ends all questions, and stays on after a restart.
- **Text on the screen can fool an AI.** Eyeline tells it that only you give orders, but no such rule is safe against
  everything. Do not leave it alone with things you cannot undo.
- It does not type into fields that the system marks as password fields. Card numbers and codes are only forbidden in what the AI
  is told.

This is a young project, tested by one person. You will find mistakes. Please report them.

## What works where

| | macOS | Windows | Linux |
|---|---|---|---|
| State | in use on one Mac (M4, macOS 27.3) | the engine and the installer are tested on one real PC (Windows 11), the whole eye has hardly been used there | builds, tried in a virtual machine with X11, never on a real PC |
| The AI sees the screen or one window | yes | yes | yes on X11; on Wayland only the whole screen |
| Uses apps in the background | most apps | buttons, lists and text fields; the rest with your real mouse, when your hands are still | the same on X11; on Wayland only what an app lists |
| Live video for programs (H.264) | yes | yes | no |
| The floating eye | yes, macOS 26 and later | yes | yes |
| Clicking with your eyes, by a common webcam | new, see below | new, see below | new, see below; not on Wayland |
| Plugin for Claude Code and Codex | yes | not yet, connect it by hand | not yet, connect it by hand |

If you try it on Windows or Linux, I would like to hear how it goes, whatever comes out.

### How quick it is

Opening apps, files, folders and sites, tabs, scrolling, saving and printing need no AI, and happen at once. Many orders that press one
thing on the screen need none either: "open the mail from Anna", "skip the ad", and often also "make the letters fat" for Bold. And
orders of several steps are carried out one after the other: "open Slack, go to the design channel and write see you at ten". Slack
opens while you are still saying the rest. For
these Eyeline has rules and two tiny models of its own. They are 34 MB, lie in the engine, need less than 80 MB of memory while you talk and
mostly less than a twentieth of a second on a Mac with an M4, and send nothing anywhere. They only press when they are sure:

| What was said | Done without an AI | Wrong presses |
|---|---|---|
| 135 plain orders and 75 other sentences | 124 | 0 |
| 120 loosely worded orders and 90 other sentences | 43 | 4 |

It had never seen these sentences. Claude wrote them for 30 invented screens, and nobody read them before the test.

By itself it presses nothing that sends, buys, deletes or agrees to something, with two exceptions. When you say "send it" or "click
Send" and nothing after it, a text is written and there is only one Send button, it presses that, also after "type I am late and
send it". And it presses a button called Reply, Done, Finish, Apply, Continue, Proceed, Cancel or Close when you say just "click"
and that name. Everything else of this kind, questions and whatever it is not sure of go to the AI that you have chosen, and there
you wait for its servers. Mostly the AI begins to think in your first pause, unless Eyeline [saves
usage](#how-much-of-your-plan-it-uses).

This is how long ten everyday orders took, from the end of the sentence until the order was done and you had been told, in the
middle. It was measured before version 1.1, on one afternoon in December 2026. How far you are from those servers changes it:

| The AI | Seconds |
|---|---|
| Claude Haiku 5.5 | 1.6 |
| Claude Sonnet 5.6 | 2.2 |
| Gemini Helium, through Antigravity | 3.9 |
| GPT-6.1 Terra | 7.8 |

With Google, expect to wait longer than this table says. At the end of December 2026 a single step took it about 4.5 seconds in
the middle and 2.5 at least, and many orders take more than one step.

### How much of your plan it uses

Whatever needs the AI counts against the plan that you pay for, and a large model can use up a small plan within the hour. So with
Claude Pro, ChatGPT Plus and everything below, Eyeline takes the small model of your AI by itself, and with a larger plan from 75
% of a limit on. With Google the small model is the standard anyway. There, saving means that nothing is sent before you have
finished speaking. In the menu of the eye, under **Usage**, you can change that to **Always save usage** or **Never save usage**.

There you also see how full your week and your five hours are, as far as your AI tells it. With Google AI Pro you see about how
much of a week Eyeline alone has used, today and in seven days. When that is more than 10 %, it says so, once in seven days, and
goes on. After 40 steps for one order the AI is stopped, and the eye asks whether it shall go on.

This is what a practice day of 80 spoken sentences took, in four practice apps, with 43 orders that a program checks afterwards.
It was measured before version 1.1:

| | The small model | The large model |
|---|---|---|
| ChatGPT | 1.4 credits, 41 and 42 of 43 right (GPT-6 Luna) | about 10 credits (GPT-6.1 Terra, worked out from OpenAI's prices) |
| Claude | 7 cents, 40 to 42 of 43 right (Haiku 5.5) | about a dollar, 43 of 43 right (Sonnet 5.6, one day) |
| Google | 4 to 5 % of the five hours of Google AI Pro, 43 of 43 right (Gemini Helium, two days) | 10 % of them, 43 of 43 right (Gemini 4 Neon, one day) |

With ChatGPT and Claude the small one costs 7 to 13 times less, and now and then it misses a step. With Google it costs half and
is twice as quick, so there it is the standard, and you can choose the large one in the menu. For ChatGPT Plus, [OpenAI
says](https://learn.chatgpt.com/docs/pricing) that five hours allow 35 to 285 messages with GPT-6.1 Terra, and 350 to 3,000 with
GPT-6 Luna (as of December 2026). Anthropic gives no such numbers for Claude Pro. Google's numbers are what its own program said
before and after. Half an hour of steady talk takes about 2 to 3 % of a week of Google AI Pro. That is reckoned from Google's
price list and not measured. Your own day will differ: pictures of the screen and long jobs cost the most.

While it saves, it also does this:

- It waits until your sentence is over before the AI gets it.
- When nobody has given it an order for a minute, what does not sound like one goes to the AI with the remark that it was perhaps said
  to somebody else. If a film is on, or friends are there, it listens more and more strictly, and at last only when you say "Eyeline".
  The next order opens everything again.
- When it leaves out something that you did mean, the eye shows "Say “Eyeline” first". Or just say it once more.
- "Thank you" and "okay" cost nothing.

With every plan, many everyday orders need no AI at all: opening apps, files, folders and sites, searching the web, tabs,
scrolling, saving, printing and other shortcuts of the app in front, and pressing what you name on the screen.

### Clicking with your eyes

Windows has "Eye control", but it asks for a special eye-tracking device. Eyeline does it with an ordinary webcam. Right-click the
eye, choose **Click with my eyes**, and look at 17 dots for about 40 seconds with your head still. After that, look at a button until
it is marked and close both eyes for about half a second. Or look at it and say "click this".

Do not expect too much of it. A webcam finds the place you look at within 2 to 4 cm at best, so when several buttons are that near
to each other, or when one could do harm, Eyeline shows them large first and you choose with a second long blink. It is new. In
its first try it was too rough, and what has been made better since then has only been tried with simulated eyes. Light on your
face from the front helps, and glasses that reflect the screen do not.

### Saving how you work

After a job, say "save what we did", or give it a name: "save this as weekly report". The AI in the eye writes down the steps, the
apps, the names of the buttons and what you chose, in one file of plain text in `~/.eyeline/memory/`. Another day you say "do my
weekly report", or "the same again, this time for orders five and six", and it carries that out and asks only for what has to be new.
"What have you saved?" tells you the names. You can read, change and delete the files yourself. It also makes such notes by itself
after longer jobs. It is told never to note passwords, codes, card numbers and what private messages say.

It also learns jobs by itself, and no AI is asked for that. When a job in your apps went well, its steps are kept as a **skill**, one
short file of plain text in `~/.eyeline/memory/skills/`. Order the same again, or something much alike ("tell Sam that lunch is at
one" after "tell Kim that the meeting starts at ten"), and the AI gets these steps along, so it need not look for the app and its
buttons first. What was typed is not in the file, only a blank where it stood. But what you said stands there without these words, and so
do the names of the buttons that were pressed, such as somebody's name in a list. When you say "no, that was wrong", the skill is
dropped again. You can change the files, delete them, or choose **Forget what you have learnt** in the menu. Jobs of a single step, with
a password field, with a place that has no name or with a script of the AI's do not become one.

These skills are newer than the downloads of Eyeline 1.1. Until the next version you get them only when you build Eyeline yourself.

Both ways were tried in practice apps: the saved jobs with Claude, the skills with Claude, ChatGPT and Google's Antigravity, each time
from a new conversation. Real apps change, so watch it the first time.

## Download

| For | File | What to do |
|---|---|---|
| Windows 10 and 11 (64-bit) | [Eyeline-Setup.exe](https://github.com/hasan0001/eyeline/releases/latest/download/Eyeline-Setup.exe) | Open it. Windows says that it protected your PC: **More info**, then **Run anyway**. |
| Mac with an Apple chip, macOS 26 or later | [Eyeline.dmg](https://github.com/hasan0001/eyeline/releases/latest/download/Eyeline.dmg) | Drag Eyeline to Applications and open it. macOS refuses the first time: System Settings, Privacy & Security, **Open Anyway**. |
| Ubuntu, Debian, Mint | [Eyeline-x86_64.deb](https://github.com/hasan0001/eyeline/releases/latest/download/Eyeline-x86_64.deb), [for ARM](https://github.com/hasan0001/eyeline/releases/latest/download/Eyeline-aarch64.deb) | Open it. An X11 session is better than Wayland. |
| Other Linux | [Eyeline-x86_64.tar.gz](https://github.com/hasan0001/eyeline/releases/latest/download/Eyeline-x86_64.tar.gz) | Unpack it, and open **Open Eyeline**. |

Each has about 650 to 750 MB, because the models that hear and speak are inside, so that your voice stays on your computer. You
also need an AI program such as Claude Code or Codex: Eyeline asks at its first start which one to use.

The warnings come because these files are not signed: a certificate costs money every year. `SHA256SUMS` beside them tells whether
a file arrived as it was made. If you would rather not trust a file from the internet, build it yourself, as follows.

### A screen of its own for your AI

This one is for programmers. The [package](https://github.com/hasan0001/eyeline/pkgs/container/eyeline) is a container with a small
Linux desktop that nobody sees, and the engine on it. Your AI looks at that screen, opens Firefox or an editor there, clicks and
types, and nothing of it touches your own screen. For Claude Code, with Docker running:

```bash
claude mcp add screen -- docker run -i --rm --shm-size=1g ghcr.io/hasan0001/eyeline
```

Everything in it is gone when the session ends. It can reach the internet, like any container.

## Build it on a Mac

You need the Xcode command line tools, with Swift
6.2 for the eye, [Rust](https://rustup.rs) 1.94 or later, and Python 3.9 or later.

```bash
git clone https://github.com/hasan0001/eyeline.git
cd eyeline
scripts/plugin.sh      # builds everything into dist/
scripts/install.sh     # puts it into Claude Code and Codex, and an Eyeline icon into Applications
```

If the last lines say that the eye "was left out", Swift is missing or too old. The rest works without it. `scripts/install.sh`
replaces an app called `/Applications/Eyeline.app`, if there is one.

Then start a session and say "look at my screen", or open Eyeline from your Applications. macOS asks for these permissions:

- **Screen Recording**, so that it can see.
- **Accessibility**, so that it can click and type. On newer systems this is under Privacy & Security > System & App
  Protection Override, and since macOS 27.3 you choose there which apps Eyeline may use.
- **Microphone**, for the eye only.

To let AIs click and type, right-click the eye, open Eyeline's window and press **Let AIs use them**. The window also opens by itself
when an AI wants to click for the first time.

Without a certificate of your own the program is signed anew at every build, and macOS then forgets these permissions. If you
build often, make a self-signed code signing certificate in Keychain Access and name it:

```bash
EYELINE_SIGN_IDENTITY="My certificate" scripts/plugin.sh
```

From then on `scripts/install.sh` leaves the installed version as it is when the new one is not signed with the same certificate.

### In another AI app

Any app that supports MCP can use the engine. Give it the program as the command and `mcp` as the argument:

```bash
dist/eyeline/Eyeline.app/Contents/MacOS/eyeline mcp     # macOS
target/release/eyeline mcp                              # Windows and Linux, after cargo build --release
```

### Better ears and a better voice

The eye works at once with the speech recognition and the voice of macOS. macOS may download its own speech model for that. These
free models are better, above all with an accent. They are not in this repository, and you need the program `hf` from Hugging Face:

```bash
hf download FluidInference/parakeet-ultra-coreml --local-dir ears && scripts/ear.sh ears          # 600 MB
hf download gradium/phonon-31m-en --local-dir voice-model
hf download gradium/phonon-voices --local-dir voices && scripts/voice.sh voice-model voices
```

A third model learns whose voice it is, so that the eye listens only to you. The downloads contain it. `scripts/voice-check.py`
says which file it needs and turns it into the right form, for the folder `~/Library/Application Support/Eyeline/who`.

### Windows and Linux

Take the [download](#download). To build it yourself: the engine with `cargo build --release`; the eye and the installers are made on a Mac, see [packaging/README.md](packaging/README.md).

### Remove it

```bash
pkill -x eyeline       # after you have quit the eye
claude plugin uninstall eyeline@eyeline && claude plugin marketplace remove eyeline
codex plugin remove eyeline@eyeline && codex plugin marketplace remove eyeline
defaults delete dev.eyeline.bar
rm -rf /Applications/Eyeline.app ~/.eyeline "$HOME/Library/Application Support/Eyeline"
```

## What it keeps

These files are on your computer, and you can delete them at any time. On Windows and Linux all of them are in `.eyeline`.

| Where | What |
|---|---|
| `~/.eyeline/token` | the key that every program needs to see the screen. Any program that you start yourself can read it |
| `~/.eyeline/control-7878` | the key of Eyeline's own window, new at every start. No AI gets it from Eyeline |
| `~/.eyeline/settings.json` | paused or not, clicking allowed or not |
| `~/.eyeline/memory/` | notes that the AI in the eye makes about you and how you like things done. The AI gets them at every start. Of a note with a phone number, an account or a mail address it gets only the name and what it is for, until it opens the file |
| `~/.eyeline/memory/skills/` | the steps of jobs that went well, by the names of the buttons, and what you said for them without what was typed. The AI gets one along when an order is like it, and at its start the first lines of them |
| `~/.eyeline/routines.json`, `habits.json` | orders that it has learnt to do without the AI: your words, the apps, and the names of the buttons and the web addresses that were used. Other text that was typed is not in there. **Forget what you have learnt** in the menu empties them |
| `~/.eyeline/usage.json` | how many orders there were in a week, which plan you have and how full it is |
| `~/.eyeline/spent/` | how much each answer of an AI has taken from your plan, in numbers and without a word of the talk, for 60 days. What was broken off with Google is reckoned |
| `~/.eyeline/bar/`, on Windows and Linux `work/` | the folder where the AI works, with the files that it makes there. In it, `rest.json` can hold a step that waited because you began to speak, with the text that it would type. It counts for three minutes at most, and goes when the eye ends or starts again |
| `~/.eyeline/google/` | what Antigravity needs for Eyeline: a copy of your settings there and, while you talk, the talk with its pictures. Eyeline deletes a talk when it is over. A short title of it can stay |
| `~/.eyeline/eyes.json` | the numbers about your eyes for each camera, only if you click with them |
| `~/.eyeline/eye.json` | what you have chosen in the menu, on Windows and Linux. A Mac keeps that in its own settings, as `dev.eyeline.bar` |
| `~/.eyeline/log`, and on Windows and Linux `speed`, `sound-tried`, `eye.lock` and `screen-permission` | small technical notes: what the engine reported when it started, how quick this computer hears, whether an eye is open, and that you have allowed pictures of the screen on Wayland. Nothing that you said |
| `~/Library/Application Support/Eyeline/hearing.log` | when it heard something, for how long, how loud, and how sure it was whose voice that was. On a Mac also how sure it was of the language, when the microphone went on or off, when a call began or ended, and with Claude when the AI was asked, which tool it used and when it was done. No words and no sound. It begins anew at 400 KB |
| `my-voice.json` and `my-voice-live.json` beside it | numbers that describe your voice, no sound. The downloads learn them by themselves from your first orders, a build of your own only with the third model |

## The tools an AI gets

| Tool | What it does |
|---|---|
| `look` | shows the screen or one window as a picture |
| `elements` | lists the buttons, fields and links of a window by name |
| `act` | clicks, types, scrolls, drags and opens things, many steps at once or by a small script, and shows what came of it |
| `wait_for_change` | shows the screen as soon as enough of it has changed |
| `watch` | shows 1 to 20 seconds as up to 12 pictures, and says in words what has changed meanwhile |
| `tell_me_when` | tells the AI in the eye when something slow is ready |
| `open_bar` | opens the eye |

When `act` does several steps, it looks at the window between them. If it does not look as the AI thinks, or something red
appears, the rest is not done and the AI gets a new picture. This sometimes stops an AI that was right, for example in a puzzle
with many cells.

Before the eye says that something is deleted, sent, bought or saved, the engine has to see that it has gone from its place. If it
did not, the AI has to look first. That makes a wrong "deleted" rarer. It does not rule it out.

## Use it from your own program

Every program sends the token from `~/.eyeline/token` as `Authorization: Bearer <token>`. The Python client in
[clients/python/eyeline.py](clients/python/eyeline.py) does that by itself. It is a single file and not on PyPI.

```python
from eyeline import Eyeline, to_anthropic
eye = Eyeline()
f = eye.frame(preset="claude")                            # the newest picture, sized for Claude
content = [to_anthropic(f), {"type": "text", "text": "What is on screen?"}]
eye.act({"type": "click", "x": 412, "y": 230}, frame=f)   # pixels of f
f = eye.frame(after=f.seq, wait_ms=10_000, min_change=0.002, preset="claude")   # waits for the next change
```

The engine listens on 127.0.0.1:7878, so that only your own computer reaches it, unless you change that with `--bind`. All calls are
in [docs/api.md](docs/api.md), and `eyeline --help` lists the options.

## How it is built

| Folder | What |
|---|---|
| `src/` | the engine and the MCP connector (Rust) |
| `bar/` | the eye for macOS (Swift) |
| `app/` | the eye for Windows and Linux, and the programs that talk to each AI (Rust) |
| `voice/` | the program that speaks (Rust) |
| `docs/` | [the design](docs/architecture.md), [measurements](docs/benchmarks.md) and [research](docs/research.md) |

`scripts/test.sh` checks the engine. For the rest: `cargo test` in `app/`, `swift test` in `bar/`.

## Thanks

The downloads contain these models, and this repository does not: Parakeet Ultra by Moondream, made from NVIDIA's Parakeet and
built for Core ML by FluidInference (CC BY 4.0), Phonon by Gradium (Apache 2.0), ResNet34-LM by WeSpeaker (CC BY 4.0), and Google's
face models from MediaPipe (Apache 2.0). ONNX Runtime by Microsoft (MIT) runs them on Windows and Linux. `LICENSES.txt` in each
download names them all, with the Rust crates.

## Licence

[MIT](LICENSE). Found a hole? Please read [SECURITY.md](SECURITY.md).
