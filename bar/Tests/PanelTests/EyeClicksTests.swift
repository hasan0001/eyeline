import AppKit
import BarCore
import SwiftUI
import Testing
@testable import Gaze
@testable import Panel

/// A window with things in it, eyes that say where they are, and what gets clicked. Nothing comes onto the screen.
@MainActor private final class Desk {
    let gaze = Gaze(), clicks: EyeClicks
    var things: Things?, pressed: [String] = [], reads = 0
    static let screen = CGRect(x: 0, y: 0, width: 1920, height: 1080)

    /// `x` and `y`: the middle, in points of the screen. The list of the engine counts in a picture of 1280 x 720.
    init(_ all: [(label: String, x: Double, y: Double)]) {
        things = Things(app: "Mail", elements: all.enumerated().map {
            Thing(id: 100 + $0.offset, role: "button", label: $0.element.label, x: $0.element.x / 1.5, y: $0.element.y / 1.5, w: 60, h: 20)
        }, picture: .init(w: 1280, h: 720))
        var here: (() -> Desk?)?
        clicks = EyeClicks(
            gaze: gaze, screen: { Self.screen }, look: { here?()?.reads += 1; return here?()?.things },
            isRisky: Conversation.isRisky, press: { here?()?.pressed.append($0.label) })
        clicks.shows = false
        here = { [weak self] in self }
    }

    func looks(_ x: Double, _ y: Double) { gaze.onLook?([x / 1920, y / 1080]) }
    func blinks(_ x: Double, _ y: Double) async {
        gaze.onClick?([x / 1920, y / 1080])
        for _ in 0..<20 { await Task.yield() }
        try? await Task.sleep(for: .milliseconds(20))
    }
    func settles() async { try? await Task.sleep(for: .milliseconds(30)) }
}

@MainActor @Test func whatTheEyesRestOnIsMarked() async {
    let desk = Desk([("Archive", 300, 300), ("Reply", 1200, 700)])
    desk.looks(330, 340)
    await desk.settles()
    desk.looks(330, 340)
    #expect(desk.clicks.marked?.label == "Archive")
    desk.looks(1180, 690)
    #expect(desk.clicks.marked?.label == "Reply")
    desk.looks(700, 60)
    #expect(desk.clicks.marked == nil)
    #expect(desk.reads == 1, "the app in front is not asked with every picture of the camera")
}

@MainActor @Test func aBlinkClicksTheOnlyThingThatCanBeMeant() async {
    let desk = Desk([("Archive", 300, 300), ("Reply", 1200, 700)])
    await desk.blinks(340, 330)
    #expect(desk.pressed == ["Archive"])
    await desk.blinks(700, 60)
    #expect(desk.pressed == ["Archive"], "nothing is there")
}

@MainActor @Test func severalAreShownLargeAndASecondBlinkChooses() async throws {
    let desk = Desk([("Bold", 300, 300), ("Italic", 340, 300), ("Underline", 380, 300), ("Reply", 1200, 700)])
    await desk.blinks(345, 310)
    #expect(desk.pressed == [])
    let choice = try #require(desk.clicks.choice), number = try #require(choice.labels.firstIndex(of: "Underline"))
    #expect(Set(choice.labels) == ["Bold", "Italic", "Underline"])
    let place = choice.frames[number]
    // A webcam is beside it by a good deal.
    desk.looks(place.midX + 40, place.midY - 50)
    #expect(choice.lit == number)
    await desk.blinks(place.midX + 40, place.midY - 50)
    #expect(desk.pressed == ["Underline"] && desk.clicks.choice == nil)
}

