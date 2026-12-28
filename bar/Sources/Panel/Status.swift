import BarCore

/// The word or two in the pill.
struct Status: Equatable {
    var text: String
    /// There is something to stop.
    var stops = false
    /// It counts the tasks. A click shows what they are.
    var lists = false
}

extension Status {
    /// Nil while there is nothing to say. `isNews`: the microphone has just been switched, or the AI has just come. `counts`: it also says
    /// for how many seconds the AI has been thinking.
    @MainActor init?(_ state: BarState, isNews: Bool, counts: Bool = true) {
        if state.problem != nil || (state.mode == .asking && !state.worksAlone) { return nil }
        let seconds = counts && state.thinksFor > 0 ? " \(state.thinksFor) s" : ""
        if !state.doing.isEmpty {
            self.init(text: state.doing + seconds, stops: true)
            return
        }
        switch state.mode {
        case .waking: self.init(text: state.mind.isEmpty ? "Starting" : "Starting \(state.mind)")
        case .thinking, .asking: self.init(text: "Thinking" + seconds, stops: true)
        case .speaking: self.init(text: "Speaking", stops: true)
        case .muted where isNews: self.init(text: "Muted")
        case .listening where isNews && state.isInCall: self.init(text: "In a call: say \u{201C}Eyeline\u{201D}")
        case .listening where isNews && state.isAside: self.init(text: "Say \u{201C}Eyeline\u{201D}")
        case .listening where state.isUnsure: self.init(text: "Say \u{201C}Eyeline\u{201D} first")
        case .listening where isNews: self.init(text: "Listening")
        case .muted, .listening:
            if state.tasks.isEmpty { return nil }
            self.init(text: state.tasks.count == 1 ? "1 task" : "\(state.tasks.count) tasks", lists: true)
        }
    }

    /// What VoiceOver says about the orb, always.
    @MainActor static func spoken(_ state: BarState) -> String {
        let now = if state.problem != nil {
            "Something went wrong"
        } else if state.mode == .asking, !state.worksAlone {
            "Waiting for your answer"
        } else if state.mode == .muted || (!state.hears && state.mode != .waking) {
            "Microphone is off"
        } else {
            // Nobody wants to hear each second.
            Status(state, isNews: true, counts: false)?.text ?? ""
        }
        let tasks = state.tasks.isEmpty ? "" : state.tasks.count == 1 ? ", 1 task in the background" : ", \(state.tasks.count) tasks in the background"
        return now + (state.isAside ? ", listens only to its name" : "") + tasks + (state.worksAlone ? ", works without asking" : "")
    }
}
