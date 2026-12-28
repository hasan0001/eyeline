import AppKit
import BarCore
import SwiftUI
import Testing
@testable import Panel

@MainActor @Test func onlyTheOrbIsThereWhenThereIsNothingToSay() async throws {
    let fixture = Fixture(), panel = fixture.panel
    try await fixture.wait { panel.model.isNews }
    try await fixture.wait { !panel.model.isNews && !panel.pill.isThere }
    #expect(fixture.windows == [panel.window])
    #expect(panel.window.frame.size == CGSize(width: 60, height: 60))
    #expect(!panel.window.isVisible)
}

@MainActor @Test func eachWindowIsAsLargeAsWhatItShows() async throws {
    let fixture = Fixture(), panel = fixture.panel
    fixture.state.mode = .thinking
    try await fixture.settle()
    #expect(panel.pill.window.frame.height == 50)
    let short = panel.pill.window.frame.width
    fixture.state.doing = "Searching the web"
    try await fixture.settle()
    #expect(panel.pill.window.frame.width > short + 20)
    #expect(panel.pill.window.frame.width < 250)
    #expect(panel.pill.frame.midX == panel.orb.midX || abs(panel.pill.frame.midX - panel.orb.midX) <= 1)

    fixture.state.question = .init(id: "7", text: "Delete it?")
    fixture.state.mode = .asking
    fixture.state.doing = ""
    try await fixture.settle()
    #expect(!panel.pill.isThere)
    let small = panel.card.frame.height
    #expect(small < 110)
    fixture.state.question = .init(id: "8", text: String(repeating: "A long command that goes on. ", count: 90))
    try await fixture.settle()
    #expect(panel.card.frame.height > 400 && panel.card.frame.height < 480)
    #expect(fixture.names.contains { $0.hasSuffix("more lines below") })
    #expect(fixture.windows.allSatisfy { !$0.isVisible })
}

@MainActor @Test(arguments: ["No, it is not.", "The first leaves at 7:40 in the morning and lands at 10:05, with one bag included."])
func captionsAreCentredUnderTheOrbInAWindowThatKeepsItsSize(text: String) async throws {
    let fixture = Fixture(), panel = fixture.panel
    fixture.state.mode = .speaking
    fixture.state.reply = text + " "
    try await fixture.wait { panel.caption.isThere }
    try await fixture.settle()
    #expect(panel.caption.window.frame.size == CGSize(width: Bubble.most.width + 24, height: Bubble.most.height + 24))
    #expect(abs(panel.caption.window.frame.midX - panel.orb.midX) <= 1)
    #expect(panel.caption.window.contentView?.frame.size == panel.caption.window.frame.size)
    // What SwiftUI needs for it is what has been calculated.
    let bubble = Bubble(caption: Caption(text: text)), needs = NSHostingView(rootView: bubble).fittingSize
    #expect(needs == CGSize(width: bubble.size.width + 24, height: bubble.size.height + 24))
    #expect(panel.caption.frame.size == bubble.size)
}

@MainActor @Test func nothingCoversAnythingElse() async throws {
    let fixture = Fixture(), panel = fixture.panel
    fixture.state.mode = .speaking
    fixture.state.reply = "This is a map of Rome. "
    panel.model.typing = true
    try await fixture.settle()
    let frames = [panel.orb] + [panel.pill, panel.field, panel.caption].map(\.frame)
    #expect(frames.count == 4 && panel.caption.isThere)
    for (index, frame) in frames.enumerated() {
        #expect(frames[(index + 1)...].allSatisfy { !$0.intersects(frame) })
    }
}

@MainActor @Test func everyControlHasANameAndWorks() async throws {
    let fixture = Fixture()
    fixture.state.mode = .speaking
    fixture.state.reply = "This is a map. "
    try await fixture.settle()
    #expect(fixture.names == ["Mute", "Speaking", "Stop", "This is a map."])
    for name in ["Stop", "Mute"] { try fixture.press(name) }
    #expect(fixture.log.calls == ["stop", "microphone"])

    fixture.state.question = .init(id: "7", text: "Delete it?")
    fixture.state.mode = .asking
    try await fixture.settle()
    #expect(fixture.names.contains("Delete it?"))
    try fixture.press("Don't allow")
    try fixture.press("Allow")

    fixture.state.question = nil
    fixture.state.problem = "No connection"
    try await fixture.settle()
    try fixture.press("Try again")
    #expect(fixture.log.calls == ["stop", "microphone", "7 false", "7 true", "retry"])
}

