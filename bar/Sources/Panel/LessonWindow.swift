import AppKit
import Gaze
import SwiftUI

/// The minute in which Eyeline learns somebody's eyes. First comes an ordinary small window that says what will happen, so that
/// macOS can ask for the camera in front of it and nobody loses their screen without a word. Only "Start" fills the main display:
/// the dots have to be where the buttons will be.
@MainActor public final class LessonWindow: NSObject, NSWindowDelegate {
    /// They want to use what was learnt.
    public var onUse: ((GazeFit) -> Void)?
    /// It is over, well or badly. For somebody who wants to know why.
    public var onOver: ((Lesson) -> Void)?
    /// They have left without it.
    public var onClose: (() -> Void)?
    /// They have chosen the camera with this id.
    public var onCamera: ((String) -> Void)?

    private let gaze: Gaze
    private let screen: NSScreen
    private(set) var intro: NSWindow?
    private(set) var window: NSWindow?
    /// False in tests, where nothing may come onto the screen.
    var shows = true
    private let model: LessonModel

    /// Nil when there is no display.
    public init?(gaze: Gaze) {
        guard let screen = NSScreen.screens.first else { return nil }
        (self.gaze, self.screen) = (gaze, screen)
        model = LessonModel(gaze: gaze, high: Self.centimetres(screen))
        super.init()
    }

    /// How high the display is. Some of them do not say, or say nonsense.
    private static func centimetres(_ screen: NSScreen) -> Double? {
        guard let number = screen.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? CGDirectDisplayID else { return nil }
        let height = CGDisplayScreenSize(number).height / 10
        return (10...100).contains(height) ? height : nil
    }

    public func show() {
        model.start = { [weak self] in self?.begin() }
        model.use = { [weak self] in
            guard let self, let fit = gaze.lesson?.fit else { return }
            close()
            onUse?(fit)
        }
        model.leave = { [weak self] in
            self?.close()
            self?.onClose?()
        }
        model.choose = { [weak self] in self?.onCamera?($0) }
        let host = NSHostingView(rootView: IntroView(model: model))
        host.sizingOptions = .intrinsicContentSize
        let intro = LessonScreen(contentRect: CGRect(origin: .zero, size: IntroView.size), styleMask: [.titled, .closable, .fullSizeContentView], backing: .buffered, defer: false)
        intro.onEscape = model.leave
        intro.delegate = self
        (intro.title, intro.titleVisibility, intro.titlebarAppearsTransparent) = ("Click with your eyes", .hidden, true)
        (intro.isReleasedWhenClosed, intro.isMovableByWindowBackground) = (false, true)
        intro.contentView = host
        intro.center()
        self.intro = intro
        comeForward()
    }

    /// They have asked for it again while it is open. The camera goes on, or starts if it has stopped.
    public func comeForward() {
        if shows, let front = window ?? intro {
            NSApp.activate()
            front.makeKeyAndOrderFront(nil)
        }
        if !gaze.isOn { Task { await gaze.start() } }
    }

    func leave() { model.leave() }

    public func windowShouldClose(_: NSWindow) -> Bool {
        model.leave()
        return false
    }

    private func fill() {
        guard window == nil else { return }
        let window = LessonScreen(contentRect: screen.frame, styleMask: .borderless, backing: .buffered, defer: false)
        window.onEscape = model.leave
        window.level = .screenSaver
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: LessonView(model: model))
        window.setFrame(screen.frame, display: true)
        self.window = window
        if shows { window.makeKeyAndOrderFront(nil) }
        intro?.orderOut(nil)
    }

    private func begin() {
        fill()
        let lesson = Lesson(aspect: screen.frame.width / screen.frame.height)
        lesson.onOpen = { NSSound(named: "Glass")?.play() }
        model.turn = gaze.turn
        gaze.lesson = lesson
    }

    private func close() {
        if let lesson = gaze.lesson, lesson.isOver { onOver?(lesson) }
        gaze.lesson = nil
        for one in [intro, window] { one?.orderOut(nil) }
        (intro, window) = (nil, nil)
    }
}