@MainActor @Test func whatIsHardToTakeBackNeedsTwoBlinks() async throws {
    let desk = Desk([("Delete", 300, 300)])
    await desk.blinks(300, 300)
    #expect(desk.pressed == [])
    let choice = try #require(desk.clicks.choice)
    #expect(choice.labels == ["Delete"])
    // Looking away and blinking leaves it.
    await desk.blinks(100, 1000)
    #expect(desk.clicks.choice == nil && desk.pressed == [])
    await desk.blinks(300, 300)
    await desk.blinks(960, 540)
    #expect(desk.pressed == ["Delete"])
}

@MainActor @Test func whatHasGoneMeanwhileIsNotClicked() async {
    let desk = Desk([("Archive", 300, 300)])
    desk.looks(300, 300)
    await desk.settles()
    desk.things = Things(app: "Mail", elements: [], picture: .init(w: 1280, h: 720))
    await desk.blinks(300, 300)
    #expect(desk.pressed == [])
}

@MainActor @Test func theLargeChoicesFitOnEveryScreen() {
    for size in [CGSize(width: 1920, height: 1080), CGSize(width: 1280, height: 800), CGSize(width: 1470, height: 956), CGSize(width: 3440, height: 1440)] {
        for count in 1...6 {
            let all = GazeChoice.places(count, on: size, reach: 0.12 * size.height), screen = CGRect(origin: .zero, size: size)
            #expect(all.count == count && all.allSatisfy { screen.insetBy(dx: 40, dy: 60).contains($0) }, "\(count) on \(size)")
            for (a, one) in all.enumerated() { for other in all.dropFirst(a + 1) { #expect(!one.intersects(other)) } }
        }
    }
}

@MainActor @Test func theResultIsToldInPlainWords() {
    let model = LessonModel(gaze: Gaze(), high: 30)
    #expect(model.far(0.07) == "within about 2 cm")
    #expect(LessonModel(gaze: Gaze(), high: nil).far(0.07) == "within about 7 % of the screen's height")
}

/// To be looked at: `EYELINE_LOOKS=folder swift test --filter theNewScreens`.
@MainActor @Test(.enabled(if: ProcessInfo.processInfo.environment["EYELINE_LOOKS"] != nil)) func theNewScreens() async throws {
    let folder = URL(filePath: ProcessInfo.processInfo.environment["EYELINE_LOOKS"]!), size = CGSize(width: 1280, height: 720)
    func save(_ name: String, _ view: some View) async throws {
        let image = try await Offscreen.image(view, size)
        try NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:])!.write(to: folder.appending(path: name + ".png"))
    }
    let gaze = Gaze(), model = LessonModel(gaze: gaze, high: 30)
    for (name, look) in [("1-intro-light", NSAppearance.Name.aqua), ("1-intro-dark", .darkAqua)] {
        let image = try await Offscreen.image(IntroView(model: model), IntroView.size, look)
        try NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:])!.write(to: folder.appending(path: name + ".png"))
    }
    gaze.pretend()
    (model.turn, gaze.lesson) = (gaze.turn, Lesson(aspect: 16 / 9))
    try await save("2-dot", LessonView(model: model))
    for (name, verdict, error) in [("3-good", Lesson.Verdict.good, 0.07), ("4-rough", .rough, 0.13), ("5-poor", .poor, 0.3)] {
        let says = LessonModel.says(verdict, model.far(error))
        print(name, says.title, "|", says.text)
    }
    let labels = ["Bold", "Italic", "Underline", "Insert a link", "Numbered list"], choice = GazeChoice.Model()
    choice.lit = 2
    try await save("6-choice", ChoiceView(labels: labels, frames: GazeChoice.places(5, on: size, reach: 80), model: choice, click: { _ in }, leave: {}).background(.white))
}

@MainActor @Test func clickingWithTheEyesIsOffUntilSomebodyWantsIt() throws {
    let clicks = EyeClicks(gaze: Gaze(), look: { nil }, isRisky: { _ in false }, press: { _ in })
    #expect(!clicks.isOn && clicks.gaze.state == .off && clicks.marked == nil)
    #expect(!clicks.mark.window.isVisible)
}