@MainActor @Test func aClickSignsInOrTakesTheOtherAI() async throws {
    let fixture = Fixture()
    (fixture.state.problem, fixture.state.signIn) = ("You are signed out of Claude.", .needed)
    try await fixture.wait { fixture.names.contains("Sign in to Claude") }
    #expect(!fixture.names.contains { $0.hasPrefix("Use ") || $0 == "Try again" })
    fixture.panel.offer("ChatGPT") { fixture.log.calls.append("other") }
    try await fixture.wait { fixture.names.contains("Use ChatGPT instead") }
    try fixture.press("Use ChatGPT instead")
    try fixture.press("Sign in to Claude")
    fixture.state.signIn = .waiting
    try await fixture.wait { fixture.names.contains("Cancel") }
    #expect(!fixture.names.contains("Sign in to Claude") && !fixture.names.contains("Use ChatGPT instead"))
    try fixture.press("Cancel")
    #expect(fixture.log.calls == ["other", "sign in", "cancel"])
}

let errands = [Errand(id: "kim", name: "Write to Kim"), Errand(id: "k7", name: "Waiting until Studio says \u{201C}Render complete\u{201D}")]

@MainActor @Test func aClickOnTheTasksShowsWhatTheyAreAndStopsOneOfThem() async throws {
    let fixture = Fixture(), panel = fixture.panel
    try await fixture.wait { !panel.model.isNews && !panel.pill.isThere || panel.model.isNews }
    fixture.state.tasks = errands
    try await fixture.wait { panel.pill.isThere && fixture.names.contains("2 tasks") }
    try fixture.press("2 tasks")
    try await fixture.wait { panel.card.isThere }
    #expect(fixture.names.contains("Write to Kim") && panel.card.frame.height < 160)
    try fixture.press("Stop: \(errands[1].name)")
    #expect(fixture.log.calls == ["stop k7"])

    // Another one is over: the lines have moved, so a click could mean the wrong one.
    fixture.state.tasks = [errands[0]]
    try await fixture.wait { panel.model.hasMoved }
    try await fixture.wait { !panel.model.hasMoved }
    fixture.state.question = .init(id: "7", text: "Delete it?")
    try await fixture.wait { fixture.names.contains("Delete it?") }
    #expect(!fixture.names.contains("Close"), "a question comes first")
    fixture.state.question = nil
    try await fixture.wait { fixture.names.contains("Close") }
    try fixture.press("Close")
    try await fixture.wait { !panel.card.isThere }
    try fixture.choose("Show the tasks")
    try await fixture.wait { panel.card.isThere }
    fixture.state.tasks = []
    try await fixture.wait { !panel.card.isThere }
    fixture.state.tasks = errands
    try await fixture.settle()
    #expect(!panel.card.isThere, "it does not come back by itself")
}

@MainActor @Test func whatCanBeChosenHasAMenuOfItsOwn() throws {
    let fixture = Fixture()
    var chosen: [Int] = []
    fixture.panel.choices = { [.init("Model", ["Sonnet", "Opus", "Fable"], chosen: 1) { chosen.append($0) }] }
    let list = try #require(fixture.panel.menu().item(withTitle: "Model")?.submenu)
    #expect(list.items.map(\.title) == ["Sonnet", "Opus", "Fable"])
    #expect(list.items.map(\.state) == [.off, .on, .off])
    for index in 0..<3 { list.performActionForItem(at: index) }
    #expect(chosen == [0, 2], "the one that is on stays as it is")
}

@MainActor @Test func whatHasNoRoomInTheMenuIsBehindMore() throws {
    let fixture = Fixture()
    var opened = 0, chosen: [Int] = []
    fixture.panel.choices = { [.init("AI", ["Claude", "ChatGPT"], chosen: 0, more: { opened += 1 }) { chosen.append($0) }] }
    let list = try #require(fixture.panel.menu().item(withTitle: "AI")?.submenu)
    #expect(list.items.map(\.title) == ["Claude", "ChatGPT", "", "More..."])
    list.performActionForItem(at: 1)
    list.performActionForItem(at: 3)
    #expect(chosen == [1] && opened == 1)
}

