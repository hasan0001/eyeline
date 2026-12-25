import AppKit
import BarCore
import SwiftUI
import Testing
@testable import Panel

private struct Scene {
    var name: String
    var typed: String?
    /// The orb is at the bottom left, not at the top centre.
    var isLow = false
    var set: @MainActor (BarPanel, BarState) -> Void = { _, _ in }
}

private let long = """
    I found three flights that fit. The first leaves at 7:40 and lands at 10:05, with one bag included. The second leaves at noon \
    and is forty euros cheaper, but it stops for two hours in Vienna. Shall I open the booking page for it?
    """

private let scenes = [
    Scene(name: "calm"),
    Scene(name: "waking") { $1.mode = .waking; $1.hears = false },
    Scene(name: "muted") { $1.mode = .muted; $1.hears = false },
    Scene(name: "hearing") { $1.level = 0.6; $1.heard = "Can you open the invoice from March and tell me how much it was" },
    Scene(name: "understood") { $1.heard = "Open Notes and write"; $1.doing = "Opening Notes" },
    Scene(name: "thinking") { $1.mode = .thinking },
    Scene(name: "working") { $1.mode = .thinking; $1.doing = "Searching the web" },
    Scene(name: "speaking") { $1.mode = .speaking; $1.reply = "Done. The invoice is in your Documents folder. " },
    Scene(name: "speaking-long") { $1.mode = .speaking; $1.reply = long.split(separator: ". ")[1] + ". " },
    Scene(name: "speaking-muted") { $1.mode = .speaking; $1.hears = false; $1.reply = "It is ten past nine in Lisbon. " },
    Scene(name: "asking") {
        $1.mode = .asking
        $1.question = .init(id: "1", text: "Claude wants to delete the folder \"Old invoices\" with 214 files.")
    },
    Scene(name: "asking-long") {
        $1.mode = .asking
        $1.question = .init(id: "1", text: "Codex wants to run: " + (1...14).map {
            "find ~/Documents/Scans-\($0) -name '*.pdf' -mtime +365 -print0 | xargs -0 rm -f" }.joined(separator: " && "))
    },
    Scene(name: "problem") {
        $1.hears = false
        $1.problem = "Claude cannot be reached. Check the internet connection."
    },
    Scene(name: "signed-out") {
        $0.offer("ChatGPT") {}
        ($1.problem, $1.signIn) = ("You are signed out of Claude.", .needed)
    },
    Scene(name: "signing-in") {
        ($1.problem, $1.signIn) = ("Approve it on the page in your browser. Then I go on by myself.", .waiting)
    },
    Scene(name: "typing", typed: ""),
    Scene(name: "typed", typed: "What is on my calendar today?") { $1.mode = .thinking; $1.doing = "Clicking" },
    Scene(name: "switching") { panel, _ in panel.model.toggleWorksAlone() },
    Scene(name: "alone") { $1.worksAlone = true },
    Scene(name: "alone-working") { $1.worksAlone = true; $1.mode = .thinking; $1.doing = "Typing" },
    Scene(name: "tasks") { $1.tasks = errands },
    Scene(name: "what-the-tasks-are") { panel, state in
        state.tasks = errands
        panel.model.listTasks()
    },
    Scene(name: "answer") { panel, state in state.reply = long + " "; panel.model.reread() },
    Scene(name: "low", isLow: true) { $1.mode = .speaking; $1.reply = "It is ten past nine in Lisbon, and the library there opens in an hour. " },
]

/// Many small things with hard edges, the worst that can be behind it.
private struct Crowd: View {
    var body: some View {
        Canvas { context, size in
            for i in 0..<360 {
                let place = CGRect(x: Double(i * 71 % 97) / 97 * size.width, y: Double(i * 53 % 89) / 89 * size.height,
                                   width: 20 + Double(i * 13 % 60), height: 8 + Double(i * 29 % 50))
                context.fill(Path(place), with: .color(Color(hue: 0.15 + Double(i * 37 % 100) / 100 * 0.75, saturation: 0.8, brightness: i % 3 == 0 ? 1 : 0.35)))
                if i % 4 == 0 {
                    context.draw(Text(verbatim: "Words \(i)").font(.system(size: 17, weight: .bold)).foregroundStyle(i % 8 == 0 ? .white : .black),
                                 at: CGPoint(x: place.midX, y: place.midY))
                }
            }
        }
        .background(.white)
    }
}