private final class LessonScreen: NSWindow {
    var onEscape: () -> Void = {}
    override var canBecomeKey: Bool { true }
    override func cancelOperation(_: Any?) { onEscape() }
}

@MainActor @Observable final class LessonModel {
    let gaze: Gaze
    /// The height of the display, in centimetres.
    @ObservationIgnored let high: Double?
    @ObservationIgnored var start: () -> Void = {}
    @ObservationIgnored var use: () -> Void = {}
    @ObservationIgnored var leave: () -> Void = {}
    @ObservationIgnored var choose: (String) -> Void = { _ in }
    /// The camera by which it learns.
    var turn: Int?

    init(gaze: Gaze, high: Double?) { (self.gaze, self.high) = (gaze, high) }

    /// "within about 2 cm"
    func far(_ error: Double) -> String {
        guard let high else { return "within about \(max(1, Int((error * 100).rounded()))) % of the screen's height" }
        return "within about \(max(1, Int((error * high).rounded()))) cm"
    }

    static func says(_ verdict: Lesson.Verdict, _ far: String) -> (title: String, text: String) {
        let how = "Look at a button and close both eyes for half a second, or look at it and say \u{201C}click this\u{201D}."
        return switch verdict {
        case .good: ("It knows your eyes", "It finds the place you look at \(far). \(how)")
        case .rough: ("It works, but only roughly", "It finds the place you look at \(far), so it will often show you a choice. More light on your face, sitting a little closer and keeping your head still make it better. \(how)")
        case .poor: ("That is too rough", "It finds the place you look at only \(far). Keep your head still and move only your eyes. Put a light in front of you, not behind you, sit closer to the camera, and try once more. Glasses that reflect the screen can be the reason too.")
        }
    }

    /// What there is to do before their eyes can be seen.
    var hint: String? {
        let name = gaze.used?.name ?? "the camera"
        return switch gaze.state {
        case .sees: nil
        case .off, .starting: "Starting \(name). If macOS asks, allow it."
        case .refused: "Eyeline may not use the camera yet. Switch it on in System Settings, Privacy & Security, Camera."
        case .noCamera: loose ?? "No camera is connected. Plug one in, and it shows up here by itself."
        case .silent: "No picture comes from \(name). See whether another app uses it, or choose another camera."
        case .blind where gaze.used?.isVirtual == true:
            name.localizedCaseInsensitiveContains("obs")
                ? "I can't see your eyes in the picture from OBS. Add your camera there and press Start Virtual Camera."
                : "I can't see your eyes in the picture from \(name). The app behind it has to show your face."
        case .blind: "I can't see your eyes yet. Sit so that your face is in the picture."
        }
    }

    /// Also while another camera is used instead.
    var loose: String? { gaze.loose.map { "\($0) keeps losing its connection. Plug it straight into the computer and not into a hub, or try another cable." } }

    /// While the dots are shown: no more pictures, or from another camera.
    var hasStopped: Bool { gaze.turn != turn || [.off, .refused, .noCamera, .silent].contains(gaze.state) }
}

struct LessonView: View {
    static let still = "Keep your head still and move only your eyes."
    let model: LessonModel
    private let look = Look(dark: true, contrast: false, opaque: true)

    var body: some View {
        ZStack {
            Color(hex: 0x0A1215)
            if model.hasStopped {
                VStack(spacing: 32) {
                    text("The camera has stopped", model.loose ?? "Plug it in again, or choose another one in the menu of the eye.")
                    LessonButton("Close", isMain: true, look, model.leave)
                }
            } else if let lesson = model.gaze.lesson {
                page(lesson)
            }
        }
        .ignoresSafeArea()
        .preferredColorScheme(.dark)
    }

