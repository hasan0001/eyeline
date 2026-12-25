import AppKit
import BarCore
import Foundation
import Testing
@testable import Gaze
@testable import Panel

private let usb = CameraChoice(id: "usb", name: "USB Camera", isVirtual: false)
private let phone = CameraChoice(id: "phone", name: "A phone", isVirtual: false)
private let obs = CameraChoice(id: "obs", name: "OBS Virtual Camera", isVirtual: true)

/// Cameras that only say that they are on. A real one shows eyes, and the one of OBS shows its own picture.
@MainActor private final class Desk: CameraList {
    var plugged: [CameraChoice], allows = true, takes = Duration.milliseconds(30), silent: Set<String> = []
    var on: [String] = [], shown: [String: @Sendable (FaceReading?) -> Void] = [:]
    var onChange: ((String?) -> Void)?

    init(_ plugged: [CameraChoice]) { self.plugged = plugged }

    func all() -> [CameraChoice] { plugged }
    func mayUse() async -> Bool {
        // macOS asks, and somebody has to press Allow.
        try? await Task.sleep(for: takes)
        return allows
    }
    func open(_ choice: CameraChoice, _ onReading: @escaping @Sendable (FaceReading?) -> Void) -> any Source {
        shown[choice.id] = onReading
        return Pretend(choice, self)
    }

    func plug(_ one: CameraChoice) { plugged.append(one); onChange?(nil) }
    func pull(_ one: CameraChoice) { plugged.removeAll { $0 == one }; on.removeAll { $0 == one.id }; onChange?(one.id) }
    func show(_ id: String) {
        shown[id]?(id == "obs" ? nil : FaceReading(time: CACurrentMediaTime(), left: .init(iris: .zero, open: 0.3), right: .init(iris: .zero, open: 0.3)))
    }
}

private final class Pretend: Source, @unchecked Sendable {
    let choice: CameraChoice, desk: Desk
    init(_ choice: CameraChoice, _ desk: Desk) { (self.choice, self.desk) = (choice, desk) }

    func start() async throws {
        try await MainActor.run {
            guard desk.plugged.contains(choice) else { throw CancellationError() }
            desk.on.append(choice.id)
            if !desk.silent.contains(choice.id) { desk.show(choice.id) }
        }
    }
    func stop() { Task { @MainActor in if let at = desk.on.firstIndex(of: choice.id) { desk.on.remove(at: at) } } }
    @MainActor func mirror() -> CALayer? { nil }
}

/// Any will do: these tests are about cameras.
@MainActor private let fit = GazeFit.learn(
    Lesson.dots.flatMap { dot in
        (0..<8).map { turn in
            let eye = dot * 0.1 + Double(turn) * 0.0005
            return .init(dot: dot, reading: FaceReading(time: Double(turn), left: .init(iris: eye, open: 0.3), right: .init(iris: eye, open: 0.3)))
        }
    }, aspect: 1.6)!

@MainActor private func looking(_ desk: Desk, settings: UserDefaults? = nil, file: URL? = nil) -> Looking {
    let looking = Looking(
        gaze: Gaze(list: desk), file: file ?? URL.temporaryDirectory.appending(path: "eyes-\(UUID()).json"),
        settings: settings ?? Memory(), look: { nil }, press: { _ in })
    looking.shows = false
    return looking
}

@MainActor private func pass(_ milliseconds: Int) async { try? await Task.sleep(for: .milliseconds(milliseconds)) }

/// Waits for it, since other tests draw meanwhile.
@MainActor private func comes(within seconds: Double = 5, _ it: () -> Bool) async -> Bool {
    for _ in 0..<Int(seconds * 50) where !it() { await pass(20) }
    return it()
}

@MainActor private func hint(_ looking: Looking) -> String { LessonModel(gaze: looking.gaze, high: nil).hint ?? "" }

/// This is what happened on 25 December 2026: the camera was switched off behind the open window, which then waited for ever.
@MainActor @Test func choosingItTwiceDoesNotSwitchTheCameraOffBehindTheWindow() async {
    let desk = Desk([usb]), looking = looking(desk)
    looking.menu.toggle()
    #expect(looking.lesson != nil)
    await pass(10)
    looking.menu.toggle()
    #expect(await comes { looking.gaze.state == .sees } && looking.gaze.isOn)
    looking.menu.toggle()
    looking.menu.teach()
    await pass(100)
    #expect(looking.lesson != nil && looking.gaze.isOn && desk.on == ["usb"])
    looking.lesson?.leave()
    #expect(looking.lesson == nil && !looking.gaze.isOn, "Not now switches the camera off")
    #expect(await comes { desk.on.isEmpty })
}