@MainActor @Test func saysHowMuchWasUsedAndOffersToSave() throws {
    let fixture = Fixture()
    func list() throws -> NSMenu { try #require(fixture.panel.menu().item(withTitle: "Usage")?.submenu) }
    fixture.state.usage.count(81)
    #expect(try list().items.map(\.title) == ["Claude has not told how full your plan is", "Today: 81 orders", "In 7 days: 81 orders"])
    fixture.state.canSaveUsage = true
    #expect(try list().items.map(\.title).suffix(5) == ["", "Save usage by itself", "Always save usage", "Never save usage", Saving.meaning(for: fixture.state.mind)])
    #expect(try list().item(withTitle: "Save usage by itself")?.state == .on, "nobody has to find it")
    let menu = try list()
    menu.performActionForItem(at: menu.indexOfItem(withTitle: "Always save usage"))
    fixture.state.saving = .always
    #expect(try list().item(withTitle: "Always save usage")?.state == .on && list().item(withTitle: "Save usage by itself")?.state == .off)
    let again = try list()
    again.performActionForItem(at: again.indexOfItem(withTitle: "Never save usage"))
    #expect(fixture.log.calls == ["save always", "save never"])
    _ = fixture.state.usage.learn([Window(hours: 168, used: 22.4, until: nil)], of: fixture.state.mind, .never, canSave: true)
    #expect(fixture.panel.menu().item(withTitle: "Usage: 22 % this week") != nil, "nobody has to open it for that")
}

@MainActor @Test func openedAgainItHopsAndSaysHowItIs() async throws {
    let fixture = Fixture(), panel = fixture.panel
    try await fixture.wait { panel.model.isNews }
    try await fixture.wait { !panel.model.isNews && !panel.pill.isThere }
    let still = panel.window.frame
    panel.isCalm = false
    var highest: CGFloat = 0
    panel.comeForward()
    try await fixture.wait {
        highest = max(highest, abs(panel.window.frame.minY - still.minY))
        return highest > 5 && panel.pill.isThere
    }
    #expect(fixture.names.contains("Listening"))
    #expect(panel.window.frame.minX == still.minX)
    // What hangs from it hops along.
    let pill = panel.pill
    try await fixture.wait { panel.window.frame == still }
    #expect(pill.window.frame == pill.frame.insetBy(dx: -Look.margin, dy: -Look.margin))
    try await fixture.wait { !pill.isThere }

    // Without motion the words are enough.
    panel.isCalm = true
    (fixture.state.mode, fixture.state.hears) = (.muted, false)
    try await fixture.wait { pill.isThere && fixture.names.contains("Muted") }
    try await fixture.wait { !pill.isThere }
    panel.comeForward()
    try await fixture.wait { pill.isThere && fixture.names.contains("Muted") }
    #expect(panel.window.frame == still)
}

@MainActor @Test func aHopIsSmallAndSoonOver() {
    let heights = stride(from: 0, to: 700, by: 10).map { BarPanel.hop(after: .milliseconds($0)) ?? -1 }
    #expect(heights.first == 0 && heights.max() == 14 && heights.min() == 0)
    #expect(BarPanel.hop(after: .milliseconds(700)) == nil)
}

@MainActor @Test func theRestIsInTheMenu() async throws {
    let fixture = Fixture()
    #expect(fixture.panel.menu().items.map(\.title)
        == ["Mute", "Only when I say its name", "Type instead", "", "Captions", "Work without asking", "Move to the top centre", "", "Usage", "", "Quit Eyeline"])
    var opened = 0
    fixture.panel.page = { opened += 1 }
    #expect(fixture.panel.menu().items.map(\.title).suffix(3) == ["", "Eyeline's window...", "Quit Eyeline"])
    try fixture.choose("Eyeline's window...")
    #expect(opened == 1)
    try fixture.choose("Mute")
    try fixture.choose("Quit Eyeline")
    #expect(fixture.log.calls == ["microphone", "quit"])
    try fixture.choose("Type instead")
    #expect(fixture.panel.model.typing)

    fixture.state.reply = "This is a map. "
    try fixture.choose("Show the last answer")
    try await fixture.settle()
    #expect(fixture.names.contains("This is a map. "))
    try fixture.press("Close")
    try await fixture.settle()
    #expect(!fixture.panel.card.isThere)
}

