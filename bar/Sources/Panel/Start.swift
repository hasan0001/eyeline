import BarCore
import Foundation

/// What the window of the first start asks: which AI Eyeline should use, and which of its models. "More..." in the menu of the
/// eye opens it too.
@MainActor @Observable final class Start {
    /// Something on the first page that the keys can go to.
    enum Spot: Hashable {
        /// An AI on this Mac.
        case ai(String)
        /// The button that shows where to get one.
        case get(String)
        /// The command of a program of the person's own.
        case line
    }

    enum Key { case next, previous, enter, space, escape }

    private(set) var providers: [Provider]
    /// The AI whose models are shown. Nil: the page with all of them.
    private(set) var chosen: Provider?
    private var picked: String?
    var line = ""
    /// Where the keys are. Nil as long as nobody uses them.
    var focus: Spot?

    /// The model that is used of an AI, or that would be.
    @ObservationIgnored var modelInUse: (String) -> String = { _ in "" }
    /// The person has decided: this AI with this model.
    @ObservationIgnored var onUse: (_ id: String, _ name: String?, _ model: String) -> Void = { _, _, _ in }
    /// Show this page in the browser.
    @ObservationIgnored var onVisit: (URL) -> Void = { _ in }
    /// The person looks at the models of this AI. Its own program may know more of them.
    @ObservationIgnored var onLookAt: (String) -> Void = { _ in }

    init(providers: [Provider]) { self.providers = providers }

    var here: [Provider] { providers.filter(\.installed) }
    var elsewhere: [Provider] { providers.filter { !$0.installed } }

    /// The list has changed: an AI may have come onto this Mac.
    func know(_ providers: [Provider]) {
        self.providers = providers
        chosen = chosen.flatMap { old in providers.first { $0.id == old.id } }
        if let focus, !spots.contains(focus) { self.focus = nil }
    }

    // MARK: The first page

    func choose(_ provider: Provider) {
        // With nothing to choose from, there is nothing to ask.
        guard provider.models.count > 1 else { return onUse(provider.id, provider.name, provider.models.first?.id ?? "") }
        (chosen, picked, focus) = (provider, nil, nil)
        onLookAt(provider.id)
    }

    func get(_ provider: Provider) {
        // Only pages of the web, and nothing that a program would start for.
        if let site = URL(string: provider.site), site.scheme == "https" { onVisit(site) }
    }

    /// The command that the person has written.
    var command: String { line.trimmingCharacters(in: .whitespacesAndNewlines) }

    func useLine() {
        if !command.isEmpty { onUse("program:" + command, nil, "") }
    }

    // MARK: The page with the models

    var model: String {
        let all = chosen?.models.map(\.id) ?? []
        return [picked, chosen.map { modelInUse($0.id) }].compactMap(\.self).first(where: all.contains) ?? all.first ?? ""
    }

    func pick(_ model: Provider.Model) { picked = model.id }

    func use() {
        if let chosen { onUse(chosen.id, chosen.name, model) }
    }

    func back() { (chosen, picked) = (nil, nil) }

    // MARK: The keyboard

    private var spots: [Spot] { here.map { .ai($0.id) } + elsewhere.map { .get($0.id) } + [.line] }

    /// False when the key means nothing here.
    func press(_ key: Key) -> Bool {
        guard let chosen else { return pressFirst(key) }
        let all = chosen.models.map(\.id), at = all.firstIndex(of: model) ?? 0
        switch key {
        case .next: picked = all[min(at + 1, all.count - 1)]
        case .previous: picked = all[max(at - 1, 0)]
        case .enter, .space: use()
        case .escape: back()
        }
        return true
    }

    private func pressFirst(_ key: Key) -> Bool {
        switch (key, focus) {
        case (.next, _), (.previous, _):
            let all = spots, step = key == .next ? 1 : all.count - 1
            focus = focus.flatMap(all.firstIndex).map { all[($0 + step) % all.count] } ?? (key == .next ? all.first : all.last)
        case (.enter, .ai(let id)), (.space, .ai(let id)):
            here.first { $0.id == id }.map(choose)
        case (.enter, .get(let id)), (.space, .get(let id)):
            elsewhere.first { $0.id == id }.map(get)
        case (.enter, .line), (.enter, nil): useLine()
        case (.space, .line), (.space, nil), (.escape, _): return false
        }
        return true
    }
}
