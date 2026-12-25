import AppKit
import BarCore
import SwiftUI

/// The two pages of the first start. The same words and measures as in `app/eye/src/start.rs`.
struct StartView: View {
    @Bindable var start: Start
    /// VoiceOver goes where the keys go.
    @AccessibilityFocusState private var spoken: Start.Spot?

    static let width: CGFloat = 560
    private static let side: CGFloat = 32
    /// So many models are seen at once, each in a line of this height.
    private static let models = 8, line: CGFloat = 38

    var body: some View {
        Looked { look in
            VStack(alignment: .leading, spacing: 0) {
                head(look).frame(height: 86, alignment: .topLeading)
                // The second page has the size of the first one, so that nothing jumps.
                all(look).opacity(start.chosen == nil ? 1 : 0).disabled(start.chosen != nil).accessibilityHidden(start.chosen != nil)
                    .frame(minHeight: 332, alignment: .topLeading)
                    .overlay { if let chosen = start.chosen { models(of: chosen, look) } }
            }
            .padding(EdgeInsets(top: 22, leading: Self.side, bottom: 28, trailing: Self.side))
            .frame(width: Self.width)
            .background(look.surface)
        }
        .onChange(of: start.focus) { spoken = start.focus }
    }

    private func head(_ look: Look) -> some View {
        HStack(alignment: .top, spacing: 18) {
            Eye().accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 4) {
                Text(title).font(.system(size: 21, weight: .semibold)).foregroundStyle(look.ink).accessibilityAddTraits(.isHeader)
                Text(note).font(.system(size: 13.5)).foregroundStyle(look.quiet)
            }
            .lineLimit(1).padding(.top, 4)
        }
    }

    private var title: String { start.chosen.map { "Which model of \($0.name)?" } ?? "Which AI should Eyeline use?" }

    private var note: String {
        if start.chosen != nil { return "You can change it whenever you like: right click on the eye." }
        return start.here.isEmpty
            ? "Eyeline needs an AI program on this Mac, and there is none yet."
            : "It works with the program and the login that you already have."
    }

    // MARK: The first page

    private func all(_ look: Look) -> some View {
        VStack(alignment: .leading, spacing: 24) {
            let here = start.here, elsewhere = start.elsewhere
            if !here.isEmpty {
                section("On this Mac", look) { Columns(all: here, spacing: 10) { card($0, look) } }
            }
            if !elsewhere.isEmpty {
                section(here.isEmpty ? "Get one of these, then come back here" : "Others that you can get", look) {
                    Columns(all: elsewhere, spacing: 14) { row($0, look) }.padding(.top, 4)
                }
            }
            section("Another program", look) { command(look) }
        }
    }

    private func section(_ name: LocalizedStringKey, _ look: Look, @ViewBuilder content: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: 9) {
            Text(name).font(.system(size: 12.5, weight: .semibold)).foregroundStyle(look.quiet).accessibilityAddTraits(.isHeader)
            content()
        }
    }

    private func card(_ provider: Provider, _ look: Look) -> some View {
        Button { start.choose(provider) } label: {
            HStack {
                Text(provider.name).font(.system(size: 16, weight: .semibold)).foregroundStyle(look.ink).lineLimit(1)
                Spacer()
                Image(systemName: "chevron.right").font(.system(size: 11, weight: .bold)).foregroundStyle(look.quiet)
            }
            .padding(.horizontal, 20)
        }
        .buttonStyle(Plate(look: look, radius: 14, height: 60, isLit: start.focus == .ai(provider.id)))
        .accessibilityLabel(provider.name)
        .accessibilityFocused($spoken, equals: .ai(provider.id))
    }

    private func row(_ provider: Provider, _ look: Look) -> some View {
        HStack {
            VStack(alignment: .leading, spacing: 2) {
                Text(provider.name).font(.system(size: 13.5, weight: .medium)).foregroundStyle(look.ink)
                Text(Self.place(provider.site)).font(.system(size: 12)).foregroundStyle(look.quiet)
            }
            .lineLimit(1).accessibilityHidden(true)
            Spacer()
            Answer("Get it", look) { start.get(provider) }
                .frame(width: 68)
                .overlay { if start.focus == .get(provider.id) { Capsule().strokeBorder(look.accent, lineWidth: 2).padding(-3) } }
                .accessibilityLabel("Get \(provider.name) at \(Self.place(provider.site))")
                .accessibilityFocused($spoken, equals: .get(provider.id))
        }
        .frame(height: 32)
    }

    /// "claude.com" of a whole address.
    private static func place(_ site: String) -> String {
        let host = URL(string: site)?.host() ?? site
        return host.hasPrefix("www.") ? String(host.dropFirst(4)) : host
    }

    private func command(_ look: Look) -> some View {
        let hasKeys = Binding { start.focus == .line } set: { start.focus = $0 ? .line : nil }
        let shape = RoundedRectangle(cornerRadius: 10)
        return HStack(spacing: 12) {
            Input(
                text: $start.line, hint: "Its command, for example my-agent --acp", isDark: false, font: .systemFont(ofSize: 13.5),
                look: look, hasKeys: hasKeys, send: start.useLine)
                .padding(.horizontal, 12)
                .frame(height: 36)
                .background(look.ink.opacity(0.055), in: shape)
                .overlay { shape.strokeBorder(start.focus == .line ? look.accent : look.edge).allowsHitTesting(false) }
            Answer("Use", look, strong: true, action: start.useLine).frame(width: 78).disabled(start.command.isEmpty)
        }
    }

    // MARK: The page with the models

    private func models(of provider: Provider, _ look: Look) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            ScrollViewReader { reader in
                ScrollView {
                    LazyVStack(spacing: 0) {
                        ForEach(provider.models, id: \.id) { line($0, isFirst: $0 == provider.models.first, look) }
                    }
                }
                .scrollBounceBehavior(.basedOnSize)
                .frame(maxHeight: CGFloat(min(provider.models.count, Self.models)) * Self.line)
                .onAppear { reader.scrollTo(start.model) }
                .onChange(of: start.model) { reader.scrollTo(start.model) }
            }
            Spacer(minLength: 0)
            if !provider.login.isEmpty {
                Text("Not logged in to \(provider.name) yet? \(provider.login)").font(.system(size: 12)).foregroundStyle(look.quiet)
                    .lineLimit(2).fixedSize(horizontal: false, vertical: true)
            }
            HStack(spacing: 10) {
                Spacer()
                Answer("Back", look, action: start.back).frame(width: 110)
                Answer("Use", look, strong: true, action: start.use).frame(width: 120)
            }
        }
    }

    private func line(_ model: Provider.Model, isFirst: Bool, _ look: Look) -> some View {
        let isPicked = model.id == start.model
        return Button { start.pick(model) } label: {
            HStack(spacing: 12) {
                Circle().fill(isPicked ? look.accent : .clear).strokeBorder(look.ink.opacity(isPicked ? 0 : 0.45)).frame(width: 16, height: 16)
                    .overlay { if isPicked { Circle().fill(look.onAccent).frame(width: 6, height: 6) } }
                Text(model.name).font(.system(size: 13.5, weight: .medium)).foregroundStyle(look.ink).lineLimit(1)
                Spacer()
                if isFirst { Text("A good start").font(.system(size: 12)).foregroundStyle(look.quiet) }
            }
            .padding(.horizontal, 12)
        }
        .buttonStyle(Line(ink: look.ink, isPicked: isPicked, height: Self.line))
        .accessibilityLabel(model.name + (isFirst ? ", a good start" : ""))
        .accessibilityAddTraits(isPicked ? .isSelected : [])
        .id(model.id)
    }
}