/// The window is of use without a camera, and goes on by itself when one is plugged in.
@MainActor @Test func theWindowWaitsForACamera() async {
    let desk = Desk([]), looking = looking(desk)
    looking.menu.toggle()
    #expect(await comes { looking.gaze.state == .noCamera })
    #expect(looking.lesson != nil && looking.gaze.isOn && hint(looking).hasPrefix("No camera is connected."))
    #expect(looking.menu.camera().all.isEmpty)
    desk.plug(usb)
    #expect(await comes { looking.gaze.state == .sees } && desk.on == ["usb"])
    #expect(looking.menu.camera().all == ["USB Camera"] && looking.menu.camera().chosen == 0)
}

@MainActor @Test func aRealCameraIsPreferredToTheOneOfAProgram() async {
    let desk = Desk([obs, usb]), looking = looking(desk)
    looking.menu.toggle()
    #expect(await comes { looking.gaze.state == .sees } && desk.on == ["usb"])
    #expect(looking.menu.camera().all == ["OBS Virtual Camera", "USB Camera"] && looking.menu.camera().chosen == 1)
}

/// As in Zoom: choosing another one shows it at once, and it is kept.
@MainActor @Test func anotherCameraCanBeChosen() async {
    let desk = Desk([usb, obs]), settings = Memory(), looking = looking(desk, settings: settings)
    looking.menu.toggle()
    #expect(await comes { looking.gaze.state == .sees })
    let turn = looking.gaze.turn
    looking.menu.camera().choose(1)
    #expect(await comes { desk.on == ["obs"] } && looking.gaze.used == obs && looking.gaze.turn > turn)
    desk.show("obs")
    #expect(await comes { looking.gaze.state == .starting || looking.gaze.state == .blind })
    await pass(450)
    desk.show("obs")
    #expect(await comes { looking.gaze.state == .blind } && hint(looking).contains("press Start Virtual Camera"))
    // What still comes from the first one does not count.
    desk.show("usb")
    await pass(60)
    #expect(looking.gaze.state == .blind)

    let next = Looking(gaze: Gaze(list: Desk([usb, obs])), file: .temporaryDirectory.appending(path: "none"), settings: settings, look: { nil }, press: { _ in })
    #expect(next.menu.camera().chosen == 1, "after the next start")
}

/// The chosen one is pulled out: another one serves meanwhile, and it is used again when it is back.
@MainActor @Test func theChosenCameraComesBack() async {
    let desk = Desk([usb, phone]), looking = looking(desk)
    looking.menu.camera().choose(1)
    looking.menu.toggle()
    #expect(await comes { desk.on == ["phone"] })
    desk.pull(phone)
    #expect(await comes { desk.on == ["usb"] })
    desk.plug(phone)
    #expect(await comes { desk.on == ["phone"] })
}

/// A real webcam did this 58 times in a minute, on a hub that it shared with a mouse and a receiver.
@MainActor @Test func aCameraThatComesAndGoesIsTold() async {
    let desk = Desk([usb, obs]), looking = looking(desk)
    looking.menu.toggle()
    #expect(await comes { looking.gaze.state == .sees })
    var used: Set<String> = []
    for _ in 0..<4 {
        desk.pull(usb)
        await pass(150)
        desk.plug(usb)
        await pass(250)
        used.insert(looking.gaze.used?.id ?? "none")
    }
    #expect(used == ["obs"], "nothing jumps to and fro")
    #expect(await comes { looking.gaze.loose == "USB Camera" })
    #expect(LessonModel(gaze: looking.gaze, high: nil).loose?.contains("not into a hub") == true)
    // It holds.
    #expect(await comes { looking.gaze.used == usb && looking.gaze.state == .sees })
}

@MainActor @Test func aCameraWithoutAPictureIsToldAndGoesOnWhenOneComes() async {
    let desk = Desk([usb]), looking = looking(desk)
    desk.silent = ["usb"]
    looking.menu.toggle()
    await pass(200)
    #expect(looking.gaze.state == .starting)
    #expect(await comes(within: 9) { looking.gaze.state == .silent } && hint(looking).hasPrefix("No picture comes from USB Camera."))
    desk.show("usb")
    #expect(await comes { looking.gaze.state == .sees })
}

@MainActor @Test func whoDidNotAllowItIsToldWhere() async {
    let desk = Desk([usb]), looking = looking(desk)
    desk.allows = false
    looking.menu.toggle()
    #expect(await comes { looking.gaze.state == .refused } && !looking.gaze.isOn && desk.on.isEmpty)
    #expect(hint(looking).contains("Privacy & Security, Camera"))
    // They have allowed it meanwhile and ask for it again.
    desk.allows = true
    looking.menu.toggle()
    #expect(await comes { looking.gaze.state == .sees })
}

