import Foundation

/// An act that the AI had ready and that nobody carried out, because the person began to speak just then. The same as
/// `app/mind/src/rest.rs`: the AI can say "carry out what was left" instead of writing it again, and the connector finds the act in
/// this file.
@MainActor final class Rest {
    /// The connector finds the file by this variable.
    static let variable = "EYELINE_REST"
    /// The connector does none that is older than three minutes, and the AI needs a moment until it asks for it.
    static let kept: TimeInterval = 150

    let file: URL
    /// How many steps the act has that the AI has not heard of yet. 0: nobody knows.
    private var news: Int?
    /// How many the one in the file has, and since when it has been there.
    private var steps = 0
    var at = Date.now
    /// One is in the file, unless the connector has taken it.
    private var holds = false
    /// More than one was ready, so there is nothing to tell.
    private var areSeveral = false
    /// It has a place in the picture of the whole screen, and that looks different since the AI has written it.
    private var isOnScreen = false, isElsewhere = false
    /// What it wanted to say when its last acts were done.
    private var closings: [String] = []

    /// `folder`: where the AI works.
    init(folder: URL) {
        file = folder.appending(path: "rest.json")
        forget()
    }

    /// The person has said something, and the screen has changed since the last picture of it or not. Its places may lie on something else
    /// then, and the engine goes by the newest picture. That of a single window stays as it was when the AI wrote the act.
    func hears(screenHasChanged: Bool) {
        isElsewhere = screenHasChanged || (isElsewhere && isThere)
    }

    /// These were ready. Of several nobody can say which one is meant, and to do only the last would leave something out.
    func keep(_ acts: [[String: Any]]) {
        guard let act = acts.first else { return }
        remember(act)
        // One that comes before the AI has heard of the other is from the same answer.
        if acts.count > 1 || areSeveral || news != nil {
            giveUp(acts)
            return areSeveral = true
        }
        if Self.wantsOnlyRest(act) {
            // That was not carried out either, and is still where it was. What was stopped in the middle only the connector knows.
            if !isThere { (at, steps) = (.now, 0) }
            return news = steps
        }
        // Some steps before the rest. To those that the connector knows it adds them itself, but in the file is room for one act only.
        if Self.wantsRest(act), exists { return giveUp(acts) }
        isOnScreen = Self.goesToTheScreen(act)
        at = .now
        steps = Self.wantsRest(act) ? 0 : (act["actions"] as? [Any])?.count ?? 1
        guard write(["args": act, "at": Int(at.timeIntervalSince1970)]) else {
            // The one before it lies there still, and nobody means that one.
            try? FileManager.default.removeItem(at: file.appendingPathExtension("new"))
            return forget()
        }
        (holds, news) = (true, steps)
    }

    /// The person goes on speaking, and the words that told of it are taken back. So the next ones have to tell it.
    /// `acts`: these were ready by now. Nobody wants them, and the one before is old then, unless they only wished for that one.
    func isInterrupted(_ acts: [[String: Any]]) {
        if !acts.allSatisfy(Self.wantsOnlyRest) {
            giveUp(acts)
        } else if isThere {
            news = steps
        } else if !acts.isEmpty {
            // What was stopped in the middle only the connector knows.
            (at, steps, news) = (.now, 0, 0)
        }
    }

    /// The AI does this now.
    func goesOut(_ act: [String: Any]) {
        remember(act)
        // Whatever was ready before that is old now.
        if !Self.wantsRest(act) { isOld() }
        // Else it would hear later that this has not been done.
        news = nil
    }

    /// What it may have told the person when this act is done: its own words for that, or those of the one that it goes on with.
    func closings(of act: [String: Any]) -> [String] {
        remember(act)
        if let words = Self.done(act) { return [words] }
        return Self.wantsRest(act) ? closings : []
    }

    private func remember(_ act: [String: Any]) {
        guard let words = Self.done(act), !closings.contains(words) else { return }
        closings = [words] + closings.prefix(7)
    }

