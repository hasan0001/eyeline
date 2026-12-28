import Foundation
import Testing

@testable import BarCore

private func thing(_ label: String, _ role: String = "button", id: Int, enabled: Bool = true) -> Thing {
    Thing(id: id, role: role, label: label, x: Double(id) * 100, y: 10, w: 80, h: 20, enabled: enabled)
}
private let invoices = thing("Invoices", "row", id: 1), dark = thing("Dark", "radio", id: 2), light = thing("Light", "radio", id: 3)
private let desk = Things(app: "Finder", elements: [invoices, dark, light, thing("Delete", id: 4), thing("Sort", "menu", id: 5)])

extension Bar {
    /// Said to the AI, which does this and says so.
    fileprivate func teach(_ said: String, _ did: [Handled], doing: String = "Clicking", reply: String = "Done.") async {
        hands.used = did
        await hear(.said(said))
        think(.doing(doing), .saying(reply), .done)
        await rest()
    }
    /// They talk about something else, so what came before was right.
    fileprivate func goOn() async {
        hands.used = []
        for said in ["How late is it?", "Thanks a lot"] {
            await hear(.said(said))
            think(.saying("Yes."), .done)
        }
        await rest()
    }
    fileprivate func say(_ text: String) async -> (clicked: [Deed], told: Int) {
        let (deeds, told) = (hands.did.count, mind.told.count)
        hands.used = []
        ears.onFlow?(.begins)
        await pause(after: text)
        await hear(.said(text + "."))
        await rest()
        return (Array(hands.did.dropFirst(deeds)), mind.told.count - told)
    }
}

private func clicked(_ thing: Thing, _ app: String = "Finder", worked: Bool = true) -> Handled {
    Handled("click", app: app, role: thing.role, label: thing.label, worked: worked)
}

/// What the AI has done for some words is done at once the next time.
@MainActor @Suite(.serialized) struct HabitsTests {
    private let bills = "Open the folder with the invoices", black = "Make everything black please"

    private func bar(_ file: URL? = nil) async -> Bar {
        let bar = await Bar(habits: file)
        bar.hands.things = desk
        return bar
    }

    @Test func theSameWordsNeedNoAIWhenTheyNameTheThing() async {
        let bar = await bar()
        await bar.teach(bills, [clicked(invoices)])
        #expect(bar.hands.did.isEmpty && bar.mind.told.count == 1)
        await bar.goOn()
        let told = bar.mind.told.count
        bar.ears.onHeard?(.words("Eyeline, open the folder with the invoices"))
        await bar.rest()
        #expect(bar.hands.did.isEmpty, "they still speak")
        bar.ears.onFlow?(.breath("Eyeline, open the folder with the invoices"))
        await bar.rest()
        #expect(bar.hands.did.isEmpty, "they may only be breathing")
        bar.ears.onFlow?(.pause("Eyeline, open the folder with the invoices"))
        await bar.rest()
        #expect(bar.hands.did == [.click(invoices)] && bar.state.doing == "Clicking Invoices")
        await bar.hear(.said("Eyeline, open the folder with the invoices, please."))
        #expect(bar.mind.told.count == told)
        await bar.hear(.said("What is in there?"))
        #expect(bar.mind.told.last?.text.contains("done for me without you: clicked “Invoices”") == true)
    }

    @Test func otherWordsHaveToBeRightTwice() async {
        let bar = await bar()
        await bar.teach(black, [clicked(dark)])
        await bar.goOn()
        var next = await bar.say(black)
        #expect(next.clicked.isEmpty && next.told == 1)
        bar.hands.used = [clicked(dark)]
        bar.think(.doing("Clicking"), .done)
        await bar.rest()
        await bar.goOn()
        next = await bar.say("Can you make everything black?")
        #expect(next.clicked == [.click(dark)] && next.told == 0)
    }

