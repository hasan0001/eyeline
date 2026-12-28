import Foundation
import Testing

@testable import BarCore

/// The AI gets what can be used in the app that the sentence names, also when another one is in front.
@MainActor struct NamedAppTests {
    private func bar() async -> Bar {
        let bar = await Bar()
        bar.hands.apps = ["Notes", "Slack", "Mail", "Chat", "Studio", "1Password 7", "Passwords", "Figma"]
        bar.hands.things = Things(app: "Mail", elements: [Thing(id: 1, role: "button", label: "Archive")])
        bar.hands.others["Chat"] = Things(app: "Chat", elements: [
            Thing(id: 12, role: "button", label: "Send"), Thing(id: 13, role: "field", label: "To"), Thing(id: 14, role: "button", label: "Old", enabled: false),
            Thing(id: 15, role: "button", label: ""), Thing(id: 16, role: "row", label: String(repeating: "a", count: 60)),
        ])
        return bar
    }
    private let inChat = "\n(And in Chat, which is not in front: 12 button \"Send\" | 13 field \"To\" | 16 row \"\(String(repeating: "a", count: 50))\". With these name app \"Chat\".)"

    @Test func theAINeedsNoLookAtTheAppThatTheyName() async {
        let bar = await bar()
        await bar.hear(.said("Go to Chat and write to Kim."))
        let told = bar.mind.told[0].text
        #expect(told.contains("app \"Mail\", by the number to give as element: 1 button \"Archive\"") && told.hasSuffix(inChat), "\(told)")
        #expect(bar.hands.looked == ["Chat"])

        // The question before the end of the sentence has it too.
        let early = await self.bar()
        early.mind.canHold = true
        await early.pause(after: "Write to Kim in Chat")
        #expect(early.mind.isHolding && early.mind.told[0].text.hasSuffix(inChat))
        // And when the app in front tells nothing.
        let alone = await self.bar()
        alone.hands.things = nil
        await alone.hear(.said("Write to Kim in Chat."))
        #expect(alone.mind.told[0].text == "Write to Kim in Chat." + inChat)
    }

    /// The AI has worked there, and another app is in front now.
    @Test func theAIHearsWhatCanBeUsedInTheAppThatItHasUsedLast() async {
        let bar = await bar()
        bar.hands.used = [Handled("click", app: "Slack"), Handled("click", app: "Chat"), Handled("type", app: "")]
        await bar.hear(.said("Go to the last one."))
        let told = bar.mind.told[0].text
        #expect(told.contains("in front, app \"Mail\"") && told.contains("1 button \"Archive\"") && told.hasSuffix(inChat), "\(told)")
        #expect(bar.hands.looked == ["Chat"] && bar.hands.usedWithin == .seconds(120))
    }

    @Test(arguments: [
        ("the one that they name counts", "Go to the last one in Slack", ["Chat"], ["Slack"]), ("also when it is in front", "Go to the last one in Mail", ["Chat"], []),
        ("it is in front", "Go to the last one", ["Chat", "Mail"], []), ("passwords", "Go to the last one", ["Chat", "1Password 7"], []),
        ("it has used none", "Go to the last one", [], []), ("nobody asks for anything to be done", "What time is it", ["Chat"], []),
    ]) func onlyTheLastOneCounts(why: String, said: String, used: [String], looked: [String]) async {
        let bar = await bar()
        bar.hands.used = used.map { Handled("click", app: $0) }
        await bar.hear(.said(said + "."))
        #expect(bar.mind.told.count == 1 && bar.hands.looked == looked, "\(why)")
    }

    /// All of it takes no longer than the app in front may take.
    @Test func theOneThatItHasUsedLastHoldsNobodyUp() async {
        let bar = await bar(), start = ContinuousClock.now
        bar.hands.used = [Handled("click", app: "Chat")]
        (bar.hands.usedDelay, bar.hands.otherDelay) = (.milliseconds(300), .milliseconds(300))
        await bar.hear(.said("Go to the last one."))
        while bar.mind.told.isEmpty, .now - start < .seconds(3) { await bar.rest() }
        #expect(.now - start < .milliseconds(900) && bar.hands.looked == ["Chat"])
        #expect(bar.mind.told[0].text.contains("Archive") && !bar.mind.told[0].text.contains("not in front"))
    }