@MainActor @Test func leavingBeforeAllowKeepsTheCameraOff() async {
    let desk = Desk([usb]), looking = looking(desk)
    desk.takes = .milliseconds(150)
    looking.menu.toggle()
    await pass(40)
    looking.lesson?.leave()
    await pass(250)
    #expect(!looking.gaze.isOn && looking.gaze.state == .off && desk.on.isEmpty)
}

/// Each camera stands elsewhere, so what was learnt by one is of no use for another.
@MainActor @Test func whatItLearntBelongsToOneCamera() async throws {
    let file = URL.temporaryDirectory.appending(path: "eyes-\(UUID()).json"), settings = Memory()
    try JSONEncoder().encode(["usb": fit]).write(to: file)
    let desk = Desk([usb, obs]), looking = looking(desk, settings: settings, file: file)
    looking.menu.toggle()
    #expect(looking.lesson == nil && looking.menu.knows, "it knows their eyes by this one")
    #expect(await comes { looking.gaze.state == .sees } && looking.gaze.fit != nil)
    looking.menu.camera().choose(1)
    #expect(looking.lesson != nil && looking.gaze.fit == nil, "and not by the other one")
    looking.lesson?.leave()
    looking.menu.camera().choose(0)
    #expect(looking.gaze.fit != nil && !looking.gaze.isOn, "choosing a camera does not switch it on")
    looking.menu.forget()
    #expect(looking.gaze.fit == nil && !looking.menu.knows && !FileManager.default.fileExists(atPath: file.path))
}

@MainActor @Test func theMenuOfTheEyeListsTheCameras() throws {
    let desk = Desk([usb, obs]), looking = looking(desk), panel = BarPanel(state: BarState(), actions: Log(), defaults: Memory())
    panel.eyes = { looking.menu }
    let list = try #require(panel.menu().items.first { $0.title == "Camera" }?.submenu)
    list.delegate?.menuNeedsUpdate?(list)
    #expect(list.items.map(\.title) == ["USB Camera", "OBS Virtual Camera"] && list.items.map(\.state) == [.on, .off])
    #expect(desk.on.isEmpty, "looking at the list does not switch one on")
    desk.plugged = []
    desk.onChange?("usb")
    list.delegate?.menuNeedsUpdate?(list)
    #expect(list.items.map(\.title) == ["No camera is connected"])
}

/// To be looked at: `EYELINE_LOOKS=folder swift test --filter theWindowWithEachCamera`.
@MainActor @Test(.enabled(if: ProcessInfo.processInfo.environment["EYELINE_LOOKS"] != nil)) func theWindowWithEachCamera() async throws {
    let folder = URL(filePath: ProcessInfo.processInfo.environment["EYELINE_LOOKS"]!)
    func save(_ name: String, _ cameras: [CameraChoice], _ look: NSAppearance.Name, _ set: (Desk, Looking) async -> Void) async throws {
        let desk = Desk(cameras), looking = looking(desk)
        await set(desk, looking)
        let image = try await Offscreen.image(IntroView(model: LessonModel(gaze: looking.gaze, high: 30)), IntroView.size, look)
        try NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:])!.write(to: folder.appending(path: name + ".png"))
        looking.lesson?.leave()
    }
    try await save("a-none", [], .aqua) { _, looking in looking.menu.toggle(); _ = await comes { looking.gaze.state == .noCamera } }
    try await save("b-obs", [obs], .darkAqua) { desk, looking in
        looking.menu.toggle()
        _ = await comes { desk.on == ["obs"] }
        await pass(500)
        desk.show("obs")
        _ = await comes { looking.gaze.state == .blind }
    }
    try await save("c-usb", [usb, obs], .aqua) { _, looking in looking.menu.toggle(); _ = await comes { looking.gaze.state == .sees } }
    try await save("d-refused", [usb], .darkAqua) { desk, looking in desk.allows = false; looking.menu.toggle(); _ = await comes { looking.gaze.state == .refused } }
    try await save("e-loose", [usb, obs], .darkAqua) { desk, looking in
        looking.menu.toggle()
        for _ in 0..<4 { await pass(60); desk.pull(usb); await pass(60); desk.plug(usb) }
        _ = await comes { looking.gaze.loose != nil }
        desk.show("obs")
        await pass(500)
        desk.show("obs")
        _ = await comes { looking.gaze.state == .blind }
    }
}