    @Test func itIsLeftToTheAIWhenTheThingIsNotThereOnceAndUsable() async {
        let bar = await bar()
        await bar.teach(bills, [clicked(invoices)])
        await bar.goOn()
        for (why, app, things) in [
            ("another app", "Mail", [invoices]), ("two with this label", "Finder", [invoices, thing("Invoices", "row", id: 9)]),
            ("a label that has changed", "Finder", [thing("Invoices 2027", "row", id: 1)]), ("another role", "Finder", [thing("Invoices", "tab", id: 1)]),
            ("greyed out", "Finder", [thing("Invoices", "row", id: 1, enabled: false)]),
        ] {
            bar.hands.things = Things(app: app, elements: things)
            let next = await bar.say(bills)
            #expect(next.clicked.isEmpty && next.told == 1, "\(why)")
            #expect(bar.mind.told.last?.text.contains("did not work") == false, "\(why): it is told nothing wrong")
            bar.think(.saying("Yes."), .done)
        }
        bar.hands.things = desk
        #expect(await bar.say(bills).clicked == [.click(invoices)])
    }

    @Test(arguments: ["No, not that", "Undo that", "Wrong one", "Stop"]) func aCorrectionLeavesNothing(_ correction: String) async {
        let bar = await bar()
        await bar.teach(bills, [clicked(invoices)])
        await bar.hear(.said(correction))
        bar.think(.saying("Sorry."), .done)
        await bar.goOn()
        #expect(await bar.say(bills).clicked.isEmpty)
    }

    @Test(arguments: ["No, not that", "Undo that", "Stop"]) func aCorrectionAfterItWasUsedForgetsIt(_ correction: String) async {
        let bar = await bar()
        await bar.teach(bills, [clicked(invoices)])
        await bar.goOn()
        #expect(await bar.say(bills).clicked == [.click(invoices)] && bar.talk.hasLearnt)
        await bar.hear(.said(correction))
        #expect(!bar.talk.hasLearnt)
        bar.think(.done)
        #expect(await bar.say(bills).clicked.isEmpty)
    }

    @Test func otherWordsForTheSameThingAreACorrectionToo() async {
        let bar = await bar()
        await bar.teach(bills, [clicked(invoices)])
        await bar.teach("Show me all the pictures", [clicked(invoices)])
        await bar.goOn()
        #expect(await bar.say(bills).clicked.isEmpty)
    }

    @Test(arguments: [
        "Open that folder with the invoices", "Open the last invoices", "Show him the invoices", "Open the invoices from today", "Open the first invoices",
        "What is in the invoices", "Where are the invoices", "Is the invoices folder full?", "Delete the invoices", "Send the invoices", "Invoices",
    ]) func nothingIsLearntFromWhatDependsOnTheMomentOrAsksOrIsDangerous(_ said: String) async {
        let bar = await bar()
        for _ in 0..<2 {
            await bar.teach(said, [clicked(invoices)])
            await bar.goOn()
        }
        #expect(!bar.talk.hasLearnt)
    }

    @Test func nothingIsLearntFromWhatIsMoreThanAClickOrTwo() async {
        let bar = await bar(), click = clicked(invoices)
        for did in [
            [], [clicked(thing("Delete", id: 4))], [clicked(thing("Password", "field", id: 6))], [Handled("click", app: "Finder")], [Handled("type", app: "Finder")],
            [click, Handled("type", app: "Finder")], [clicked(invoices, worked: false)], [click, click], [click, clicked(dark), clicked(light)],
            [click, clicked(dark, "Mail")], [clicked(invoices, "1Password")], [clicked(invoices, "Passwörter")],
            [clicked(invoices, "Schlüsselbundverwaltung")], [Handled("key", app: "Finder", key: "w", modifiers: ["meta"])],
            [Handled("key", app: "Finder", key: "enter")], [Handled("key", app: "Finder", key: "a")], [Handled("open", app: "Finder"), click],
        ] {
            await bar.teach(bills, did)
            await bar.goOn()
            #expect(!bar.talk.hasLearnt, "\(did)")
        }
        await bar.teach(bills, [click], doing: "Running a command")
        await bar.teach(bills, [click], reply: "Do you mean these?")
        await bar.teach(bills, [click], reply: "Sorry, I could not find it.")
        await bar.goOn()
        #expect(!bar.talk.hasLearnt)
    }

