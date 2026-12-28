import BarCore
import SwiftUI

/// `@State`, whose macro only comes with Xcode and not with the command line tools.
typealias Kept = SwiftUI.State

/// The look for the settings of this Mac.
struct Looked<Content: View>: View {
    var isBubble = false
    @ViewBuilder var content: (Look) -> Content
    @Environment(\.colorScheme) private var scheme
    @Environment(\.colorSchemeContrast) private var contrast
    @Environment(\.accessibilityReduceTransparency) private var opaque

    var body: some View {
        content(isBubble ? .bubble(contrast: contrast == .increased, opaque: opaque)
            : Look(dark: scheme == .dark, contrast: contrast == .increased, opaque: opaque))
    }
}

private extension View {
    /// The ground that all of it stands on, with a shadow.
    func ground(_ look: Look, _ radius: CGFloat, cover: Double) -> some View {
        let shape = RoundedRectangle(cornerRadius: radius)
        return background { shape.fill(look.surface.opacity(cover)) }
            .overlay { shape.strokeBorder(look.edge).allowsHitTesting(false) }
            .compositingGroup()
            .shadow(color: .black.opacity(0.22), radius: 5, y: 2)
            .padding(Look.margin)
    }
}

/// A word or two about what goes on, and the button that ends it.
struct Pill: View {
    var status: Status
    /// Shows what the tasks are that it counts.
    var list: () -> Void
    var stop: () -> Void

    var body: some View {
        if status.lists {
            Button(action: list) { words }.buttonStyle(.plain).help("Show the tasks")
        } else {
            words
        }
    }

    private var words: some View {
        Looked { look in
            HStack(spacing: 6) {
                Text(status.text).font(.system(size: 12.5, weight: .medium).monospacedDigit()).foregroundStyle(look.ink).lineLimit(1)
                    .accessibilityAddTraits(.updatesFrequently)
                if status.stops { Stop(look: look, action: stop) }
            }
            .padding(.leading, 11)
            .padding(.trailing, status.stops ? 4 : 11)
            .frame(height: Look.pill)
            .frame(maxWidth: Look.mostPill)
            .ground(look, Look.pill / 2, cover: look.cover)
            .contentShape(.capsule)
            .fixedSize()
        }
    }
}

private struct Stop: View {
    var look: Look
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            RoundedRectangle(cornerRadius: 1.5).fill(look.surface).frame(width: 7, height: 7)
        }
        .buttonStyle(Pressable(ink: look.surface, ground: look.ink, rest: 0.9, side: 18))
        .accessibilityLabel("Stop")
        .help("Stop")
    }
}

/// What somebody says.
struct Bubble: View {
    var caption: Caption
    private static let space = CGSize(width: 16, height: 8)
    /// The largest that it can get.
    static let most = CGSize(width: Look.caption + 2 * space.width + 2, height: height(of: "a\nb", Captions.font, .infinity) + 2 * space.height)

    /// Known without drawing it.
    var size: CGSize {
        let width = Captions.width(caption), lines = caption.isPerson ? "a" : caption.text
        return CGSize(width: width + 2 * Self.space.width, height: height(of: lines, Captions.font, width) + 2 * Self.space.height)
    }

    var body: some View {
        Looked(isBubble: true) { look in
            Text(caption.text)
                .font(Font(Captions.font))
                .foregroundStyle(caption.isPerson ? look.quiet : look.ink)
                .lineLimit(caption.isPerson ? 1 : 2)
                .truncationMode(.head)
                .multilineTextAlignment(.center)
                .padding(.horizontal, Self.space.width)
                .frame(width: size.width, height: size.height)
                .ground(look, 18, cover: look.cover == 1 ? 1 : 0.88)
                .accessibilityLabel(caption.isPerson ? "You said: \(caption.text)" : caption.text)
        }
    }
}

/// Typing instead of speaking.
struct Field: View {
    @Bindable var model: BarModel

    var body: some View {
        Looked(isBubble: true) { look in
            Input(text: $model.draft, hint: "Type a message", look: look, send: model.sendDraft, escape: { model.escape() })
                .padding(.horizontal, 14)
                .frame(width: Look.field, height: 36)
                .ground(look, 18, cover: 1)
        }
    }
}