    /// What it was to say when it is done. Small models write that into one of the actions, and the connector takes it from there.
    private static func done(_ act: [String: Any]) -> String? {
        ([act] + written(act).reversed()).compactMap { $0["done"] as? String }.first { !$0.isEmpty }
    }

    /// Whether an act is to carry out what was left of the one before, in each way in which the connector takes that.
    nonisolated static func wantsRest(_ act: [String: Any]) -> Bool {
        let isYes = act["rest"] as? Bool == true || (act["rest"] as? String)?.trimmingCharacters(in: .whitespaces).lowercased() == "true"
        return isYes || written(act).contains(where: isRest)
    }

    /// And nothing else before that.
    private nonisolated static func wantsOnlyRest(_ act: [String: Any]) -> Bool {
        wantsRest(act) && !(act["script"] is String) && written(act).allSatisfy(isRest)
    }

    /// Some write it as a step.
    private nonisolated static func isRest(_ step: [String: Any]) -> Bool {
        step["type"] as? String == "rest" || (step["rest"] as? Bool == true && !(step["type"] is String))
    }

    /// Whether a step goes to a place in the picture of the whole screen, and not in that of one window.
    private nonisolated static func goesToTheScreen(_ act: [String: Any]) -> Bool {
        let has = { (step: [String: Any], what: String) in step[what].map { !($0 is NSNull) } ?? false }
        return !has(act, "window") && written(act).contains { step in
            !has(step, "window") && ["x", "from", "area", "grid"].contains { has(step, $0) }
        }
    }

    /// The steps as the connector reads them: some write the list in quotes, or one step without a list around it.
    private nonisolated static func written(_ act: [String: Any]) -> [[String: Any]] {
        let quoted = (act["actions"] as? String).flatMap { try? JSONSerialization.jsonObject(with: Data($0.utf8)) }
        let actions = quoted ?? act["actions"]
        return actions as? [[String: Any]] ?? (actions as? [String: Any]).map { [$0] } ?? (act["type"] is String ? [act] : [])
    }

    /// The AI does not know any more what it was.
    func forget() {
        try? FileManager.default.removeItem(at: file)
        (news, steps, holds, isOnScreen) = (nil, 0, false, false)
    }

    /// Something was ready and may still be done. A new conversation would know nothing of it.
    var isWaiting: Bool { (isThere || news != nil) && Date.now.timeIntervalSince(at) <= Self.kept }

    private var exists: Bool { FileManager.default.fileExists(atPath: file.path) }
    private var isThere: Bool { holds && exists }

    /// Nobody does the one in the file any more: the AI has done something else since, or they have said stop.
    func isOld() {
        if isThere { bury(at) }
        news = nil
    }

    /// Nobody does these any more. If they were to go on with what the connector has stopped, that is still what is left.
    private func giveUp(_ acts: [[String: Any]]) {
        let wentOn = news != nil || acts.contains(where: Self.wantsRest)
        if isThere || !wentOn { bury(.now) }
        news = nil
    }

    /// An act that was ready at that time is old now, and so is all that the connector had stopped before it. The connector never heard
    /// of that act and would go on with the older one, so it finds one without steps.
    private func bury(_ at: Date) {
        forget()
        _ = write(["args": [String: Any](), "at": Int(at.timeIntervalSince1970)])
    }

    /// For the AI, before the next words of the person. Once.
    var before: String {
        areSeveral = false
        if Date.now.timeIntervalSince(at) > Self.kept || (isElsewhere && isOnScreen) { isOld() }
        guard let count = news else { return "" }
        news = nil
        let what = count == 0 ? "" : count == 1 ? " with 1 step" : " with \(count) steps"
        return "(Your last act\(what) has not been done. If it still fits, act with rest: true does it, and you need not write it again.)\n\n"
    }

    /// Nobody else on this Mac may read it, and nobody ever reads half of it.
    private func write(_ kept: [String: Any]) -> Bool {
        guard let act = try? JSONSerialization.data(withJSONObject: kept) else { return false }
        let new = file.appendingPathExtension("new").path
        return FileManager.default.createFile(atPath: new, contents: act, attributes: [.posixPermissions: 0o600])
            && rename(new, file.path) == 0
    }
}
