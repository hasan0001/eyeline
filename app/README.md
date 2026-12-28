# Eyeline as an app

One app for the Mac, Windows and Linux. The engine (`../src`) sees the screen and acts on it. The eye is what the person
sees, speaks to and hears. On the Mac it is `../bar` (Swift) for now. On Windows and Linux it is this folder, which also runs
on a Mac so that it can be tried there. `../bar` shows how everything has to behave, and its tests come along.

| Crate | What it holds | It must not |
|---|---|---|
| `parts` | what the parts say to each other | change without telling everybody |
| `mind` | every AI that Eyeline can use, and the program `eyeline-mind`, which the Mac's eye uses too | know the screen, sound or windows |
| `core` | the conversation, instant commands, sentences, names: `../bar/Sources/BarCore` | open windows or threads of its own |
| `sound` | microphone, when somebody speaks, words, the voice, and whether another program listens: `../bar/Sources/Sound` | need the internet |
| `runtime` | ONNX Runtime, which runs the models of the ears and the eyes | know what they are for |
| `gaze` | where somebody looks, by a webcam: cameras, the face model, the lesson and the maths: `../bar/Sources/Gaze` | keep or send a picture |
| `eye` | the program: windows, menu, first start, and joining the parts | block its main thread |

## The AI

Eyeline has no login, takes no keys and pays nobody. It uses an AI program that the person already has:

- **Claude** (`claude`) and **ChatGPT** (`codex`), each in its own protocol, as `../bar/Sources/Minds` does. They are the
  quickest.
- **Everything else** through the Agent Client Protocol (agentclientprotocol.com): Antigravity, Gemini, OpenCode, Goose, Copilot,
  Qwen, Kimi and any other program that speaks it. OpenCode brings local models and many services.
- **Another program** that the person names, if it speaks that protocol.

Whoever is signed out of Claude, ChatGPT, Antigravity or Gemini signs in with one click. The AI's own program opens its page in
the browser, waits for the yes and keeps the login: `claude auth login`, `codex login`, and for the two of Google the protocol's
`authenticate`. The eye also offers another one that they are signed in to. It asks the programs of Claude, ChatGPT and
Antigravity for that. Gemini has no word for it.