@MainActor @Test func theOrbSaysToVoiceOverWhatGoesOn() throws {
    let fixture = Fixture(), orb = fixture.panel.orbView
    #expect(orb.accessibilityLabel() == "Mute")
    #expect(orb.accessibilityValue() as? String == "Listening")
    (fixture.state.mode, fixture.state.hears) = (.muted, false)
    #expect(orb.accessibilityLabel() == "Unmute")
    #expect(orb.accessibilityValue() as? String == "Microphone is off")
    fixture.state.mode = .thinking
    fixture.state.worksAlone = true
    let actions = try #require(orb.accessibilityCustomActions())
    #expect(actions.map(\.name) == ["Stop", "Type instead", "Captions, on", "Work without asking, on", "Move to the top centre", "Quit Eyeline"])
    #expect(actions[0].handler?() == true)
    #expect(fixture.log.calls == ["stop"])
}

@MainActor @Test func aQuestionThatHasJustAppearedCannotBeAnswered() async throws {
    let fixture = Fixture()
    fixture.state.question = .init(id: "7", text: "Delete it?")
    (fixture.state.mode, fixture.state.questionIsNew) = (.asking, true)
    try await fixture.settle()
    try fixture.press("Allow")
    #expect(fixture.log.calls == [])
    fixture.state.questionIsNew = false
    try await fixture.settle()
    try fixture.press("Allow")
    #expect(fixture.log.calls == ["7 true"])
}

@MainActor @Test func itShowsWithinATenthOfASecondWhatItHasUnderstood() async throws {
    let fixture = Fixture(), panel = fixture.panel, clock = ContinuousClock()
    fixture.state.heard = "Open Notes and write"
    // The other tests run on the same thread, so the best of some tries counts.
    var times: [Duration] = []
    for _ in 1...8 {
        try await fixture.wait { panel.orbView.orb.face == .open }
        try await fixture.settle(.milliseconds(50))
        let said = clock.now
        fixture.state.doing = "Opening Notes"
        try await fixture.wait { panel.orbView.orb.face == .works && fixture.names.contains("Opening Notes") }
        times.append(clock.now - said)
        fixture.state.doing = ""
    }
    #expect(times.min()! < .milliseconds(100), "\(times)")
}

@MainActor @Test func thePupilIsSmallAgainAfterALoudWord() async throws {
    let fixture = Fixture(), orb = fixture.panel.orbView
    try await fixture.wait { orb.orb.face == .open }
    fixture.state.level = 0.9
    try await fixture.wait { orb.loudness == 1 }
    fixture.state.level = 0.4
    fixture.state.level = 0
    try await fixture.wait { orb.loudness == 0 }
}

@MainActor @Test func captionsCanBeSwitchedOff() async throws {
    let fixture = Fixture(), panel = fixture.panel
    try fixture.choose("Captions")
    fixture.state.mode = .speaking
    fixture.state.reply = "This is a map. "
    try await fixture.settle()
    #expect(!panel.caption.isThere)
    #expect(panel.menu().item(withTitle: "Captions")?.state == .off)

    let next = BarModel(state: fixture.state, actions: fixture.log, settings: fixture.defaults)
    #expect(!next.showsCaptions)
    try fixture.choose("Captions")
    try await fixture.settle()
    #expect(panel.caption.isThere)
    // Whoever clicks there means what is behind it.
    #expect(panel.caption.window.ignoresMouseEvents)
    #expect(panel.pieces.filter(\.window.ignoresMouseEvents).count == 1)
}

@MainActor @Test func whatHasGoneIsGoneForVoiceOverToo() async throws {
    let fixture = Fixture(), pill = fixture.panel.pill
    fixture.state.mode = .thinking
    try await fixture.wait { fixture.names.contains("Stop") }
    fixture.state.mode = .listening
    try await fixture.wait { !pill.isThere && !fixture.panel.model.isNews }
    #expect(fixture.names == ["Mute"])
}

// MARK: The person's hand

@MainActor @Test func aClickMutesAtOnceAndUnmutesAfterAMoment() async throws {
    let fixture = Fixture(), model = fixture.panel.model
    model.click(1, within: 0.05)
    #expect(fixture.log.calls == ["microphone"])
    (fixture.state.mode, fixture.state.hears) = (.muted, false)
    model.click(1, within: 0.05)
    #expect(fixture.log.calls == ["microphone"])
    try await fixture.wait { fixture.log.calls == ["microphone", "microphone"] }
}

@MainActor @Test func whoeverIsMutedStaysMutedWhenTheyWantToType() async throws {
    let fixture = Fixture(), model = fixture.panel.model
    (fixture.state.mode, fixture.state.hears) = (.muted, false)
    model.click(1, within: 0.05)
    model.click(2, within: 0.05)
    try await Task.sleep(for: .milliseconds(150))
    #expect(fixture.log.calls == [])
    #expect(model.typing)
}

