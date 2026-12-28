# The floating bar

A small orb with an eye that stays on top of the screen (macOS 26 and later). It listens all the time while its
microphone is on, sends what you say to the AI harness you already use, with a picture of the screen when the words seem to
need one, says the answer aloud and can act on the screen through eyeline's connector.

| Target | What it holds |
|---|---|
| `BarCore` | the parts' contracts (`Parts.swift`), what the bar shows (`BarState.swift`), and `Conversation`, which decides what happens |
| `Sound` | `Ears` and `Voice`: what one says and what Eyeline says, on this Mac only |
| `Minds` | `Mind`: the person's own AI program with the login it already has. Claude Code and Codex each in Swift, all others through `eyeline-mind` (`../app/mind`); and what can be chosen (`Catalogue.swift`, `Choices.swift`) |
| `Panel` | what one sees: the orb, what hangs from it, Eyeline's own pointer, and the window of the first start |
| `EyelineBar` | the program that joins them |

## What one sees

- **The orb.** Its eye says what goes on, also without colour and motion: half open while the AI starts, closed when the
  microphone is off, looking at you while it hears you, looking aside while it works, bars while it speaks. A second ring
  means that it works without asking. A click mutes, two clicks open a field to type in, a right click opens the menu. It can
  be dragged anywhere.
- **The pill** under it says in a word or two what Eyeline does, and has the button that stops it. It is only there when
  there is something to say.
- **Captions** show what is said, and go two seconds after the voice. How far the voice has come is estimated from its
  usual pace.
- **A card** asks for a yes or no. It cannot be clicked in its first moment, and never by Eyeline itself.
- **Eyeline's pointer** shows where Eyeline acts. The engine tells it at `/hand`; without that there is none.

Each of these is a window of its own, no larger than what it shows. The captions and the pointer let clicks through. Eyeline
leaves all windows of this program out of the pictures that the AI gets.

## Which AI

- **The first start** opens one window (`Start.swift`, `StartView.swift`, `StartWindow.swift`), which asks for the AI and its
  model. Whoever closes it without an answer ends Eyeline, and finds the window again when they open it. "More..." in the menu
  opens it too. Once an AI is chosen, it never comes by itself.
- **The list** comes from `eyeline-mind list`, asked in the background, and more models from `eyeline-mind models`. Without that
  program there are Claude and ChatGPT.
- **All but these two** are used through `eyeline-mind run` (`ProgramMind.swift`), which ends when the eye does, also when the eye
  crashes. It opens the page where one signs in too, for those that have one. Whether the hands of such an AI can wait for the end of a sentence is only known after the first question about it.
  Until then, and whenever the answer is no, it hears a sentence only when that is over.
- **Opened a second time**, the eye that is open hops and says whether it listens.
- **What macOS has not allowed** is said in one sentence: the screen at the start, in a card, and clicking when it is needed.
  "Eyeline's window..." in the menu opens the page of the engine, where one lets AIs click and type.

## Hearing and speaking

- **It listens** with Parakeet Ultra on the neural chip (`OwnEar.swift`, `Parakeet.swift`), by NVIDIA, trained further by
  Moondream and built for Core ML by FluidInference, under CC BY 4.0. The whole turn is read again every 0.6 seconds and in every
  breath, which takes 40 ms; words that people often say to Eyeline and the names of apps count a little more (`Hints.swift`).
  The model leaves the memory after five minutes of silence. Without it, or until it is ready, Apple's recogniser listens.
- **Whose voice it is** it finds out from the first sentences that were for it, six at least (`FirstVoice.swift`), says so once, and
  then listens only to that person. The numbers that describe the voice are in `my-voice.json` and `my-voice-live.json`
  (`Owner.swift`). It needs the model in the folder `who` for that.
- **What was said** is tidied (`Tidy.swift`: "uh", words said twice), then names are written their way (`Names.swift`).
- **It speaks** with Phonon by Gradium, under Apache 2.0. `../voice` is a program of its own that gets sentences and gives sound,
  the first of it after 20 ms. It ends after a minute without a sentence. Without it, or when it fails, a voice of macOS speaks.
- **The models** are looked for in `~/Library/Application Support/Eyeline` and then in this app (`Models.swift`), where
  `../scripts/dmg.sh` puts them for other Macs.

To see what it makes of recordings, and how long that takes, with either recogniser:

```sh
swift run -c release EyelineBar --check-hearing FILE.wav...
swift run -c release EyelineBar --check-hearing apple FILE.wav...
```

## Load

The orb is on the screen all day, so it must cost nothing. The window server needs a millisecond or more for each picture
it puts together, on a screen that may show 144 a second. That makes the rules in `Sources/Panel`:

- Nothing is drawn while nothing changes, and this program draws nothing frame by frame.
- What goes on for long moves in steps, at most ten a second. What glides is over in a moment.
- No live glass, and no `dashPhase` that comes from a clock (see `OrbView.swift` for what that did).

`LoadTests` counts the pictures that Core Animation asks for. To look at every state without opening a window:

```sh
mkdir -p /tmp/bar && BAR_PICTURES=/tmp/bar swift test --filter pictures
```

## What it learns

When the AI has carried out a sentence with one or two clicks or shortcuts, `Habits.swift` keeps the words, the app and the role and
label of what was used, and does the same at once when the same words come again and the thing is there exactly once. It never learns
from words that mean something else each time ("that", "next", "today"), from questions, from typing or from anything in `Risky`. A
"no" or an "undo" forgets it. It is all in `~/.eyeline/habits.json`, readable only by the person, and gone with "Forget what you have
learnt" in the menu. What the AI used comes from the engine (`GET /done`), so it is the same for every AI.

What neither the reflexes nor the habits know, the engine is asked for (`POST /order`): it has orders of its own, and learns
longer ones from the steps of the AI. `Reactions.swift` asks in the pause, and while they still speak for a first step that is
clear by then, and carries out what comes back. The AI gets the sentence as before when the engine does not know it, and begins to
think without the answer when that takes longer than 80 ms. An older engine is not asked.

## After an installation

`open -n -g "PATH/Eyeline Bar.app" --args --check-start` shows the eye for two seconds and prints whether the natural voice,
the ear and the engine are there. It opens no microphone, makes no sound and asks no AI. `scripts/live/spoken.py` lets the bar hear
simple sentences without a microphone and looks in a practice window whether they were carried out. `scripts/live/again.py` lets the
real Claude do one there, and measures how long the same sentence takes the second time.