/// AppKit's field and not SwiftUI's, whose focus comes only sometimes in a window that has just appeared.
struct Input: NSViewRepresentable {
    @Binding var text: String
    /// Stands there while it is empty, and is what VoiceOver calls it.
    var hint: String
    /// The ground that it stands on is dark in every setting, and so is what the system draws in it.
    var isDark = true
    var font = Captions.font
    var look: Look
    /// Whether it has the keys. Without this it takes them when it appears.
    var hasKeys: Binding<Bool>?
    var send: () -> Void
    var escape: () -> Void = {}

    final class Line: NSTextField {
        var onKeys: (() -> Void)?

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            if onKeys == nil { window?.makeFirstResponder(self) }
        }

        override func becomeFirstResponder() -> Bool {
            defer { onKeys?() }
            return super.becomeFirstResponder()
        }
    }

    @MainActor final class Keys: NSObject, NSTextFieldDelegate {
        var input: Input
        init(_ input: Input) { self.input = input }

        func controlTextDidChange(_ change: Notification) {
            if let line = change.object as? NSTextField { input.text = line.stringValue }
        }

        func control(_: NSControl, textView _: NSTextView, doCommandBy command: Selector) -> Bool {
            switch command {
            case #selector(NSResponder.insertNewline): input.send()
            case #selector(NSResponder.cancelOperation): input.escape()
            default: return false
            }
            return true
        }
    }

    func makeCoordinator() -> Keys { Keys(self) }

    func makeNSView(context: Context) -> Line {
        let line = Line(string: text)
        // After the change that is being made now.
        line.onKeys = hasKeys.map { keys in { Task { keys.wrappedValue = true } } }
        line.delegate = context.coordinator
        (line.isBordered, line.drawsBackground, line.focusRingType) = (false, false, .none)
        line.font = font
        line.usesSingleLineMode = true
        line.cell?.isScrollable = true
        if isDark { line.appearance = NSAppearance(named: .darkAqua) }
        line.setAccessibilityLabel(hint)
        return line
    }

    func updateNSView(_ line: Line, context: Context) {
        context.coordinator.input = self
        if line.stringValue != text { line.stringValue = text }
        line.textColor = NSColor(look.ink)
        line.placeholderAttributedString = NSAttributedString(
            string: hint, attributes: [.font: font, .foregroundColor: NSColor(look.quiet)])
        if let hasKeys, let window = line.window, hasKeys.wrappedValue != (line.currentEditor() != nil) {
            window.makeFirstResponder(hasKeys.wrappedValue ? line : nil)
        }
    }
}

/// What needs the person: a question, a problem, or something to read.
struct CardView: View {
    var card: BarModel.Card
    @Bindable var model: BarModel
    static let padding: CGFloat = 16

    var body: some View {
        Looked { look in
            VStack(alignment: .leading, spacing: 12) {
                switch card {
                case .question(let question):
                    // Long enough that nobody allows a command whose end they have not seen.
                    Scrolling(text: question.text, most: 360, look: look, isStrong: true)
                    choice(look, no: "Don't allow", yes: "Allow", isNew: model.state.questionIsNew) {
                        model.actions.answer(question, allow: $0)
                    }
                case .problem(let problem):
                    Scrolling(text: problem, most: 180, look: look)
                    Answer("Try again", look, strong: true) { model.actions.retry() }
                case .signIn(let problem, let step, let other):
                    Scrolling(text: problem, most: 180, look: look)
                    if step == .waiting {
                        Answer("Cancel", look) { model.actions.cancelSignIn() }
                    } else {
                        Answer("Sign in to \(model.state.mind)", look, strong: true) { model.actions.signIn() }
                        if let other { Answer("Use \(other) instead", look) { model.other?.use() } }
                    }
                case .alone:
                    Scrolling(text: BarModel.aloneMeans, most: 360, look: look)
                    choice(look, no: "Cancel", yes: "Turn on", isNew: model.explainsNew) { model.answerAlone($0) }
                case .answer(let answer):
                    Scrolling(text: answer, most: 360, look: look)
                    Answer("Close", look) { model.reread() }
                case .tasks(let tasks):
                    VStack(spacing: 8) { ForEach(tasks) { line($0, look) } }
                    Answer("Close", look) { model.listTasks() }
                }
            }
            .padding(Self.padding)
            .frame(width: Look.card)
            .ground(look, 20, cover: 1)
        }
    }

