import BarCore
import SwiftUI

/// What the orb shows besides `BarState`, and what the person does with it.
@MainActor @Observable final class BarModel {
    /// The card that stands under the orb.
    enum Card: Equatable {
        case question(BarState.Question)
        case problem(String)
        /// They are signed out of their AI. `other`: another one of theirs that can go on at once.
        case signIn(String, BarState.SignIn, other: String?)
        /// What "Work without asking" means, before it is switched on.
        case alone
        /// The last answer, to read it again.
        case answer(String)
        /// What goes on in the background.
        case tasks([Errand])
    }

    let state: BarState
    let actions: any BarActions
    @ObservationIgnored private let settings: UserDefaults

    private(set) var captions = Captions()
    var showsCaptions: Bool { didSet { settings.set(showsCaptions, forKey: "captions") } }
    /// Another AI that they are signed in to, and what uses it from now on.
    var other: (name: String, use: () -> Void)?
    /// The person types instead of speaking.
    var typing = false
    var draft = ""
    /// The microphone has just been switched, or the AI has just come.
    private(set) var isNews = false
    /// The card about working without asking is there.
    private(set) var explains = false
    /// It has only just appeared. A click now was meant for what was there before.
    private(set) var explainsNew = false
    private(set) var rereads = false
    /// The card with what goes on in the background is there.
    private(set) var lists = false
    /// One of the tasks has begun or ended, and the others have moved. A click now was meant for what was there before.
    private(set) var hasMoved = false

    @ObservationIgnored private var following: Task<Void, Never>?
    @ObservationIgnored private var changing: Task<Void, any Error>?
    @ObservationIgnored private var news: Task<Void, any Error>?
    @ObservationIgnored private var unmuting: Task<Void, any Error>?
    /// The last click has muted it.
    @ObservationIgnored private var hasMuted = false
    @ObservationIgnored private var escaping: Task<Void, any Error>?
    @ObservationIgnored private var last = Moment()
    @ObservationIgnored private var wasHearing = false
    @ObservationIgnored private var wasAside = false
    @ObservationIgnored private var moving: Task<Void, any Error>?

    init(state: BarState, actions: any BarActions, settings: UserDefaults) {
        self.state = state
        self.actions = actions
        self.settings = settings
        showsCaptions = settings.object(forKey: "captions") as? Bool ?? true
    }

    var status: Status? { Status(state, isNews: isNews) }

    var caption: Caption? {
        if case .answer = card { return nil }
        return showsCaptions ? captions.shown : nil
    }

    var card: Card? {
        if let question = state.question, !state.worksAlone { return .question(question) }
        if let problem = state.problem {
            return state.signIn == .no ? .problem(problem) : .signIn(problem, state.signIn, other: state.signIn == .needed ? other?.name : nil)
        }
        if explains { return .alone }
        if lists, !state.tasks.isEmpty { return .tasks(state.tasks) }
        return rereads && !state.reply.isEmpty ? .answer(state.reply) : nil
    }

    func follow() {
        guard following == nil else { return }
        let moments = Observations { [weak self] in self?.moment }
        following = Task { [weak self] in
            for await moment in moments {
                guard let self, let moment else { return }
                see(moment)
            }
        }
    }

    func stopFollowing() {
        following?.cancel()
        following = nil
        for task in [changing, news, unmuting, escaping, moving] { task?.cancel() }
    }

    private var moment: Moment {
        Moment(mode: state.mode, isAside: state.isAside, heard: state.heard, reply: state.reply,
               question: state.worksAlone ? nil : state.question?.text, problem: state.problem, tasks: state.tasks.map(\.id))
    }

    private func see(_ moment: Moment) {
        if let news = Panel.news(from: last, to: moment) { announce(news, politely: !moment.needsPerson) }
        if moment.heard != last.heard { rereads = false }
        if moment.tasks != last.tasks { move() }
        let isSwitched = state.hears != wasHearing || state.isAside != wasAside || (last.mode == .waking && moment.mode != .waking)
        (last, wasHearing, wasAside) = (moment, state.hears, state.isAside)
        if isSwitched, moment.mode != .waking { tellNews() }
        captions.see(moment, at: .now)
        waitForCaption()
    }

    private func move() {
        if state.tasks.isEmpty { lists = false }
        guard lists else { return }
        hasMoved = true
        moving?.cancel()
        moving = Task { [weak self] in
            try await Task.sleep(for: .milliseconds(700))
            self?.hasMoved = false
        }
    }

    /// Says for two seconds whether it listens.
    func tellNews() {
        isNews = true
        news?.cancel()
        news = Task { [weak self] in
            try await Task.sleep(for: .seconds(2))
            self?.isNews = false
        }
    }

    private func waitForCaption() {
        changing?.cancel()
        guard let time = captions.changesAt else { return }
        changing = Task { [weak self] in
            try await Task.sleep(until: time)
            self?.captions.wake(at: .now)
            self?.waitForCaption()
        }
    }

    private func announce(_ text: String, politely: Bool) {
        var text = AttributedString(text)
        text.accessibilitySpeechAnnouncementPriority = politely ? .low : .default
        AccessibilityNotification.Announcement(text).post()
    }

    // MARK: What the person does

    /// A click mutes at once. It unmutes only when no second click follows, since two clicks mean typing: whoever is muted
    /// must not be heard because they wanted to type.
    func click(_ count: Int, within interval: TimeInterval = NSEvent.doubleClickInterval) {
        unmuting?.cancel()
        if count == 2 {
            if hasMuted { actions.toggleMicrophone() }
            hasMuted = false
            typing = true
        } else if count == 1, state.hears {
            actions.toggleMicrophone()
            hasMuted = true
        } else if count == 1 {
            hasMuted = false
            unmuting = Task { [weak self] in
                try await Task.sleep(for: .seconds(interval))
                self?.actions.toggleMicrophone()
            }
        }
    }

    func stop() {
        captions.clear()
        waitForCaption()
        actions.stop()
    }

    func sendDraft() {
        let text = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return }
        draft = ""
        typing = false
        actions.send(text)
    }

    /// Once closes the field, twice within a second stops. The field waits for the second one only while there is something
    /// to stop, because the keys go to another app as soon as it is closed.
    func escape(within time: Duration = .seconds(1)) {
        if let escaping {
            escaping.cancel()
            self.escaping = nil
            typing = false
            stop()
        } else if status?.stops == true || state.mode == .asking {
            escaping = Task { [weak self] in
                try await Task.sleep(for: time)
                self?.escaping = nil
                self?.typing = false
            }
        } else {
            typing = false
        }
    }

    func reread() { rereads.toggle() }

    func listTasks() { (lists, hasMoved) = (!lists, false) }

    /// The first time, a card says what it means before it is on.
    func toggleWorksAlone() {
        if state.worksAlone || settings.object(forKey: Self.knowsKey) as? Bool == true {
            actions.setWorksAlone(!state.worksAlone)
            return
        }
        (explains, explainsNew) = (true, true)
        Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(700))
            self?.explainsNew = false
        }
        announce(Self.aloneMeans, politely: false)
    }

    func answerAlone(_ on: Bool) {
        guard explains, !explainsNew else { return }
        explains = false
        guard on else { return }
        settings.set(true, forKey: Self.knowsKey)
        actions.setWorksAlone(true)
    }

    private static let knowsKey = "knows.alone"
    static let aloneMeans = """
        Eyeline will click, type, run commands, send and post on its own when you tell it to. It never types passwords or card \
        numbers, and never buys anything you have not named. Anyone your microphone hears can give it orders.
        """
}
