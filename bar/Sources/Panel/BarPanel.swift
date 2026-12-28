import AppKit
import BarCore
import SwiftUI

/// The orb and what hangs from it. It never takes the focus from the app in front; only the field for typing takes the
/// keyboard.
@MainActor public final class BarPanel {
    private static let placeKey = "orb.place"

    let model: BarModel
    let orbView = OrbView()
    let window: FloatingPanel
    let pill = Piece("Eyeline: what it does"), card = Piece("Eyeline: your answer"), field = Piece("Eyeline: type a message", types: true)
    let caption = Piece("Eyeline: captions", room: Bubble.most)
    let cursor = HandCursor()

    /// Settings that change how the pieces come and go.
    var isCalm = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
        didSet { (orbView.isCalm, cursor.isCalm) = (isCalm, isCalm) }
    }

    /// A window that is not on the screen gets no keys, and must not try.
    var giveKeyboard: (NSWindow) -> Void = { if $0.isVisible { $0.makeKey() } }

    private let settings: UserDefaults
    private let hand: HandNews?
    private var isShown = false
    /// The orb on the screen, without its margin.
    private(set) var orb = CGRect(x: 0, y: 0, width: Look.orb, height: Look.orb)
    /// Where the pointer took hold of it.
    private var hold: CGVector?
    private var watching: [Task<Void, Never>] = []
    private var hopping: Task<Void, any Error>?

    /// `hand`: where it hears what Eyeline does on the screen. Without it there is no pointer of Eyeline.
    public init(state: BarState, actions: any BarActions, hand: HandNews? = nil, defaults: UserDefaults = .standard) {
        self.hand = hand
        settings = defaults
        model = BarModel(state: state, actions: actions, settings: defaults)
        window = FloatingPanel("Eyeline", orbView)
        orbView.onClick = { [weak self, model] count in
            model.click(count)
            if count == 2 { self?.type() }
        }
        orbView.onDrag = { [weak self] letGo in letGo ? self?.drop() : self?.drag(to: NSEvent.mouseLocation) }
        orbView.makeMenu = { [weak self] in self?.menu() }
        orbView.spoken = { [weak self] in self?.spoken() ?? ("", "", []) }
        orbView.toolTip = "Click to mute or unmute, click twice to type"
    }

    public func show() {
        (isShown, cursor.orders) = (true, true)
        prepare()
        window.orderFrontRegardless()
    }

    /// Somebody looks for it: they have opened Eyeline although it is open. It hops, and says for a moment whether it listens.
    public func comeForward() {
        if isShown { windows.forEach { $0.orderFrontRegardless() } }
        model.tellNews()
        if !isCalm { hop() }
    }

    func prepare() {
        place()
        model.follow()
        watch()
    }

    public func close() {
        (isShown, cursor.orders) = (false, false)
        cursor.hide()
        watching.forEach { $0.cancel() }
        watching = []
        hopping?.cancel()
        lift = 0
        model.stopFollowing()
        model.typing = false
        for piece in pieces { piece.hide(fades: false) }
        window.orderOut(nil)
    }

    var pieces: [Piece] { [pill, card, field, caption] }
    private var windows: [FloatingPanel] { [window] + pieces.filter(\.isThere).map(\.window) }

    // MARK: What it shows

    /// All that decides what there is to see, except how loud it is.
    private struct Sight: Equatable {
        var orb: Orb
        var status: Status?
        var card: BarModel.Card?
        var isTyping: Bool
        var caption: Caption?
    }

    private var sight: Sight {
        Sight(orb: Orb(model.state), status: model.status, card: model.card, isTyping: model.typing, caption: model.caption)
    }

    private func watch() {
        guard watching.isEmpty else { return }
        let sights = Observations { [weak self] in self?.sight }
        let levels = Observations { [model] in Orb.loudness(model.state.level) }
        let center = NotificationCenter.default, workspace = NSWorkspace.shared.notificationCenter
        let works = Observations { [model] in model.state.mode == .thinking || !model.state.doing.isEmpty }
        watching = [
            Task { [hand, cursor] in await hand?.follow { $0.map { cursor.show($0) } ?? cursor.hide() } },
            // The AI starts the engine when it needs it.
            Task { [hand] in for await works in works where works { hand?.wake() } },
            Task { [weak self] in
                var last: Sight?
                for await sight in sights where sight != last {
                    last = sight
                    self?.arrange()
                }
            },
            Task { [weak self] in
                for await level in levels {
                    self?.orbView.show(loudness: level)
                    // The next one is how loud it is then. Each needs a new picture.
                    try? await Task.sleep(for: .milliseconds(120))
                }
            },
            Task { [weak self] in
                for await _ in center.notifications(named: NSApplication.didChangeScreenParametersNotification) { self?.place() }
            },
            Task { [weak self] in
                for await _ in workspace.notifications(named: NSWorkspace.accessibilityDisplayOptionsDidChangeNotification) {
                    self?.isCalm = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
                }
            },
            Task { [weak self, window = field.window] in
                for await _ in center.notifications(named: NSWindow.didResignKeyNotification, object: window) {
                    guard let self, model.draft.isEmpty else { continue }
                    model.typing = false
                }
            },
        ]
    }

    /// Everything in its place, from the orb outwards.
    private func arrange() {
        let lifted = lift
        lift = 0
        defer { lift = lifted }
        let sight = sight, area = Placement.area(of: orb, among: areas) ?? pointerArea
        let down = Placement.hangsDown(orb, most: Look.mostHanging, in: area)
        orbView.show(sight.orb)
        window.setFrameOrigin(CGPoint(x: orb.minX - Look.orbMargin, y: orb.minY - Look.orbMargin))

        // The place of the pill is kept free for it, so that nothing jumps when it comes and goes.
        var last = orb
        func hang(_ piece: Piece, _ view: (some View)?, size: CGSize? = nil, gap: CGFloat) {
            guard let view else { return piece.hide(fades: !isCalm) }
            piece.show(view, size: size, orders: isShown, fades: !isCalm) {
                Placement.hang($0, from: orb, after: last, gap: gap, down: down, in: area)
            }
        }
        hang(pill, sight.status.map { Pill(status: $0, list: { [model] in model.listTasks() }, stop: { [model] in model.stop() }) }, gap: 0)
        if !needsPerson(sight.card) { last = last.offsetBy(dx: 0, dy: (down ? -1 : 1) * Look.pill) }
        hang(card, sight.card.map { CardView(card: $0, model: model) }, gap: Look.gap)
        if card.isThere { last = card.frame }
        let wasTyping = field.isThere
        hang(field, sight.isTyping ? Field(model: model) : nil, gap: Look.gap)
        if field.isThere { last = field.frame }
        // Only when it appears. Later the person may have gone on in another app, with a draft left here.
        if field.isThere, !wasTyping { giveKeyboard(field.window) }
        let bubble = sight.caption.map(Bubble.init)
        hang(caption, bubble, size: bubble?.size, gap: Look.gap)
    }

    /// With these there is no pill.
    private func needsPerson(_ card: BarModel.Card?) -> Bool {
        switch card {
        case .question, .problem, .signIn: true
        default: false
        }
    }

    private func type() {
        model.typing = true
        // It is there already, but the keyboard may be somewhere else.
        if field.isThere { giveKeyboard(field.window) }
    }

    // MARK: Its menu

    /// Something of which one is chosen, such as the AI. In the menu it has a menu of its own.
    public struct Choice {
        let name: String, all: [String], chosen: Int?
        let choose: @MainActor (Int) -> Void
        let more: (@MainActor () -> Void)?

        /// `more`: opens a window with everything that there is no room for here.
        public init(
            _ name: String, _ all: [String], chosen: Int?, more: (@MainActor () -> Void)? = nil,
            choose: @escaping @MainActor (Int) -> Void
        ) {
            (self.name, self.all, self.chosen, self.more, self.choose) = (name, all, chosen, more, choose)
        }

        public var isEmpty: Bool { all.isEmpty && more == nil }
    }

    public var choices: () -> [Choice] = { [] }
    /// Another AI that the person is signed in to. It is offered while they are signed out of theirs.
    public func offer(_ name: String?, use: @escaping () -> Void) { model.other = name.map { ($0, use) } }
    /// Opens the window of the engine, where the person allows what no AI may allow itself.
    public var page: (() -> Void)?
    /// Whether it follows only the voice it has learnt. Nil when it has learnt none.
    public var myVoice: () -> (isOn: Bool, toggle: () -> Void)? = { nil }

    /// Clicking with the eyes, for whoever wants it.
    public struct Eyes {
        let isOn: Bool, knows: Bool
        let toggle: () -> Void, teach: () -> Void, forget: () -> Void
        let camera: () -> Choice

        /// `knows`: it has learnt their eyes. `teach`: they show it their eyes again. `forget`: what it knows of them is deleted.
        /// `camera`: the cameras to choose from. It is only asked when somebody points at them.
        public init(
            isOn: Bool, knows: Bool, toggle: @escaping () -> Void, teach: @escaping () -> Void, forget: @escaping () -> Void,
            camera: @escaping () -> Choice
        ) {
            (self.isOn, self.knows, self.toggle, self.teach, self.forget, self.camera) = (isOn, knows, toggle, teach, forget, camera)
        }
    }

    public var eyes: () -> Eyes? = { nil }

    func menu() -> NSMenu {
        let menu = NSMenu()
        func add(_ name: String, isOn: Bool = false, _ action: @escaping () -> Void) {
            let item = Item(name, action)
            item.state = isOn ? .on : .off
            menu.addItem(item)
        }
        add(model.state.hears ? "Mute" : "Unmute") { [model] in model.actions.toggleMicrophone() }
        if model.state.hears {
            add("Only when I say its name", isOn: model.state.isAside) { [model] in model.actions.setAside(!model.state.isAside) }
        }
        if let myVoice = myVoice() { add("Only my voice", isOn: myVoice.isOn) { myVoice.toggle() } }
        add("Type instead") { [weak self] in self?.type() }
        if !model.state.reply.isEmpty { add("Show the last answer") { [model] in model.reread() } }
        if !model.state.tasks.isEmpty { add("Show the tasks") { [model] in model.listTasks() } }
        menu.addItem(.separator())
        add("Captions", isOn: model.showsCaptions) { [model] in model.showsCaptions.toggle() }
        add("Work without asking", isOn: model.state.worksAlone) { [model] in model.toggleWorksAlone() }
        if model.actions.hasLearnt { add("Forget what you have learnt") { [model] in model.actions.forgetHabits() } }
        add("Move to the top centre") { [weak self] in self?.goHome() }
        if let eyes = eyes() {
            menu.addItem(.separator())
            add("Click with my eyes", isOn: eyes.isOn, eyes.toggle)
            if eyes.knows {
                add("Teach it my eyes again...", eyes.teach)
                add("Forget my eyes", eyes.forget)
            }
            let more = NSMenuItem(title: "Camera", action: nil, keyEquivalent: "")
            more.submenu = LateMenu {
                let camera = eyes.camera()
                if camera.all.isEmpty { $0.addItem(NSMenuItem(title: "No camera is connected", action: nil, keyEquivalent: "")) }
                Self.list(camera, in: $0)
            }
            menu.addItem(more)
        }
        menu.addItem(.separator())
        let choices = choices()
        for choice in choices {
            let more = NSMenuItem(title: choice.name, action: nil, keyEquivalent: ""), list = NSMenu()
            Self.list(choice, in: list)
            if let open = choice.more {
                if !choice.all.isEmpty { list.addItem(.separator()) }
                list.addItem(Item("More...", open))
            }
            more.submenu = list
            menu.addItem(more)
        }
        menu.addItem(usage())
        menu.addItem(.separator())
        if let page { add("Eyeline's window...", page) }
        add("Quit Eyeline") { [model] in model.actions.quit() }
        return menu
    }

    private static func list(_ choice: Choice, in menu: NSMenu) {
        for (index, name) in choice.all.enumerated() {
            let item = Item(name) { if index != choice.chosen { choice.choose(index) } }
            item.state = index == choice.chosen ? .on : .off
            menu.addItem(item)
        }
    }

    /// How much they have used it, how full their plan is, and what makes it less.
    private func usage() -> NSMenuItem {
        let state = model.state, list = NSMenu()
        let week = state.usage.glance(state.mind)
        let item = NSMenuItem(title: week.isEmpty ? "Usage" : "Usage: \(week)", action: nil, keyEquivalent: "")
        // Only to be read, but not grey like something that is switched off.
        func add(_ line: String) {
            let item = NSMenuItem(title: line, action: nil, keyEquivalent: "")
            let look: [NSAttributedString.Key: Any] = [.foregroundColor: NSColor.labelColor, .font: NSFont.menuFont(ofSize: 0)]
            item.attributedTitle = NSAttributedString(string: line, attributes: look)
            list.addItem(item)
        }
        state.usage.lines(state.mind).forEach(add)
        if state.canSaveUsage {
            list.addItem(.separator())
            for (name, saving) in [("Save usage by itself", Saving.automatic), ("Always save usage", .always), ("Never save usage", .never)] {
                let choice = Item(name) { [model] in model.actions.setSaving(saving) }
                choice.state = state.saving == saving ? .on : .off
                list.addItem(choice)
            }
            add(Saving.meaning(for: state.mind))
        }
        item.submenu = list
        return item
    }

    private func spoken() -> (name: String, state: String, actions: [NSAccessibilityCustomAction]) {
        let items = menu().items.compactMap { $0 as? Item }.dropFirst()
        var actions = items.map { item in
            NSAccessibilityCustomAction(name: item.title + (item.state == .on ? ", on" : "")) { item.act(); return true }
        }
        if model.status?.stops == true {
            actions.insert(NSAccessibilityCustomAction(name: "Stop") { [model] in model.stop(); return true }, at: 0)
        }
        return (model.state.hears ? "Mute" : "Unmute", Status.spoken(model.state), actions)
    }

    // MARK: Its place

    /// How far all of it is from its place while it hops.
    private var lift: CGFloat = 0 {
        didSet { for window in windows where lift != oldValue { window.setFrameOrigin(CGPoint(x: window.frame.minX, y: window.frame.minY + lift - oldValue)) } }
    }

    /// Twice, the second time only half as high, and away from the edge of the screen.
    private func hop() {
        let area = Placement.area(of: orb, among: areas) ?? pointerArea
        let way: CGFloat = Placement.hangsDown(orb, most: Look.mostHanging, in: area) ? -1 : 1, start = ContinuousClock.now
        hopping?.cancel()
        hopping = Task { [weak self] in
            for step in 1... {
                try await Task.sleep(until: start + .milliseconds(16 * step))
                guard let height = Self.hop(after: ContinuousClock.now - start) else { break }
                self?.lift = way * height
            }
            self?.lift = 0
        }
    }

    /// Nil when it is over.
    static func hop(after time: Duration) -> CGFloat? {
        let gone = time / .milliseconds(700)
        if gone >= 1 { return nil }
        return (gone < 0.6 ? 14 * sin(gone / 0.6 * .pi) : 7 * sin((gone - 0.6) / 0.4 * .pi)).rounded()
    }

    private var areas: [CGRect] { NSScreen.screens.map(\.visibleFrame) }

    private var pointerArea: CGRect {
        let screen = NSScreen.screens.first { NSMouseInRect(NSEvent.mouseLocation, $0.frame, false) } ?? NSScreen.main
        return screen?.visibleFrame ?? .zero
    }

    /// Where the person left it, as long as that place can be seen.
    private func place() {
        let left = (settings.array(forKey: Self.placeKey) as? [Double]).flatMap { $0.count == 2 ? CGPoint(x: $0[0], y: $0[1]) : nil }
        move(to: Placement.open(Look.orb, left: left, areas: areas, pointerArea: pointerArea))
    }

    func goHome() {
        settings.removeObject(forKey: Self.placeKey)
        move(to: Placement.home(Look.orb, in: Placement.area(of: orb, among: areas) ?? pointerArea))
    }

    func drag(to pointer: CGPoint) {
        let hold = hold ?? CGVector(dx: pointer.x - orb.minX, dy: pointer.y - orb.minY)
        self.hold = hold
        var moved = orb
        moved.origin = CGPoint(x: pointer.x - hold.dx, y: pointer.y - hold.dy)
        let area = NSScreen.screens.first { NSMouseInRect(pointer, $0.frame, false) }?.visibleFrame
        move(to: area.map { Placement.keep(moved, inside: $0) } ?? orb)
    }

    func drop() {
        hold = nil
        settings.set([orb.minX, orb.minY], forKey: Self.placeKey)
    }

    private func move(to orb: CGRect) {
        self.orb = orb
        arrange()
    }
}

/// A menu that is made when somebody points at it.
private final class LateMenu: NSMenu, NSMenuDelegate {
    private let fill: (NSMenu) -> Void

    init(_ fill: @escaping (NSMenu) -> Void) {
        self.fill = fill
        super.init(title: "")
        delegate = self
    }

    required init(coder: NSCoder) { fatalError("made in code only") }

    func menuNeedsUpdate(_ menu: NSMenu) {
        menu.removeAllItems()
        fill(menu)
    }
}

/// A line of the menu. An AI that clicks through eyeline cannot choose one.
private final class Item: NSMenuItem {
    let act: () -> Void

    init(_ name: String, _ act: @escaping () -> Void) {
        self.act = act
        super.init(title: name, action: #selector(choose), keyEquivalent: "")
        target = self
    }

    required init(coder: NSCoder) { fatalError("made in code only") }

    @MainActor @objc private func choose() {
        if NSApp.currentEvent.map(isByEyeline) != true { act() }
    }
}
