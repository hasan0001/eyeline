import BarCore

/// What decides which words are shown, at one moment.
struct Moment: Equatable {
    var mode = BarState.Mode.waking
    var isAside = false
    var heard = ""
    var reply = ""
    var question: String?
    var problem: String?
    var tasks: [String] = []

    /// A question or a problem stays until the person has dealt with it.
    var needsPerson: Bool { question != nil || problem != nil }
    var busy: Bool { mode == .thinking || mode == .speaking }
}

/// What VoiceOver should say after a change, or nil.
func news(from before: Moment, to now: Moment) -> String? {
    if let problem = now.problem, problem != before.problem { return problem }
    if let question = now.question, question != before.question { return question }
    if before.busy, !now.busy, !now.needsPerson, !now.reply.isEmpty { return now.reply }
    return nil
}