    @ViewBuilder private func page(_ lesson: Lesson) -> some View {
        switch lesson.page {
        case .dot(let place, let filled):
            GeometryReader { area in
                let at = CGPoint(x: place.x * area.size.width, y: place.y * area.size.height)
                Dot(filled: filled, look: look).position(at)
                if lesson.saysToKeepStill {
                    // Close to the dot, so that their eyes stay near it.
                    Text(Self.still).font(.system(size: 22, weight: .medium)).foregroundStyle(look.ink).fixedSize()
                        .position(x: min(max(at.x, 260), area.size.width - 260), y: at.y + (place.y > 0.85 ? -64 : 64))
                }
            }
            if lesson.isBlind { note("I can't see your eyes. Turn to the camera.") }
        case .closeEyes:
            text("Now close both eyes", "Until you hear a sound.")
        case .done(let verdict, let error):
            let says = LessonModel.says(verdict, model.far(error))
            VStack(spacing: 32) {
                text(says.title, says.text)
                HStack(spacing: 14) {
                    button("Once more", isMain: verdict == .poor, model.start)
                    if verdict == .poor { button("Not now", isMain: false, model.leave) } else { button("Use it", isMain: true, model.use) }
                }
            }
        case .failed:
            VStack(spacing: 32) {
                text("I could not learn your eyes", "Put a light in front of you, sit closer to the camera, and try once more.")
                HStack(spacing: 14) {
                    button("Not now", isMain: false, model.leave)
                    button("Once more", isMain: true, model.start)
                }
            }
        }
    }

    private func note(_ words: String) -> some View {
        Text(words).font(.system(size: 22, weight: .medium)).foregroundStyle(look.ink)
            .padding(.horizontal, 24).padding(.vertical, 14).background(look.surface, in: Capsule())
    }

    private func text(_ title: String, _ words: String) -> some View {
        VStack(spacing: 14) {
            Text(title).font(.system(size: 40, weight: .semibold)).foregroundStyle(look.ink).accessibilityAddTraits(.isHeader)
            Text(words).font(.system(size: 20)).foregroundStyle(look.quiet).multilineTextAlignment(.center).frame(maxWidth: 680)
        }
    }

    private func button(_ name: String, isMain: Bool, _ act: @escaping () -> Void) -> some View { LessonButton(name, isMain: isMain, look, act) }
}

/// What it is, before anything happens: optional, and how it is switched off again. It is of use without a camera too: that is
/// where one is chosen, as in Zoom.
struct IntroView: View {
    let model: LessonModel
    static let size = CGSize(width: 520, height: 650)

