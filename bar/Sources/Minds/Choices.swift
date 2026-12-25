import BarCore
import Foundation

/// What the person has chosen, in the settings of this app. They are the same as before there were more AIs than two, so that
/// every older choice still holds.
@MainActor public struct Choices {
    /// The models of the two that are used without `eyeline-mind`. The first one is used until the person chooses.
    public nonisolated static let claude = [
        Provider.Model(id: "claude-sonnet-5-6", name: "Sonnet 5.6"), .init(id: "claude-opus-5-6", name: "Opus 5.6"),
        .init(id: "claude-fable-5-2", name: "Fable 5.2"), .init(id: "claude-haiku-5-5", name: "Haiku 5.5"),
    ]
    public nonisolated static let codex = [
        Provider.Model(id: "gpt-6.1-terra", name: "GPT-6.1 Terra"), .init(id: "gpt-6.3-astra", name: "GPT-6.3 Astra"),
        .init(id: "gpt-6.2-astra", name: "GPT-6.2 Astra"), .init(id: "gpt-6.2-sol", name: "GPT-6.2 Sol"),
        .init(id: "gpt-6.1-sol", name: "GPT-6.1 Sol"), .init(id: "gpt-6-luna", name: "GPT-6 Luna"),
    ]
    /// What stands before the command line of a program of the person's own in its id.
    public nonisolated static let own = "program:"

    private let settings: UserDefaults

    public init(_ settings: UserDefaults = .standard) { self.settings = settings }

    /// The id of the AI. Nil: the person has not chosen yet, and is asked.
    public var mind: String? { settings.string(forKey: "mind") }

    /// `name` is what the person calls it.
    public func use(_ mind: String, name: String?) {
        if let name { settings.set(name, forKey: "mindName") } else if mind != self.mind { settings.removeObject(forKey: "mindName") }
        settings.set(mind, forKey: "mind")
    }

    /// What the person calls the AI that they have chosen.
    public var name: String {
        switch mind {
        case "claude", nil: "Claude"
        case "codex": "Codex"
        case let mind?: settings.string(forKey: "mindName") ?? Self.program(of: mind) ?? mind.capitalized
        }
    }

    /// The model that is used of an AI: the chosen one, or its first. Empty: whatever is set in its program.
    public func model(of mind: String) -> String {
        let chosen = settings.string(forKey: Self.key(mind))
        return switch mind {
        // Of these all are known, and one that is not among them does not exist any more.
        case "claude": Self.claude.first { $0.id == chosen }?.id ?? Self.claude[0].id
        case "codex": chosen ?? Self.codex[0].id
        default: chosen ?? ""
        }
    }

    public func use(model: String, of mind: String) { settings.set(model, forKey: Self.key(mind)) }

    private static func key(_ mind: String) -> String {
        switch mind {
        case "claude", "codex": mind + "Model"
        default: "model." + mind
        }
    }

    /// The name of the file, when it is a program of the person's own: "my-agent" of `program:"/My Apps/my-agent" --acp`.
    public nonisolated static func program(of mind: String) -> String? {
        guard mind.hasPrefix(own) else { return nil }
        let line = mind.dropFirst(own.count).trimmingCharacters(in: .whitespaces)
        let quote = line.first.flatMap { "\"'".contains($0) ? $0 : nil }
        let file = quote.map { line.dropFirst().prefix { [quote = $0] in $0 != quote } } ?? line.prefix { !$0.isWhitespace }
        return file.isEmpty ? nil : URL(filePath: String(file)).deletingPathExtension().lastPathComponent
    }
}
