import AppKit

/// The pictures of the orb and its eye. Each is drawn once for each look and then only moved.
@MainActor enum Drawing {
    /// The white of the eye, and how large the pupil is when somebody speaks loudly.
    static let eye = CGSize(width: 32, height: 19)
    static let pupil: CGFloat = 13
    /// Where the pupil goes while it works. The first is where it stays without motion.
    static let aside = [CGPoint(x: 7, y: 1.5), CGPoint(x: -7, y: 1.5), CGPoint(x: 2, y: -1)]
    /// The eye as a voice: bars that together have its outline.
    static let bars = [(-12, 6), (-6, 12), (0, 17), (6, 12), (12, 6)].map { (x: CGFloat($0), height: CGFloat($1)) }

    static func picture(_ size: CGSize, _ scale: CGFloat, _ draw: (CGContext) -> Void) -> CGImage? {
        let (width, height) = (Int((size.width * scale).rounded(.up)), Int((size.height * scale).rounded(.up)))
        guard let context = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
                                      space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        else { return nil }
        context.scaleBy(x: scale, y: scale)
        draw(context)
        return context.makeImage()
    }

    private static func square(_ side: CGFloat, _ scale: CGFloat, _ draw: (CGContext) -> Void) -> CGImage? {
        picture(CGSize(width: side, height: side), scale, draw)
    }

    // MARK: The orb

    static func ground(_ orb: Orb, _ scale: CGFloat) -> CGImage? {
        square(OrbView.size, scale) { context in
            let disc = CGRect(x: Look.orbMargin, y: Look.orbMargin, width: Look.orb, height: Look.orb)
            context.saveGState()
            context.setShadow(offset: CGSize(width: 0, height: -1.5 * scale), blur: 6 * scale, color: .hex(0x000000, 0.35))
            context.setFillColor(.hex(orb.isLit ? 0x0B6B74 : 0x24343B))
            context.fillEllipse(in: disc)
            context.restoreGState()

            context.saveGState()
            context.addEllipse(in: disc)
            context.clip()
            let colours: [CGColor] = orb.isLit ? [.hex(0x2A9FA9), .hex(0x0B6B74), .hex(0x07525A)] : [.hex(0x4C6068), .hex(0x2B3D45), .hex(0x1C2A30)]
            let light = CGGradient(colorsSpace: nil, colors: colours as CFArray, locations: [0, 0.6, 1])!
            context.drawRadialGradient(light, startCenter: CGPoint(x: disc.midX - 6, y: disc.maxY - 8), startRadius: 0,
                                       endCenter: CGPoint(x: disc.midX, y: disc.midY), endRadius: Look.orb * 0.62, options: .drawsAfterEndLocation)
            context.restoreGState()

            // A thin light edge, so that it can be told from a dark screen.
            context.setStrokeColor(.hex(0xFFFFFF, 0.28))
            context.setLineWidth(1)
            context.strokeEllipse(in: disc.insetBy(dx: 0.5, dy: 0.5))
            if orb.isAlone {
                for (width, colour) in [(3.5, CGColor.hex(0x06363C, 0.55)), (2, .hex(0x5FD3DB))] {
                    context.setStrokeColor(colour)
                    context.setLineWidth(width)
                    context.strokeEllipse(in: disc.insetBy(dx: -4, dy: -4))
                }
            }
        }
    }

    // MARK: The eye

    static func lids(_ face: Face, _ scale: CGFloat) -> CGImage? {
        square(OrbView.size, scale) { context in
            let rect = CGRect(x: (OrbView.size - eye.width) / 2, y: (OrbView.size - eye.height) / 2, width: eye.width, height: eye.height)
            context.setFillColor(.white)
            context.setStrokeColor(.white)
            context.setLineCap(.round)
            context.setLineJoin(.round)
            context.setLineWidth(2.6)
            switch face {
            case .open, .works:
                context.addPath(outline(rect, open: 1))
                context.fillPath()
            case .drowsy:
                let half = outline(rect, open: 0.42)
                context.addPath(half)
                context.fillPath()
                context.addPath(half)
                context.clip()
                context.setFillColor(iris)
                context.fillEllipse(in: CGRect(x: rect.midX - 4, y: rect.midY - 6, width: 8, height: 8))
            case .closed:
                context.addPath(lowerLid(rect))
                for (x, lean) in [(0.2, -2.6), (0.5, 0), (0.8, 2.6)] {
                    let y = rect.midY - rect.height * 2 * x * (1 - x)
                    context.move(to: CGPoint(x: rect.minX + rect.width * x, y: y))
                    context.addLine(to: CGPoint(x: rect.minX + rect.width * x + lean, y: y - 4.4))
                }
                context.strokePath()
            case .speaks:
                break
            case .asks: sign("?", context)
            case .troubled: sign("!", context)
            }
        }
    }

    static func pupil(_ scale: CGFloat) -> CGImage? {
        square(pupil, scale) { context in
            context.setFillColor(iris)
            context.fillEllipse(in: CGRect(x: 0, y: 0, width: pupil, height: pupil))
            context.setFillColor(.white)
            context.fillEllipse(in: CGRect(x: pupil * 0.56, y: pupil * 0.56, width: pupil * 0.24, height: pupil * 0.24))
        }
    }

    private static let iris = CGColor.hex(0x063F46)

    /// The outline of an eye. The upper lid closes down onto the lower one.
    private static func outline(_ rect: CGRect, open: CGFloat) -> CGPath {
        let path = CGMutablePath()
        path.addPath(lowerLid(rect))
        path.addQuadCurve(to: CGPoint(x: rect.minX, y: rect.midY), control: CGPoint(x: rect.midX, y: rect.midY + rect.height * (2 * open - 1)))
        path.closeSubpath()
        return path
    }

    private static func lowerLid(_ rect: CGRect) -> CGPath {
        let path = CGMutablePath()
        path.move(to: CGPoint(x: rect.minX, y: rect.midY))
        path.addQuadCurve(to: CGPoint(x: rect.maxX, y: rect.midY), control: CGPoint(x: rect.midX, y: rect.midY - rect.height))
        return path
    }

    private static func sign(_ text: String, _ context: CGContext) {
        let font = NSFont.systemFont(ofSize: 27, weight: .bold)
        let line = CTLineCreateWithAttributedString(NSAttributedString(string: text, attributes: [.font: font, .foregroundColor: NSColor.white]))
        let bounds = CTLineGetBoundsWithOptions(line, .useGlyphPathBounds)
        context.textPosition = CGPoint(x: OrbView.size / 2 - bounds.midX, y: OrbView.size / 2 - bounds.midY)
        CTLineDraw(line, context)
    }
}