    @Test func aCorrectionWhileTheAIStillSpeaksCountsToo() async {
        let bar = await bar()
        bar.hands.used = [clicked(invoices)]
        await bar.hear(.said(bills))
        bar.think(.doing("Clicking"), .saying("Here are"))
        // It is still on its way to the AI when the answer ends.
        bar.screen.delay = .milliseconds(60)
        bar.ears.onHeard?(.said("No, not that"))
        await bar.rest()
        bar.think(.done)
        try? await Task.sleep(for: .milliseconds(80))
        bar.hands.used = []
        bar.think(.saying("Sorry."), .done)
        await bar.goOn()
        #expect(!bar.talk.hasLearnt)
    }

    @Test func whatIsSaidIntoItsWorkTeachesNothing() async {
        let bar = await bar()
        bar.hands.used = [clicked(invoices)]
        await bar.hear(.said("Make the sidebar wider"))
        bar.think(.doing("Clicking"))
        await bar.hear(.said(bills))
        bar.think(.doing("Clicking"), .done)
        await bar.goOn()
        #expect(!bar.talk.hasLearnt)
    }

    @Test func itWaitsWhenTheWordsCanGoOn() async {
        let bar = await bar()
        await bar.teach("Show the invoices", [clicked(invoices)])
        await bar.teach("Show the invoices in dark", [clicked(dark)])
        await bar.goOn()
        await bar.pause(after: "Show the invoices")
        #expect(bar.hands.did.isEmpty)
        await bar.hear(.said("Show the invoices."))
        #expect(bar.hands.did == [.click(invoices)])
    }

    @Test func theAIDoesTheRestOfALongerSentence() async {
        let bar = await bar()
        await bar.teach(bills, [clicked(invoices)])
        await bar.goOn()
        let told = bar.mind.told.count
        bar.ears.onFlow?(.pause(bills))
        await bar.rest()
        await bar.hear(.words(bills + " and count"), .said(bills + " and count them."))
        #expect(bar.hands.did == [.click(invoices)] && bar.mind.told.count == told + 1)
        #expect(bar.mind.told.last?.text.contains("Already done of this: clicked “Invoices”") == true)
    }

    @Test func aMenuAndWhatIsInIt() async {
        let sort = thing("Sort", "menu", id: 5), size = thing("Size", "menuitem", id: 7), said = "Put the biggest files on the top, by size"
        let bar = await bar()
        await bar.teach(said, [clicked(sort), clicked(size)])
        await bar.goOn()
        bar.hands.onAct = { deed in
            if deed == .click(sort) { bar.hands.things = Things(app: "Finder", elements: desk.elements + [size]) }
        }
        #expect(await bar.say(said).clicked == [.click(sort), .click(size)])

        bar.hands.onAct = nil
        bar.hands.things = desk
        await bar.pause(after: said)
        try? await Task.sleep(for: .seconds(1.7))
        await bar.hear(.said(said))
        let told = bar.mind.told.last?.text ?? ""
        #expect(told.contains("Already done of this: clicked “Sort”") && told.contains("Clicking Size did not work") && !told.contains("Clicking Sort"), "\(told)")
        #expect(bar.talk.hasLearnt == false)
    }