@MainActor @Test func whoeverIsHeardIsStillHeardAfterTwoClicks() async throws {
    let fixture = Fixture(), model = fixture.panel.model
    model.click(1, within: 0.05)
    (fixture.state.mode, fixture.state.hears) = (.muted, false)
    model.click(2, within: 0.05)
    #expect(fixture.log.calls == ["microphone", "microphone"])
    #expect(model.typing)
}

@MainActor @Test func itCanBeDraggedAndRemembersItsPlace() {
    let fixture = Fixture(), panel = fixture.panel
    let start = panel.orb
    panel.drag(to: CGPoint(x: start.minX + 20, y: start.minY + 20))
    panel.drag(to: CGPoint(x: start.minX + 120, y: start.minY - 180))
    panel.drop()
    #expect(panel.orb.origin == CGPoint(x: start.minX + 100, y: start.minY - 200))
    #expect(panel.window.frame == panel.orb.insetBy(dx: -8, dy: -8))

    let next = BarPanel(state: fixture.state, actions: fixture.log, defaults: fixture.defaults)
    next.prepare()
    #expect(next.orb == panel.orb)
    next.goHome()
    #expect(next.orb == start)
    let third = BarPanel(state: fixture.state, actions: fixture.log, defaults: fixture.defaults)
    third.prepare()
    #expect(third.orb == start)
}

@MainActor @Test func onlyTheRoundPartTakesClicks() {
    let orb = OrbView()
    #expect(orb.hitTest(CGPoint(x: 30, y: 30)) === orb)
    #expect(orb.hitTest(CGPoint(x: 9, y: 30)) === orb)
    #expect(orb.hitTest(CGPoint(x: 11, y: 11)) == nil)
}

@MainActor @Test func itNeverTakesTheKeyboardByItself() {
    let panel = Fixture().panel
    for window in [panel.window] + panel.pieces.map(\.window) {
        // This one is only there when the person wants to type.
        #expect(window.canBecomeKey == (window === panel.field.window))
        #expect(!window.canBecomeMain)
        #expect(window.styleMask.contains(.nonactivatingPanel))
        #expect(window.collectionBehavior.isSuperset(of: [.canJoinAllSpaces, .fullScreenAuxiliary]))
        #expect(window.level == .statusBar)
    }
}

@MainActor private func type(_ fixture: Fixture, _ text: String) async throws -> NSTextView {
    let window = fixture.panel.field.window
    fixture.panel.model.typing = true
    try await fixture.wait { window.firstResponder is NSTextView }
    let field = try #require(window.firstResponder as? NSTextView)
    field.insertText(text, replacementRange: NSRange(location: 0, length: field.string.utf16.count))
    try await Task.sleep(for: .milliseconds(50))
    return field
}