    var body: some View {
        Looked { look in
            VStack(spacing: 20) {
                VStack(spacing: 12) {
                    mirror(look)
                    cameras(look)
                }
                VStack(spacing: 10) {
                    Text("Click with your eyes").font(.system(size: 24, weight: .semibold)).foregroundStyle(look.ink).accessibilityAddTraits(.isHeader)
                    Text(Self.about).font(.system(size: 14)).foregroundStyle(look.quiet).multilineTextAlignment(.center)
                        .fixedSize(horizontal: false, vertical: true)
                }
                HStack(spacing: 12) {
                    LessonButton("Not now", isMain: false, look, model.leave)
                    if model.gaze.state == .refused {
                        LessonButton("Open System Settings", isMain: true, look) { NSWorkspace.shared.open(Self.settings) }
                    } else {
                        LessonButton("Start", isMain: true, look, model.start).disabled(model.gaze.state != .sees)
                    }
                }
                Text(Self.off).font(.system(size: 12)).foregroundStyle(look.quiet).multilineTextAlignment(.center)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .padding(EdgeInsets(top: 44, leading: 40, bottom: 28, trailing: 40))
            .frame(width: Self.size.width, height: Self.size.height)
            .background(look.surface)
        }
    }

    private func mirror(_ look: Look) -> some View {
        Mirror(gaze: model.gaze, isOn: [.sees, .blind].contains(model.gaze.state)).id(model.gaze.turn)
            .frame(width: 440, height: 248).background(look.ink.opacity(0.08))
            .overlay {
                if let hint = model.hint {
                    Text(hint).font(.system(size: 14)).foregroundStyle(look.ink).multilineTextAlignment(.center)
                        .padding(.horizontal, 18).padding(.vertical, 12)
                        // The picture may be behind it.
                        .background(look.surface.opacity(0.92), in: RoundedRectangle(cornerRadius: 12)).padding(30)
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: 14))
    }

    private func cameras(_ look: Look) -> some View {
        VStack(spacing: 8) {
            Picker("Camera", selection: Binding { model.gaze.used?.id ?? "" } set: { model.choose($0) }) {
                if model.gaze.cameras.isEmpty { Text("No camera is connected").tag("") }
                ForEach(model.gaze.cameras) { Text($0.name).tag($0.id) }
            }
            .pickerStyle(.menu).font(.system(size: 14)).foregroundStyle(look.ink).frame(maxWidth: 340)
            // Another one is used meanwhile.
            if let loose = model.loose, model.gaze.state != .noCamera {
                Text(loose).font(.system(size: 12)).foregroundStyle(look.quiet).multilineTextAlignment(.center).fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private static let settings = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Camera")!
    static let about = "You look at a button and blink long, and Eyeline clicks it. First it has to learn your eyes: the screen goes dark, and you look at 17 dots for about 40 seconds. Keep your head still and move only your eyes. Sit as you usually do, with light on your face. Esc ends it at any time."
    static let off = "This is optional. Switch it on and off in the menu of the eye. The camera is only used while it is on, and no picture is kept."
}

private struct LessonButton: View {
    let name: String, isMain: Bool, look: Look
    let act: () -> Void
    @Environment(\.isEnabled) private var isEnabled

    init(_ name: String, isMain: Bool, _ look: Look, _ act: @escaping () -> Void) { (self.name, self.isMain, self.look, self.act) = (name, isMain, look, act) }

    var body: some View {
        Button(action: act) {
            Text(name).font(.system(size: 16, weight: .semibold)).foregroundStyle(!isEnabled ? look.quiet : isMain ? .white : look.ink)
                .padding(.horizontal, 28).frame(height: 46)
                .background(!isEnabled ? .clear : isMain ? look.accent : look.ink.opacity(0.08), in: Capsule())
                .overlay { if !isEnabled { Capsule().strokeBorder(look.edge) } }
        }
        .buttonStyle(.plain)
        .keyboardShortcut(isMain ? .defaultAction : nil)
    }
}

/// The ring closes around the dot while it is learnt. The eyes go to the smallest thing, which is in the middle.
private struct Dot: View {
    let filled: Double
    let look: Look

    var body: some View {
        ZStack {
            Circle().stroke(look.edge, lineWidth: 4)
            Circle().trim(from: 0, to: filled).stroke(Color(hex: 0x19B5C4), style: .init(lineWidth: 4, lineCap: .round)).rotationEffect(.degrees(-90))
            Circle().fill(Color(hex: 0x19B5C4)).frame(width: 16, height: 16)
            Circle().fill(.white).frame(width: 5, height: 5)
        }
        .frame(width: 52, height: 52)
    }
}

private struct Mirror: NSViewRepresentable {
    let gaze: Gaze
    /// Pictures come. Before that the camera does not know yet that it is to be a mirror.
    let isOn: Bool

    func makeNSView(context _: Context) -> NSView {
        let view = NSView()
        view.wantsLayer = true
        return view
    }

    func updateNSView(_ view: NSView, context _: Context) {
        guard isOn, view.layer?.sublayers?.isEmpty ?? true, let mirror = gaze.mirror() else { return }
        mirror.frame = view.bounds
        mirror.autoresizingMask = [.layerWidthSizable, .layerHeightSizable]
        view.layer?.addSublayer(mirror)
    }
}