/// Eyeline's eye, open and lit.
private struct Eye: View {
    var body: some View {
        let scale: CGFloat = 2
        ZStack {
            ForEach([Drawing.ground(Orb(face: .open, isLit: true), scale), Drawing.lids(.open, scale)].compactMap(\.self), id: \.self) {
                Image(decorative: $0, scale: scale)
            }
            if let pupil = Drawing.pupil(scale) { Image(decorative: pupil, scale: scale).scaleEffect(0.85) }
        }
        .frame(width: Look.orb, height: Look.orb)
    }
}

/// Two beside each other.
private struct Columns<Cell: View>: View {
    var all: [Provider]
    var spacing: CGFloat
    @ViewBuilder var cell: (Provider) -> Cell

    var body: some View {
        VStack(spacing: spacing) {
            ForEach(Array(stride(from: 0, to: all.count, by: 2)), id: \.self) { first in
                HStack(spacing: 12) {
                    cell(all[first]).frame(maxWidth: .infinity)
                    if first + 1 < all.count { cell(all[first + 1]).frame(maxWidth: .infinity) } else { Color.clear.frame(height: 1) }
                }
            }
        }
    }
}

/// A large button for an AI.
private struct Plate: ButtonStyle {
    var look: Look
    var radius: CGFloat
    var height: CGFloat
    /// The keys are here.
    var isLit: Bool
    @Kept private var over = false

    func makeBody(configuration: Configuration) -> some View {
        let shape = RoundedRectangle(cornerRadius: radius)
        configuration.label
            .frame(height: height)
            .background(look.ink.opacity(configuration.isPressed ? 0.155 : over ? 0.105 : 0.055), in: shape)
            .overlay { shape.strokeBorder(over || isLit ? look.accent : look.edge, lineWidth: isLit ? 2 : 1) }
            .contentShape(shape)
            .onHover { over = $0 }
    }
}

/// A model in the list.
private struct Line: ButtonStyle {
    var ink: Color
    var isPicked: Bool
    var height: CGFloat
    @Kept private var over = false

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .frame(height: height - 2)
            .background(ink.opacity((isPicked ? 0.08 : 0) + (over ? 0.05 : 0)), in: .rect(cornerRadius: 10))
            .contentShape(.rect(cornerRadius: 10))
            .padding(.vertical, 1)
            .onHover { over = $0 }
    }
}