@MainActor @Test func theFieldClosesOnEscapeAndSendsOnReturn() async throws {
    let fixture = Fixture(), model = fixture.panel.model
    for (key, calls) in [(#selector(NSResponder.cancelOperation), []), (#selector(NSResponder.insertNewline), ["send What is this?"])] {
        try await type(fixture, "What is this?").doCommand(by: key)
        try await fixture.settle()
        #expect(fixture.log.calls == calls)
        #expect(!model.typing)
        #expect(!fixture.panel.field.isThere)
    }
}

@MainActor @Test func aDraftDoesNotTakeTheKeyboardBack() async throws {
    let fixture = Fixture(), panel = fixture.panel
    var given = 0
    panel.giveKeyboard = { _ in given += 1 }
    _ = try await type(fixture, "What is")
    #expect(given == 1)
    // The person goes on in another app, and the AI does this and that.
    for doing in ["Clicking", "Typing", ""] {
        fixture.state.doing = doing
        try await fixture.wait { panel.pill.isThere == !doing.isEmpty || panel.model.isNews }
        try await fixture.settle(.milliseconds(60))
    }
    #expect(panel.field.isThere)
    #expect(given == 1)
    try fixture.choose("Type instead")
    #expect(given == 2)
}

@MainActor @Test func escapeTwiceStops() async throws {
    let fixture = Fixture(), model = fixture.panel.model
    fixture.state.mode = .thinking
    let field = try await type(fixture, "")
    field.doCommand(by: #selector(NSResponder.cancelOperation))
    #expect(fixture.log.calls == [])
    field.doCommand(by: #selector(NSResponder.cancelOperation))
    #expect(fixture.log.calls == ["stop"])
    #expect(!model.typing)

    // One alone only closes it.
    model.typing = true
    model.escape(within: .milliseconds(30))
    try await fixture.wait { !model.typing }
    #expect(fixture.log.calls == ["stop"])
}

// MARK: Work without asking

@MainActor @Test func workingWithoutAskingIsExplainedOnce() async throws {
    let fixture = Fixture(), state = fixture.state, panel = fixture.panel
    try fixture.choose("Work without asking")
    try await fixture.settle(.milliseconds(200))
    #expect(fixture.names.contains { $0.hasSuffix("Anyone your microphone hears can give it orders.") })
    // A click right now was meant for what was there before.
    try fixture.press("Turn on")
    #expect(fixture.log.calls == [])

    try await fixture.settle(.milliseconds(800))
    try fixture.press("Cancel")
    #expect(fixture.log.calls == [])
    try fixture.choose("Work without asking")
    try await fixture.settle(.milliseconds(900))
    try fixture.press("Turn on")
    #expect(fixture.log.calls == ["alone true"])
    state.worksAlone = true
    try await fixture.settle()
    #expect(!panel.card.isThere)
    #expect(panel.orbView.orb.isAlone)
    #expect(panel.menu().item(withTitle: "Work without asking")?.state == .on)

    // Off with one click, and on again with one click, now that the owner knows it.
    try fixture.choose("Work without asking")
    state.worksAlone = false
    try fixture.choose("Work without asking")
    #expect(fixture.log.calls == ["alone true", "alone false", "alone true"])
}

@MainActor @Test func nothingIsAskedWhileItWorksWithoutAsking() async throws {
    let fixture = Fixture(), state = fixture.state
    state.worksAlone = true
    (state.question, state.mode) = (.init(id: "7", text: "Delete it?"), .asking)
    try await fixture.settle()
    #expect(!fixture.panel.card.isThere)
    #expect(fixture.panel.orbView.orb.face == .works)
    // What it cannot do is still said.
    (state.question, state.problem) = (nil, "No connection")
    try await fixture.settle()
    #expect(fixture.names.contains("No connection"))
}

/// A program with the name of Eyeline that only waits. It is made once and then stays: the checker of macOS 27.3 (syspolicyd)
/// crashes when a program is gone before it has read its signature, and then no app starts for a while.
func eyelineStandIn() throws -> URL {
    let folder = URL(filePath: #filePath).appending(path: "../../../.build/stand-in").standardizedFileURL
    let program = folder.appending(path: "eyeline")
    if FileManager.default.isExecutableFile(atPath: program.path(percentEncoded: false)) { return program }
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    let source = folder.appending(path: "wait.c")
    try "#include <unistd.h>\nint main(void) { sleep(20); return 0; }\n".write(to: source, atomically: true, encoding: .utf8)
    let clang = try Process.run(
        URL(filePath: "/usr/bin/clang"), arguments: ["-o", program.path(percentEncoded: false), source.path(percentEncoded: false)])
    clang.waitUntilExit()
    try #require(clang.terminationStatus == 0)
    return program
}

/// Eyeline's own clicks must not press Allow or Turn on. Here a program with its name stands in for it.
@MainActor @Test func theAICannotClickOnTheBar() throws {
    let eyeline = try Process.run(eyelineStandIn(), arguments: [])
    defer { eyeline.terminate() }

    final class Target: NSView {
        var keys = 0
        override func keyDown(with event: NSEvent) { keys += 1 }
        override var acceptsFirstResponder: Bool { true }
    }
    _ = NSApplication.shared
    let target = Target(frame: CGRect(x: 0, y: 0, width: 60, height: 60)), window = FloatingPanel("Test", target, types: true)
    window.makeFirstResponder(target)
    for (source, keys) in [(0, 1), (getpid(), 2), (eyeline.processIdentifier, 2)] {
        // A window that is not on the screen gets keys, but no clicks. Both come the same way.
        let key = try #require(CGEvent(keyboardEventSource: nil, virtualKey: 0, keyDown: true))
        key.setIntegerValueField(.eventSourceUnixProcessID, value: Int64(source))
        let event = try #require(NSEvent(cgEvent: key))
        #expect(isByEyeline(event) == (source == eyeline.processIdentifier))
        window.sendEvent(event)
        #expect(target.keys == keys)
    }
}
