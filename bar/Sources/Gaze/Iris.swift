import Foundation
import simd

/// The brightness of a picture. It only points into it.
struct Grey {
    let bytes: UnsafePointer<UInt8>
    let width: Int, height: Int, row: Int

    /// Between the pixels too. Beyond the edge it is as at the edge.
    func at(_ x: Double, _ y: Double) -> Double {
        let x = min(max(x, 0), Double(width) - 1.001), y = min(max(y, 0), Double(height) - 1.001)
        let left = Int(x), top = Int(y), right = x - Double(left), down = y - Double(top)
        let above = bytes + top * row + left, below = above + row
        return (Double(above[0]) * (1 - right) + Double(above[1]) * right) * (1 - down)
            + (Double(below[0]) * (1 - right) + Double(below[1]) * right) * down
    }
}

/// The round edge between the dark iris and the white of the eye.
///
/// A webcam shows an eye 40 to 60 pixels wide, and the whole way from one edge of the screen to the other moves the iris by
/// about 12 of them. So a whole pixel is far too coarse, and the edge is found between the pixels.
struct Iris: Equatable {
    var centre: SIMD2<Double>
    var radius: Double
    /// How clear the edge is, in steps of brightness.
    var clear: Double

    /// Only the sides: the lids cover the top and the bottom.
    private static let sides: [SIMD2<Double>] = stride(from: -40.0, through: 40, by: 10).flatMap { degrees in
        let angle = degrees * .pi / 180
        return [SIMD2(cos(angle), sin(angle)), SIMD2(-cos(angle), sin(angle))]
    }

    /// `near`: about where it is. `eye`: how wide the eye is, in pixels. `radius`: what it was in the pictures before.
    static func find(in picture: Grey, near: SIMD2<Double>, eye: Double, radius: Double? = nil) -> Iris? {
        guard eye >= 16 else { return nil }
        // An iris is about 12 mm wide and an eye 30.
        let sizes = radius.map { [$0 * 0.95, $0, $0 * 1.05] } ?? Array(stride(from: eye * 0.16, through: eye * 0.25, by: max(0.4, eye * 0.012)))
        var best = Iris(centre: near, radius: sizes[0], clear: -.infinity)
        func look(at centre: SIMD2<Double>, _ size: Double) {
            let clear = edge(picture, centre, size)
            if clear > best.clear { best = Iris(centre: centre, radius: size, clear: clear) }
        }
        let wide = eye * 0.16, high = eye * 0.1
        for y in stride(from: -high, through: high, by: 1) {
            for x in stride(from: -wide, through: wide, by: 1) {
                for size in sizes { look(at: near + [x, y], size) }
            }
        }
        for step in [0.5, 0.25, 0.125] {
            let from = best.centre, size = best.radius
            for y in -1...1 { for x in -1...1 { look(at: from + step * SIMD2(Double(x), Double(y)), size) } }
            if radius == nil { for other in [-step, step] { look(at: best.centre, best.radius + other) } }
        }
        // At the end of the search it is the edge of a lid, of a brow or of glasses.
        let gone = abs(best.centre - near)
        guard best.clear > 6, gone.x < wide - 0.5, gone.y < high - 0.5 else { return nil }
        // The top of the hill lies between the last steps.
        let step = 0.25, centre = best.centre, size = best.radius
        func top(_ way: SIMD2<Double>) -> Double {
            let (before, after) = (edge(picture, centre - step * way, size), edge(picture, centre + step * way, size))
            let bend = before - 2 * best.clear + after
            return bend < -1e-6 ? min(max((before - after) / (2 * bend), -1), 1) * step : 0
        }
        best.centre += [top([1, 0]), top([0, 1])]
        return best
    }

    /// How much brighter it is just outside of the circle than just inside.
    private static func edge(_ picture: Grey, _ centre: SIMD2<Double>, _ radius: Double) -> Double {
        var sum = 0.0
        for way in sides {
            let out = centre + way * radius * 1.18, inside = centre + way * radius * 0.82
            sum += picture.at(out.x, out.y) - picture.at(inside.x, inside.y)
        }
        return sum / Double(sides.count)
    }
}