/// Pictures to look at, written to a folder: `BAR_PICTURES=<folder> swift test --filter pictures`. They are made of what the
/// real panel shows, at the places where it shows it.
@Test(.enabled(if: ProcessInfo.processInfo.environment["BAR_PICTURES"] != nil),
      arguments: ["light", "dark", "contrast-light", "contrast-dark", "opaque-light", "opaque-dark"])
@MainActor func pictures(look: String) async throws {
    let folder = URL(filePath: ProcessInfo.processInfo.environment["BAR_PICTURES"]!)
    let appearance: NSAppearance.Name = look.hasSuffix("dark") ? .darkAqua : .aqua, size = CGSize(width: 480, height: 540)
    var grounds: [(String, CGImage)] = []
    for (name, view) in [("white", AnyView(Color.white)), ("black", AnyView(Color.black)), ("crowd", AnyView(Crowd()))] {
        grounds.append((name, try await Offscreen.image(view, size)))
    }
    for scene in scenes {
        let fixture = Fixture(), panel = fixture.panel
        try await fixture.wait { panel.model.isNews }
        // Nobody needs to see "Listening" in each of them.
        try await fixture.wait { !panel.model.isNews && !panel.pill.isThere }
        if scene.isLow {
            let bottom = CGPoint(x: panel.orb.midX, y: try #require(NSScreen.main).visibleFrame.minY + 2)
            panel.drag(to: CGPoint(x: panel.orb.midX, y: panel.orb.midY))
            panel.drag(to: bottom)
        }
        (panel.model.typing, panel.model.draft) = (scene.typed != nil, scene.typed ?? "")
        scene.set(panel, fixture.state)
        try await fixture.settle(.milliseconds(scene.name.hasPrefix("asking") ? 900 : 100))

        let orb = OrbView()
        orb.show(Orb(fixture.state))
        orb.show(loudness: Orb.loudness(fixture.state.level))
        var parts = [(try await Offscreen.image(orb, orb.frame.size, appearance), panel.window.frame)]
        for piece in panel.pieces where piece.isThere {
            let view = piece.host.rootView
                .environment(\._colorSchemeContrast, look.hasPrefix("contrast") ? .increased : .standard)
                .environment(\._accessibilityReduceTransparency, look.hasPrefix("opaque"))
            parts.append((try await Offscreen.image(view, piece.window.frame.size, appearance), piece.window.frame))
        }
        let origin = CGPoint(x: panel.orb.midX - size.width / 2, y: scene.isLow ? panel.orb.minY - 20 : panel.orb.maxY + 20 - size.height)
        for (name, ground) in grounds {
            let picture = try #require(Drawing.picture(size, 2) { context in
                context.draw(ground, in: CGRect(origin: .zero, size: size))
                for (image, frame) in parts { context.draw(image, in: frame.offsetBy(dx: -origin.x, dy: -origin.y)) }
            })
            let png = try #require(NSBitmapImageRep(cgImage: picture).representation(using: .png, properties: [:]))
            try png.write(to: folder.appending(path: "\(scene.name)-\(look)-\(name).png"))
        }
        panel.close()
    }
    // Eyeline's pointer, and beside it the user's, which it must not be taken for.
    let deeds: [Hand.Doing] = [.click, .type, .scroll, .key, .drag, .open]
    for (name, ground) in grounds where look == "light" {
        let picture = try #require(Drawing.picture(CGSize(width: 480, height: 300), 2) { context in
            context.draw(ground, in: CGRect(origin: .zero, size: size))
            for (index, doing) in deeds.enumerated() {
                let place = CGRect(x: 60 + CGFloat(index % 3) * 130, y: 170 - CGFloat(index / 3) * 110, width: HandCursor.side, height: HandCursor.side)
                for image in [doing == .click ? Drawing.ring(2) : nil, Drawing.drop(2), Drawing.sign(doing, 2)] {
                    if let image { context.draw(image, in: place) }
                }
            }
            var arrow = CGRect(origin: CGPoint(x: 20, y: 240), size: NSCursor.arrow.image.size)
            if let image = NSCursor.arrow.image.cgImage(forProposedRect: &arrow, context: nil, hints: nil) { context.draw(image, in: arrow) }
        })
        let png = try #require(NSBitmapImageRep(cgImage: picture).representation(using: .png, properties: [:]))
        try png.write(to: folder.appending(path: "pointer-\(look)-\(name).png"))
    }
}
