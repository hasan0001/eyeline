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
| `eye` | the program: windows, menu, first start, and joining the parts | block its main thread |

## The AI

Eyeline has no login, takes no keys and pays nobody. It uses an AI program that the person already has:

- **Claude** (`claude`) and **ChatGPT** (`codex`), each in its own protocol, as `../bar/Sources/Minds` does. They are the
  quickest. Whoever is signed out of one of them signs in with one click: the eye runs `claude auth login` or `codex login`,
  which opens its page in the browser. It also offers the other one, if they are signed in there.
- **Everything else** through the Agent Client Protocol (agentclientprotocol.com): OpenCode, Gemini, Goose, Copilot, Qwen,
  Kimi and any other program that speaks it. OpenCode brings local models and many services.
- **Another program** that the person names, if it speaks that protocol.

On its first start the eye asks which one. It shows those that are on the computer first, and for the others where one gets
them. The AI and its model can be changed at any time in the menu.

`eyeline-mind list` writes the providers as JSON. `eyeline-mind run PROVIDER [MODEL]` reads `Order`s and writes `Thought`s,
one JSON value a line.

## Rules that hold everywhere

- Nothing leaves the computer but what goes to the AI that the person chose. No picture and no sound is kept on disk.
- What the AI did for some words can be done without it the next time. For that, only the words, the app and the role and label of
  what was used are kept, in `~/.eyeline/habits.json`, until the person says that it was wrong or chooses "Forget what you have
  learnt" (`core/src/habits.rs`, on the Mac `Habits.swift`, the same file).
- What neither the reflexes nor the habits know, the engine is asked for (`POST /order`): it has orders of its own, and learns longer
  ones from the steps of the AI. `core/src/reactions.rs` asks in the pause and carries out what comes back. The AI gets the sentence
  as before when the engine does not know it, and begins to think without the answer when that takes longer than 80 ms. The words go
  only to the engine on this computer. An older engine is not asked.
- Only the person switches on clicking and "Work without asking". No AI can do it, nor click Eyeline's own windows.
- Passwords are never typed.
- At rest it costs nothing one can feel: no polling, nothing drawn while nothing changes.