**Google has two programs.** Since 18 June 2026 the Gemini CLI (`gemini`) lets in only companies with a licence for Gemini Code
Assist ([Google's note](https://github.com/google-gemini/gemini-cli#readme)). Everybody with an account of their own, free or paid,
uses the Antigravity CLI (`agy`), which has Gemini's models and some others. The Antigravity app does not bring it.

- Google allows other programs to use it like this: "wrapping it with a third-party user interface (e.g., via agent client
  protocol)". It forbids them to use its logins themselves ([its terms](https://antigravity.google/terms)). Eyeline starts `agy acp`
  ([its page](https://antigravity.google/docs/ide/extensions/acp/)) and never sees the login.
- In that mode it has read and written files without a question
  ([2459](https://github.com/google-antigravity/antigravity-cli/issues/2459)). So Eyeline writes a rule
  ([hooks](https://antigravity.google/docs/hooks)) into the folder where it works, `.agents/hooks.json`, by which it has to ask before
  each thing. If it does something without asking all the same, Eyeline ends it and says what it was.
- It works in a folder of its own, `~/.eyeline/google` (`agy acp --gemini-dir`), and what the person has set in Antigravity is
  copied there: what they forbid, and what Google may keep. In a person's own folder there can be plugins, tools and rules for
  programming. Each costs time at every step, and a plugin there could also hear what is said to Eyeline.
- Its servers take about 4.5 seconds for a step in the middle and 2.5 at least, those of Claude one or two. So Eyeline spares it
  steps: `act` says itself that the order is done, the words of a window come along, a note that fits comes with the sentence, and
  a picture only with what needs one. `gemini-helium` is the standard, because the large one takes twice as long.
- It is made for programming, and sent 33,000 tokens with the first message. Eyeline writes it an
  [agent](https://antigravity.google/docs/custom-agents) of its own, `.agents/agents/eyeline.md`, and then there are 12,600, the
  instructions of the eye included. If a later version does not know a tool in it, it says nothing at all, and Eyeline starts it once
  more without that file.
- It puts every picture of a tool's answer into a file, unless it has less than about 5,000 bytes, and its AI needs a step of five to
  seven seconds to open that. So a second rule in `.agents/hooks.json` (`PreInvocation`) starts `eyeline-mind shows-picture` right before
  each question to the AI, which takes 3 ms and gives it the picture of the last answer (`mind/src/shown.rs`). It gets none after an
  `act` that has told the person that all is done. That such a rule can give a picture (`media` in its `systemMessage`) is not in
  Google's description. Version 1.6.4 takes it. One that does not must be expected to leave the message out, and then the AI opens the
  file as before.
- `agy usage --json` tells how full the plan is. Every model of it thinks little, as
  with the other AIs, because somebody waits. When a conversation has grown by 15,000 tokens the next one is opened beside
  it, also in the middle of an answer, and takes over with the next order. It knows the words of the old one.
- It keeps every conversation on the disk, with the pictures of the screen, and has no switch for that. So Eyeline deletes those that
  it has begun itself (`mind/src/kept.rs`).

On its first start the eye asks which one. It shows those that are on the computer first, and for the others where one gets
them. The AI and its model can be changed at any time in the menu.

`eyeline-mind list` writes the providers as JSON. `eyeline-mind run PROVIDER [MODEL]` reads `Order`s and writes `Thought`s,
one JSON value a line.

## Rules that hold everywhere

- Nothing leaves the computer but what goes to the AI that the person chose. Eyeline itself keeps no picture and no sound on the disk.
- In a pause in the middle of a sentence only what opens or shows something goes out, and a plain press that they have named. What an AI
  wants to type, send, buy or delete waits until they have finished (`mind/src/early.rs`, on the Mac also `Minds/Early.swift`). An act
  that was held back lies in `rest.json`, in the folder where the AI works. It counts for three minutes at most, and the file goes when
  the eye ends or starts again (`mind/src/rest.rs`).
- "Deleted", "sent", "bought" and "saved" are told only when the engine has seen it (`claims` in `../docs/api.md`).
- Whose voice it is, the ears find out from the first sentences that were for Eyeline, six at least, and keep numbers of it
  (`sound/src/first.rs`, `sound/src/owner.rs`). The person hears that once.
- What the AI did for some words can be done without it the next time. For that, only the words, the app and the role and label of
  what was used are kept, in `~/.eyeline/habits.json`, until the person says that it was wrong or chooses "Forget what you have
  learnt" (`core/src/habits.rs`, on the Mac `Habits.swift`, the same file).
- What neither the reflexes nor the habits know, the engine is asked for (`POST /order`): it has orders of its own, and learns
  longer ones from the steps of the AI. `core/src/reactions.rs` asks in the pause, and while they still speak for a first step
  that is clear by then, and carries out what comes back. The AI gets the sentence as before when the engine does not know it, and
  begins to think without the answer when that takes longer than 80 ms. The words go only to the engine on this computer. An older
  engine is not asked.
- A small plan lasts: with one, or once a window of any plan is 75 % used, a small model does everything, and nothing is sent
  before a sentence is over. With Google the small model does it anyway for whoever has chosen none. After 40 steps for one order
  the AI is stopped, and the eye asks whether it shall go on (`mind/src/brake.rs`). When the AI has had nothing to say a few
  times, a film is on or friends are there: then only what sounds like an order is sent, and at last only what is said to
  Eyeline's name. The person can choose otherwise in the menu (`core/src/usage.rs`, `worth` in `core/src/conversation.rs`).
- ChatGPT looks things up on the web in a second conversation, which has no hands and runs no commands, whatever a page may want
  (`look_up` in `mind/src/codex.rs`).
- Only the person switches on clicking and "Work without asking". No AI can do it, nor click Eyeline's own windows.
- Passwords are never typed.
- At rest it costs nothing one can feel: no polling, nothing drawn while nothing changes.
