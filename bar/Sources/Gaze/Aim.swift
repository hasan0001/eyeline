import CoreGraphics
import Foundation
import simd

/// What the person means among the things that can be clicked, when their eyes are only roughly known.
public struct Aim: Sendable, Equatable {
    /// One of the things, with its number in the list and where it is on the screen, in points from the top left.
    public struct Target: Sendable, Equatable {
        public var id: Int
        public var frame: CGRect
        public init(id: Int, frame: CGRect) { (self.id, self.frame) = (id, frame) }
    }

    public enum Answer: Sendable, Equatable {
        case nothing
        case one(Target)
        /// These could be meant, the likeliest first.
        case several([Target])
    }

    /// The one that is marked.
    public private(set) var chosen: Target?
    public init() {}

    /// How far it is from the place to the thing. Inside of a large one it is a little more than inside of a small one, which
    /// lies on top of it.
    private static func far(_ place: CGPoint, _ target: Target) -> Double {
        let frame = target.frame
        let beside = hypot(max(frame.minX - place.x, 0, place.x - frame.maxX), max(frame.minY - place.y, 0, place.y - frame.maxY))
        let inside = hypot(place.x - frame.midX, place.y - frame.midY)
        return beside + 0.15 * min(inside, 400)
    }

    /// Which one to mark. It stays with the last one until another is clearly nearer, so that the mark does not jump between two.
    public mutating func look(at place: CGPoint, _ targets: [Target], reach: Double) -> Target? {
        let near = targets.map { ($0, Self.far(place, $0)) }.filter { $0.1 <= 1.6 * reach }
        guard let best = near.min(by: { $0.1 < $1.1 }) else { chosen = nil; return nil }
        if let chosen, let now = near.first(where: { $0.0.id == chosen.id }), now.1 < best.1 + 0.3 * reach {
            self.chosen = now.0
        } else {
            chosen = best.0
        }
        return chosen
    }

    /// What a click means. One, when no other is nearly as near. `reach`: how far beside it usually is, in points.
    public func click(at place: CGPoint, _ targets: [Target], reach: Double, most: Int = 6) -> Answer {
        var near = targets.map { ($0, Self.far(place, $0)) }.filter { $0.1 <= 1.6 * reach }.sorted { $0.1 < $1.1 }
        guard let first = near.first else { return .nothing }
        near = near.filter { $0.1 <= first.1 + reach }
        // Things that lie on each other in the same place are one for the eyes.
        var different: [Target] = []
        for (target, _) in near where !different.contains(where: { $0.frame.insetBy(dx: -3, dy: -3).contains(target.frame) && target.frame.width > 0.8 * $0.frame.width }) {
            different.append(target)
        }
        return different.count == 1 ? .one(different[0]) : .several(Array(different.prefix(most)))
    }

    public mutating func forget() { chosen = nil }
}