    @Test func aShortcutIsLearntToo() async {
        let bar = await bar()
        await bar.teach("Look for something on the page", [Handled("key", app: "Finder", key: "f", modifiers: ["meta"])], doing: "Pressing keys")
        await bar.goOn()
        await bar.teach("Look for something on the page", [Handled("key", app: "Finder", key: "f", modifiers: ["meta"])], doing: "Pressing keys")
        await bar.goOn()
        #expect(await bar.say("Look for something on the page").clicked == [.key("f", ["meta"])])
    }

    @Test func itIsKeptForThePersonAloneUntilTheyWantItForgotten() async throws {
        let folder = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString), file = folder.appending(path: "habits.json")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let first = await bar(file)
        await first.teach(bills, [clicked(invoices)])
        #expect(!FileManager.default.fileExists(atPath: file.path), "it can still be corrected")
        await first.goOn()
        let rights = try FileManager.default.attributesOfItem(atPath: file.path)[.posixPermissions] as? Int
        #expect(rights == 0o600)
        let kept = try JSONSerialization.jsonObject(with: Data(contentsOf: file)) as? [[String: Any]]
        #expect(Set(kept?.first?.keys.map(\.self) ?? []) == ["words", "app", "steps", "sure"])

        let second = await bar(file)
        #expect(await second.say(bills).clicked == [.click(invoices)])
        second.talk.forgetHabits()
        #expect(!second.talk.hasLearnt && second.state.reply.contains("forgotten"))
        #expect(await bar(file).talk.hasLearnt == false)
    }

    @Test func theOldestUnusedGoFirst() {
        let habits = Habits(correctable: .zero, most: 5), one = NSObject()
        func said(_ n: Int) -> String { "Open the invoices of number \(n)" }
        for n in 0..<5 { habits.learn(said(n), [clicked(invoices)], by: one) }
        habits.hear("Fine", nil)
        #expect(habits.all.count == 5)
        habits.used(habits.known(said(0))[0], by: one)
        habits.learn(said(5), [clicked(invoices)], by: one)
        habits.hear("Fine", nil)
        #expect(habits.all.count == 5 && habits.known(said(1)).isEmpty && !habits.known(said(0)).isEmpty && !habits.known(said(5)).isEmpty)
    }

    @Test func halfAMinuteWithoutACorrectionIsEnough() async throws {
        let habits = Habits(correctable: .milliseconds(40)), one = NSObject()
        habits.learn(bills, [clicked(invoices)], by: one)
        #expect(habits.all.isEmpty)
        try await Task.sleep(for: .milliseconds(120))
        #expect(habits.all.count == 1)
    }

    @Test(arguments: [
        ("Okay, could you open the folder with invoices for me, please?", true), ("Hey Eyeline, just open the folder with the invoices now", true),
        ("Open the pholder with the invoices", true), ("Open a folder with the invoices", true), ("Open the folder with the invoice", false),
        ("Close the folder with the invoices", false), ("Open the folder without the invoices", false), ("Open the folders with the invoices", false),
    ]) func theSameWordsAreTheSameWithoutPolitenessAndSpelling(_ said: String, _ isSame: Bool) throws {
        let known = try #require(Habits.phrase("Open the folder with the invoices"))
        #expect(Habits.phrase(said).map { Habits.isSame($0, known) } ?? false == isSame)
    }

    @Test(arguments: [
        ("Open the chat with Maria", "Open the chat with Marya"), ("Go to page 2", "Go to page 3"), ("Go to page two", "Go to page ten"),
        ("Take the grey lamp", "Take the green lamp"), ("Go to the week in June", "Go to the week in July"), ("Turn the sound on", "Turn the sound off"),
        ("Open the left panel", "Open the right panel"), ("Make the light mode", "Make the dark mode"),
    ]) func aNameANumberAColourAMonthOrAnOppositeIsNeverASlip(_ one: String, _ other: String) throws {
        let (a, b) = (try #require(Habits.phrase(one)), try #require(Habits.phrase(other)))
        #expect(Habits.isSame(a, a) && !Habits.isSame(a, b) && !Habits.isSame(b, a))
    }
}
