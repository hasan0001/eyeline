import CoreGraphics

/// Where the orb is and what hangs from it. All in screen points, y upwards.
enum Placement {
    static let belowMenuBar: CGFloat = 8

    /// The top centre. `area` is the screen without the menu bar and the Dock.
    static func home(_ size: CGFloat, in area: CGRect) -> CGRect {
        keep(CGRect(x: area.midX - size / 2, y: area.maxY - belowMenuBar - size, width: size, height: size), inside: area)
    }

    static func keep(_ rect: CGRect, inside area: CGRect) -> CGRect {
        var rect = rect
        rect.origin.x = max(area.minX, min(rect.minX, area.maxX - rect.width)).rounded()
        rect.origin.y = max(area.minY, min(rect.minY, area.maxY - rect.height)).rounded()
        return rect
    }

    /// The area that holds most of it, or nil when it is on no screen.
    static func area(of rect: CGRect, among areas: [CGRect]) -> CGRect? {
        func shared(_ area: CGRect) -> CGFloat {
            let both = area.intersection(rect)
            return both.isNull ? 0 : both.width * both.height
        }
        guard let best = areas.max(by: { shared($0) < shared($1) }), shared(best) > 0 else { return nil }
        return best
    }

    /// Where it opens: at the place it was left, or at the top centre when that is on no screen any more.
    static func open(_ size: CGFloat, left place: CGPoint?, areas: [CGRect], pointerArea: CGRect) -> CGRect {
        if let place {
            let orb = CGRect(origin: place, size: CGSize(width: size, height: size))
            if let area = area(of: orb, among: areas) { return keep(orb, inside: area) }
        }
        return home(size, in: pointerArea)
    }

    /// Things hang below the orb, except where there is no room for them and more above.
    static func hangsDown(_ orb: CGRect, most: CGFloat, in area: CGRect) -> Bool {
        let (below, above) = (orb.minY - area.minY, area.maxY - orb.maxY)
        return below >= most || below >= above
    }

    /// The next thing after `last`, away from the orb: centred on the orb, but never beyond the edge of the screen.
    static func hang(_ size: CGSize, from orb: CGRect, after last: CGRect, gap: CGFloat, down: Bool, in area: CGRect) -> CGRect {
        keep(CGRect(x: orb.midX - size.width / 2, y: down ? last.minY - gap - size.height : last.maxY + gap,
                    width: size.width, height: size.height), inside: area)
    }
}