    private func line(_ task: Errand, _ look: Look) -> some View {
        HStack(spacing: 10) {
            Text(task.name).font(.system(size: 14)).foregroundStyle(look.ink).lineLimit(1).truncationMode(.tail)
                .frame(maxWidth: .infinity, alignment: .leading)
                .help(task.name)
            Answer("Stop", look) { model.actions.stopTask(task.id) }
                .frame(width: 56)
                .disabled(model.hasMoved)
                .accessibilityLabel("Stop: \(task.name)")
        }
    }

    private func choice(_ look: Look, no: LocalizedStringKey, yes: LocalizedStringKey, isNew: Bool,
                        answer: @escaping (Bool) -> Void) -> some View {
        HStack(spacing: 8) {
            Answer(no, look) { answer(false) }
            Answer(yes, look, strong: true) { answer(true) }
        }
        .disabled(isNew)
    }
}

/// Text that scrolls when it is higher than `most`, and then says how much more there is.
private struct Scrolling: View {
    var text: String
    var most: CGFloat
    var look: Look
    var isStrong = false
    /// Lines that are still to come below the edge.
    @Kept private var missing: Int?

    private var font: NSFont { .systemFont(ofSize: 14, weight: isStrong ? .medium : .regular) }
    private static let width = Look.card - 2 * CardView.padding

    var body: some View {
        // Known before it is drawn, since the window has to be as large as this from the start.
        let height = Panel.height(of: text, font, Self.width), line = Panel.height(of: "a", font, .infinity)
        let hidden = missing ?? Int(((height - most) / line).rounded(.up))
        VStack(alignment: .leading, spacing: 6) {
            ScrollView {
                Text(text)
                    .font(Font(font))
                    .foregroundStyle(look.ink)
                    .frame(width: Self.width, alignment: .leading)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .scrollBounceBehavior(.basedOnSize)
            .scrollIndicators(.never)
            .onScrollGeometryChange(for: Int.self) { scroll in
                Int(((scroll.contentSize.height - scroll.contentOffset.y - scroll.containerSize.height) / line).rounded())
            } action: { _, lines in missing = max(0, lines) }
            .frame(height: min(height, most))
            if height > most {
                Text(hidden == 0 ? "This is the end." : hidden == 1 ? "1 more line below" : "\(hidden) more lines below")
                    .font(.system(size: 12, weight: .medium)).foregroundStyle(look.quiet)
            }
        }
    }
}

struct Answer: View {
    var name: LocalizedStringKey
    var look: Look
    var strong: Bool
    var action: () -> Void

    init(_ name: LocalizedStringKey, _ look: Look, strong: Bool = false, action: @escaping () -> Void) {
        (self.name, self.look, self.strong, self.action) = (name, look, strong, action)
    }

    var body: some View {
        Button(action: action) { Text(name).frame(maxWidth: .infinity) }
            .font(.system(size: 13, weight: .semibold))
            .buttonStyle(Pressable(ink: strong ? look.onAccent : look.ink, ground: strong ? look.accent : look.ink,
                                   rest: strong ? 1 : 0.1))
    }
}

struct Pressable: ButtonStyle {
    var ink: Color
    var ground: Color
    /// How much of the ground shows when nobody touches it.
    var rest: Double
    /// Round, with this diameter.
    var side: CGFloat?
    @Kept private var over = false
    @Environment(\.isEnabled) private var enabled

    func makeBody(configuration: Configuration) -> some View {
        let touched = configuration.isPressed ? 0.2 : over ? 0.1 : 0
        configuration.label
            .foregroundStyle(ink)
            .frame(width: side, height: side ?? 32)
            .background(ground.opacity(rest > 0.5 ? rest - touched : rest + touched), in: .capsule)
            .contentShape(.capsule)
            .opacity(enabled ? 1 : 0.4)
            .onHover { over = $0 }
    }
}