    /// What stands there are the names of their logins.
    @Test(arguments: ["com.1password.1password", "org.keepassxc.keepassxc", "com.apple.Passwords", "com.apple.mail"])
    func theAIHearsNothingOfWhatIsInAnAppForPasswords(front: String) async {
        let bar = await bar(), login = Thing(id: 20, role: "row", label: "My bank")
        // It has only just come to the front in the last one.
        (bar.hands.front, bar.hands.things) = (front, Things(app: "Passwords", elements: [login]))
        if front != "com.apple.mail" { bar.talk.follow { login } }
        await bar.hear(.said("Copy this one."))
        // The minds know by these words that the sentence needs no picture either.
        let note = "\n(What act can use now in the app in front is left out: that app keeps passwords.)"
        #expect(bar.mind.told.map(\.text) == ["Copy this one." + note] && bar.hands.looks == (front == "com.apple.mail" ? 1 : 0))
    }

    @Test func aLongListEndsSomewhere() async {
        let bar = await bar()
        bar.hands.others["Chat"] = Things(app: "Chat", elements: (100..<200).map { Thing(id: $0, role: "row", label: "Kim") })
        await bar.hear(.said("Write to Kim in Chat."))
        #expect(bar.mind.told[0].text.hasSuffix("| 159 row \"Kim\". With these name app \"Chat\".)"))
    }

    @Test(arguments: [
        ("the one in front", "Write to Kim in Mail", []), ("nobody asks for anything to be done", "What does Kim say in Chat", []), ("no app", "Write to Kim", []),
        ("it does not run", "Write to Kim in Slack", ["Slack"]), ("nothing to use", "Write to Kim in Studio", ["Studio"]),
        ("passwords", "Copy the one for Kim from 1Password 7", []), ("passwords", "Copy the one for Kim from Passwords", []),
    ]) func thereIsNothingToAdd(why: String, said: String, looked: [String]) async {
        let bar = await bar()
        bar.hands.others["Studio"] = Things(app: "Studio", elements: [])
        await bar.hear(.said(said + "."))
        #expect(bar.mind.told.count == 1 && !bar.mind.told[0].text.contains("not in front") && bar.hands.looked == looked, "\(why)")
    }

    /// It has come to the front meanwhile, or is called differently there.
    @Test func theSameAppIsNotToldTwice() async {
        let bar = await bar()
        bar.hands.nameInFront = nil
        bar.hands.others["Mail"] = bar.hands.things
        await bar.hear(.said("Write to Kim in Mail."))
        #expect(bar.hands.looked == ["Mail"] && !bar.mind.told[0].text.contains("not in front"))
    }

    @Test func theFirstOneThatIsNotInFrontCounts() async {
        let bar = await bar()
        await bar.hear(.said("Copy it from Mail to Chat and Slack."))
        #expect(bar.hands.looked == ["Chat"])
    }

    /// It takes as long as the app in front may take, and both are looked at at once.
    @Test func aSlowAppHoldsNobodyUp() async {
        let bar = await bar(), start = ContinuousClock.now
        bar.hands.lookDelay = .milliseconds(200)
        bar.hands.otherDelay = .seconds(5)
        bar.talk.send("Write to Kim in Chat")
        while bar.mind.told.isEmpty, .now - start < .seconds(3) { await bar.rest() }
        #expect(.now - start < .milliseconds(900) && bar.mind.told[0].text.contains("Archive") && !bar.mind.told[0].text.contains("not in front"))
    }

    @Test(arguments: [
        ("Go to Chat and open Kim", ["Chat"]), ("Start the render in Studio", ["Studio"]), ("Copy it from Slack to Chat", ["Slack", "Chat"]),
        ("Click send in Google Chrome", ["Google Chrome"]), ("Open a tab in Chrome", ["Google Chrome"]), ("Write that Slack is down", ["Slack"]),
        // Only as it is written.
        ("Open the figman file", []), ("Write to the chats", []),
        // An everyday word, unless it stands where a name does.
        ("Write down my notes", []), ("Open the mail from Tom", []), ("Delete all messages", []), ("Put milk in Notes", ["Notes"]), ("Open Mail", ["Mail"]),
        ("Go to Messages and write to Kim", ["Messages"]), ("Notes, add milk", ["Notes"]), ("Okay, notes, add milk", ["Notes"]), ("Notes add milk", []), ("Notes.", []),
    ]) func whichAppsTheyName(said: String, apps: [String]) {
        let reflexes = Reflexes(apps: Apps(["Chat", "Studio", "Slack", "Google Chrome", "Figma", "Notes", "Mail", "Messages"]))
        #expect(reflexes.appsNamed(in: said) == apps, "\(said)")
    }
}
