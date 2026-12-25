import Foundation
import Testing
@testable import BarCore

/// "Click this", while a camera follows their eyes.
private let archive = Thing(id: 7, role: "button", label: "Archive", x: 200, y: 10, w: 80, h: 20)
private let page = Things(app: "Mail", elements: [archive, Thing(id: 8, role: "button", label: "Reply", x: 400, y: 10, w: 80, h: 20)])

private func clicks(_ text: String, _ moment: Moment = .over, looksAt: Thing? = archive) -> [Int] {
    var reflexes = Reflexes(apps: Apps(["Mail"]), things: page)
    reflexes.lookedAt = looksAt
    return reflexes.read(text, moment).steps.compactMap { if case .click(let thing) = $0.reflex.deed { thing.id } else { nil } }
}

@Test(arguments: ["Click", "click this", "Click that.", "press it", "tap here", "click on this one, please", "click it now"])
func whatTheyLookAtIsClicked(_ text: String) {
    #expect(clicks(text) == [7])
    #expect(clicks(text, looksAt: nil) == [], "without a camera nobody knows what is meant")
}

@Test func aNameStillCountsMoreThanTheEyes() {
    #expect(clicks("click Reply") == [8])
    #expect(clicks("click the Reply button") == [8])
}

@Test func anotherSentenceIsNotAClick() {
    #expect(clicks("click this and then write a letter to Kim") == [])
    #expect(clicks("this is nice") == [])
    #expect(clicks("Click", .speaking) == [], "more may come")
}

@Test func whatCannotBeTakenBackIsNotClickedByEyesAlone() {
    for label in ["Delete", "Send", "Pay now", "Delete draft"] {
        #expect(clicks("click this", looksAt: Thing(id: 9, role: "button", label: label)) == [], "\(label)")
    }
}

@MainActor @Test func theAIHearsWhatTheyLookAt() async {
    let hands = FakeHands(), reactions = Reactions(hands)
    #expect(await reactions.controls(for: "What is this?") == "")
    reactions.lookedAt = { archive }
    let told = await reactions.controls(for: "What is this?")
    #expect(told.contains("7 button \"Archive\""), "\(told)")
    #expect(await reactions.controls(for: "What time is it now in Lisbon") == "", "nothing is meant there")
}
