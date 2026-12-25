import AppKit
import BarCore
import SwiftUI

/// What could be meant, shown so large and so far apart that a webcam can tell which one they look at. They look at it and
/// blink again, or click it as usual.
@MainActor final class GazeChoice {
    let labels: [String]
    /// From the top left of the screen, in points.
    let frames: [CGRect]
    private(set) var lit: Int?
    var onClick: ((Int) -> Void)?
    /// They want none of them.
    var onLeave: (() -> Void)?

    private let screen: CGRect
    private var window: FloatingPanel?
    private let model = Model()
    private var leaving: Task<Void, any Error>?

    @Observable final class Model { var lit: Int?; var isNew = true }

    static let stays = Duration.seconds(12)

    init(_ things: [Thing], on screen: CGRect, reach: Double, shows: Bool) {
        self.screen = screen
        labels = things.map(Self.name)
        frames = Self.places(things.count, on: screen.size, reach: reach)
        if shows { show() }
        leaving = Task { [weak self] in
            try await Task.sleep(for: Self.stays)
            self?.onLeave?()
        }
    }

    private static func name(_ thing: Thing) -> String {
        let label = thing.label.split(whereSeparator: \.isNewline).joined(separator: " ")
        return label.isEmpty ? "A \(thing.role) without a name" : label
    }

    /// Around the middle of the screen, where the eyes are followed best. Their middles are two misses apart, if there is room.
    static func places(_ count: Int, on screen: CGSize, reach: Double) -> [CGRect] {
        let columns = count <= 3 ? count : count == 4 ? 2 : 3, rows = (count + columns - 1) / columns, gap = 32.0
        let width = min(max(320, 2.2 * reach), (screen.width - 160 - gap * Double(columns - 1)) / Double(columns))
        let height = min(max(170, 2.2 * reach), (screen.height - 220 - gap * Double(rows - 1)) / Double(rows))
        let all = CGSize(width: Double(columns) * (width + gap) - gap, height: Double(rows) * (height + gap) - gap)
        return (0..<count).map { number in
            let row = number / columns, inRow = min(columns, count - row * columns)
            let start = (screen.width - (Double(inRow) * (width + gap) - gap)) / 2
            return CGRect(x: start + Double(number % columns) * (width + gap), y: (screen.height - all.height) / 2 + Double(row) * (height + gap), width: width, height: height)
        }
    }

    func look(at point: CGPoint) {
        lit = near(point)
        if model.lit != lit { model.lit = lit }
    }

    /// Nil: they looked beside all of them.
    func pick(at point: CGPoint) -> Int? { near(point) }

    private func near(_ point: CGPoint) -> Int? {
        func far(_ frame: CGRect) -> Double { hypot(max(frame.minX - point.x, 0, point.x - frame.maxX), max(frame.minY - point.y, 0, point.y - frame.maxY)) }
        guard let best = frames.indices.min(by: { far(frames[$0]) < far(frames[$1]) }), far(frames[best]) < 0.6 * frames[best].height else { return nil }
        return best
    }

    func close() {
        leaving?.cancel()
        window?.orderOut(nil)
        window = nil
    }

    private func show() {
        let view = FirstClickView(rootView: AnyView(ChoiceView(labels: labels, frames: frames, model: model) { [weak self] in self?.onClick?($0) }
            leave: { [weak self] in self?.onLeave?() }))
        view.frame = CGRect(origin: .zero, size: screen.size)
        let window = FloatingPanel("Eyeline: which one", view)
        window.level = .screenSaver
        window.setFrame(screen, display: true)
        window.orderFrontRegardless()
        self.window = window
    }
}

struct ChoiceView: View {
    let labels: [String], frames: [CGRect]
    let model: GazeChoice.Model
    let click: (Int) -> Void
    let leave: () -> Void
    private let look = Look(dark: true, contrast: false, opaque: true)

    var body: some View {
        ZStack(alignment: .topLeading) {
            Color.black.opacity(0.72).onTapGesture(perform: leave)
            ForEach(labels.indices, id: \.self) { number in
                let isLit = model.lit == number
                Button { click(number) } label: {
                    Text(labels[number]).font(.system(size: 26, weight: .semibold)).multilineTextAlignment(.center).lineLimit(3)
                        .foregroundStyle(isLit ? .white : look.ink).padding(24)
                        .frame(width: frames[number].width, height: frames[number].height)
                        .background(isLit ? look.accent : look.surface, in: RoundedRectangle(cornerRadius: 22))
                        .overlay { RoundedRectangle(cornerRadius: 22).strokeBorder(isLit ? Color(hex: 0x5FE0EC) : look.edge, lineWidth: isLit ? 3 : 1) }
                }
                .buttonStyle(.plain)
                .offset(x: frames[number].minX, y: frames[number].minY)
            }
            Text(labels.count == 1 ? "Look at it and blink long to click it. Look away and blink long to leave it." : "Which one? Look at it and blink long.")
                .font(.system(size: 20)).foregroundStyle(look.quiet)
                .frame(maxWidth: .infinity).offset(y: (frames.map(\.minY).min() ?? 0) - 60)
        }
    }
}
