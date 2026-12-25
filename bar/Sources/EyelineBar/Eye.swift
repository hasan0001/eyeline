import BarCore
import Foundation
import Minds
import Panel
import Sound

/// What speech recognition would not know how to write.
let names = [
    "Eyeline", "Claude", "Codex", "Hermes", "Antigravity", "After Effects", "DaVinci Resolve", "Premiere Pro",
    "ClickUp",
]

/// The eye with everything behind it: the ears, the voice, the AI, and the engine that sees the screen and acts on it.
@MainActor final class Eye {
    let conversation: Conversation
    let panel: BarPanel
    let hands: EngineHands
    private let calls = Calls()
    let looking: Looking

    init(choices: Choices, mind id: String) {
        let folder = URL.homeDirectory.appending(path: ".eyeline"), work = folder.appending(path: "bar")
        try? FileManager.default.createDirectory(at: work, withIntermediateDirectories: true)
        let engine = Engine(), room = Room(), model = choices.model(of: id), mind: any Mind
        switch id {
        // These two in Swift, because they answer quickest that way.
        case "claude": mind = ClaudeMind(eyeline: engine.program, folder: work, model: model)
        case "codex": mind = CodexMind(eyeline: engine.program, folder: work, instructions: instructions(for: .other), model: model)
        default:
            mind = ProgramMind(
                program: Catalogue.mindProgram, provider: id, name: choices.name, model: model, eyeline: engine.program, folder: work)
        }
        let token = {
            ProcessInfo.processInfo.environment["EYELINE_TOKEN"]
                ?? (try? String(contentsOf: folder.appending(path: "token"), encoding: .utf8))?
                .trimmingCharacters(in: .whitespacesAndNewlines)
        }
        hands = EngineHands(engine: engine.address, token: token, routines: folder.appending(path: "routines.json"))
        let ears = Listener(microphone: room, names: names)
        ears.hearsAnybody = UserDefaults.standard.bool(forKey: "hearsAnybody")
        (mind as? ClaudeMind)?.onMoment = { [weak ears] in ears?.note($0) }
        conversation = Conversation(
            ears: ears, voice: Speaker(room: room), mind: mind,
            screen: EngineScreen(engine: engine.address, token: token, start: engine.start), hands: hands,
            habits: folder.appending(path: "habits.json"), usage: folder.appending(path: "usage.json"), name: choices.name)
        panel = BarPanel(
            state: conversation.state, actions: conversation,
            hand: HandNews(engine: engine.address, token: token, session: EngineScreen.forgetful))
        looking = Looking(conversation: conversation, hands: hands, file: folder.appending(path: "eyes.json"))
        panel.eyes = { [looking] in looking.menu }
        // It can learn whose voice that is while it runs.
        panel.myVoice = {
            guard ears.knowsOwner else { return nil }
            return (!ears.hearsAnybody, {
                ears.hearsAnybody.toggle()
                UserDefaults.standard.set(ears.hearsAnybody, forKey: "hearsAnybody")
            })
        }
        calls.onChange = { [conversation] in
            ears.others(listen: $0)
            conversation.setOthersListen($0)
        }
        calls.start()
        conversation.setWorksAlone(UserDefaults.standard.bool(forKey: "worksAlone"))
        conversation.onWorksAlone = { UserDefaults.standard.set($0, forKey: "worksAlone") }
        // Before it saved by itself, "never" was only what nobody had changed. So of the old choice only "always" counts.
        let old = UserDefaults.standard.string(forKey: "savesUsage") == "always" ? "always" : nil
        conversation.setSaving(Saving(kept: UserDefaults.standard.string(forKey: "saving") ?? old))
        conversation.onSaving = { UserDefaults.standard.set($0.rawValue, forKey: "saving") }
    }

    /// Does all of it start from where it is installed? Nothing listens, speaks or asks an AI meanwhile.
    func check(windows: () -> [CGRect]) async {
        try? await Task.sleep(for: .seconds(2))
        let eye = windows().map { "\(Int($0.width))x\(Int($0.height))" }
        print("windows: \(eye), natural voice: \(Speaker.hasNaturalVoice), own ear: \(Listener.hasOwnEar), apps it knows: \(hands.apps.count)")
        print("the engine answers about: \(await hands.look()?.app ?? "nothing")")
    }
}
