import CoreImage
import Foundation
import ImageIO
import Testing
import UniformTypeIdentifiers
@testable import Gaze

/// A picture as the webcam gives it: 1280 x 720, brightness and colour apart.
private func asWebcam(_ file: URL, zoom: CGFloat = 1) -> CVPixelBuffer? {
    guard let image = CIImage(contentsOf: file) else { return nil }
    var buffer: CVPixelBuffer?
    let kind = kCVPixelFormatType_420YpCbCr8BiPlanarFullRange
    CVPixelBufferCreate(nil, 1280, 720, kind, [kCVPixelBufferIOSurfacePropertiesKey: [:]] as CFDictionary, &buffer)
    let size = max(1280 / image.extent.width, 720 / image.extent.height) * zoom
    let fitted = image.transformed(by: .init(scaleX: size, y: size))
    let moved = fitted.transformed(by: .init(translationX: (1280 - fitted.extent.width) / 2, y: (720 - fitted.extent.height) / 2))
    if let buffer { CIContext().render(moved.composited(over: CIImage(color: .gray)), to: buffer, bounds: CGRect(x: 0, y: 0, width: 1280, height: 720), colorSpace: nil) }
    return buffer
}

/// Real faces are in no repository. This one is for whoever has some: `EYELINE_FACES=folder swift test --filter realFaces`.
@Test(.enabled(if: ProcessInfo.processInfo.environment["EYELINE_FACES"] != nil)) func realFaces() throws {
    let folder = URL(filePath: ProcessInfo.processInfo.environment["EYELINE_FACES"]!)
    var seen = 0, times: [Duration] = []
    for file in try FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil).sorted(by: { $0.path < $1.path }) where file.pathExtension == "jpg" {
        guard let picture = asWebcam(file) else { continue }
        let faces = Faces()
        _ = faces.read(picture, at: 0)
        var face: FaceReading?
        times.append(ContinuousClock().measure { face = faces.read(picture, at: 1) })
        guard let face else { print(file.lastPathComponent, "no eyes"); continue }
        seen += 1
        let n = { (v: Double) in String(format: "%.3f", v) }
        print(file.lastPathComponent, "span", Int(face.span * 1280), "px  iris", n(face.left.iris.x), n(face.left.iris.y), "|", n(face.right.iris.x), n(face.right.iris.y), " open", n(face.left.open), n(face.right.open), " turn", n(face.yaw), n(face.pitch), n(face.roll))
        if let out = ProcessInfo.processInfo.environment["EYELINE_MARKED"] { draw(picture, to: URL(filePath: out).appending(path: file.deletingPathExtension().lastPathComponent + ".png")) }
    }
    print("eyes in \(seen), usual time \(times.sorted()[times.count / 2])")
}

/// Both eyes, four times as large, with what was found.
private func draw(_ picture: CVPixelBuffer, to file: URL) {
    let faces = Faces()
    guard let face = faces.read(picture, at: 0), let marks = faces.last else { return }
    let box = CGRect(x: face.place.x * 1280 - 130, y: face.place.y * 720 - 45, width: 260, height: 90)
    let image = CIImage(cvPixelBuffer: picture).cropped(to: CGRect(x: box.minX, y: 720 - box.maxY, width: box.width, height: box.height))
    guard let part = CIContext().createCGImage(image, from: image.extent),
          let context = CGContext(data: nil, width: 1040, height: 360, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return }
    context.draw(part, in: CGRect(x: 0, y: 0, width: 1040, height: 360))
    func at(_ p: SIMD2<Double>) -> CGPoint { CGPoint(x: (p.x + 0.5 - box.minX) * 4, y: 360 - (p.y + 0.5 - box.minY) * 4) }
    for (iris, edge) in marks {
        context.setStrokeColor(CGColor(red: 0, green: 1, blue: 0.4, alpha: 1))
        context.addLines(between: edge.map(at) + [at(edge[0])])
        context.strokePath()
        guard let iris else { continue }
        context.setStrokeColor(CGColor(red: 1, green: 0.9, blue: 0, alpha: 1))
        let c = at(iris.centre), r = iris.radius * 4
        context.strokeEllipse(in: CGRect(x: c.x - r, y: c.y - r, width: 2 * r, height: 2 * r))
        context.strokeEllipse(in: CGRect(x: c.x - 2, y: c.y - 2, width: 4, height: 4))
    }
    if let done = context.makeImage(), let to = CGImageDestinationCreateWithURL(file as CFURL, UTType.png.identifier as CFString, 1, nil) {
        CGImageDestinationAddImage(to, done, nil)
        CGImageDestinationFinalize(to)
    }
}
