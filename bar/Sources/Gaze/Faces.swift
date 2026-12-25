import CoreGraphics
import CoreVideo
import Foundation
import simd
import Vision

/// Finds the eyes in the pictures of the webcam, with the face finder that macOS has built in. All of it happens on this Mac.
final class Faces {
    private let sequence = VNSequenceRequestHandler()
    /// The size of an iris does not change while somebody sits there. That steadies the search.
    private var radius: [Double?] = [nil, nil]
    /// What was found in the last picture, for looking at it in a test.
    private(set) var last: [(iris: Iris?, edge: [SIMD2<Double>])]?

    /// Nil when there is no face, or its eyes cannot be made out. `picture`: what the camera gives, with the brightness first.
    func read(_ picture: CVPixelBuffer, at time: Double) -> FaceReading? {
        let find = VNDetectFaceRectanglesRequest()
        try? sequence.perform([find], on: picture)
        // Who sits at the computer is nearest.
        guard let face = find.results?.max(by: { $0.boundingBox.width < $1.boundingBox.width }), face.boundingBox.width > 0.08 else { return gone() }
        let marks = VNDetectFaceLandmarksRequest()
        marks.inputFaceObservations = [face]
        try? sequence.perform([marks], on: picture)
        guard let seen = marks.results?.first, let points = seen.landmarks, let one = points.leftEye, let other = points.rightEye else { return gone() }

        CVPixelBufferLockBaseAddress(picture, .readOnly)
        defer { CVPixelBufferUnlockBaseAddress(picture, .readOnly) }
        guard CVPixelBufferGetPlaneCount(picture) > 0, let base = CVPixelBufferGetBaseAddressOfPlane(picture, 0) else { return nil }
        let grey = Grey(
            bytes: base.assumingMemoryBound(to: UInt8.self), width: CVPixelBufferGetWidthOfPlane(picture, 0),
            height: CVPixelBufferGetHeightOfPlane(picture, 0), row: CVPixelBufferGetBytesPerRowOfPlane(picture, 0))
        let size = CGSize(width: grey.width, height: grey.height)
        func places(_ region: VNFaceLandmarkRegion2D) -> [SIMD2<Double>] {
            // Vision counts from the bottom.
            region.pointsInImage(imageSize: size).map { [$0.x, size.height - $0.y] }
        }
        last = []
        guard let left = eye(places(one), points.leftPupil.flatMap { places($0).first }, in: grey, 0),
              let right = eye(places(other), points.rightPupil.flatMap { places($0).first }, in: grey, 1) else { return nil }
        let middle = (left.middle + right.middle) / 2
        return FaceReading(
            time: time, left: left.eye, right: right.eye,
            yaw: seen.yaw?.doubleValue ?? 0, pitch: seen.pitch?.doubleValue ?? 0, roll: seen.roll?.doubleValue ?? 0,
            place: middle / [size.width, size.height], span: simd_length(left.middle - right.middle) / size.width)
    }

    private func gone() -> FaceReading? {
        (radius, last) = ([nil, nil], nil)
        return nil
    }

    private func eye(_ edge: [SIMD2<Double>], _ pupil: SIMD2<Double>?, in picture: Grey, _ side: Int) -> (eye: FaceReading.Eye, middle: SIMD2<Double>)? {
        guard let eye = Outline(edge) else { return nil }
        // Closed eyes have no iris, and that is no fault: how far they are open is still known.
        let found = Iris.find(in: picture, near: pupil ?? eye.middle, eye: eye.width, radius: radius[side])
        if let found { radius[side] = radius[side].map { 0.95 * $0 + 0.05 * found.radius } ?? found.radius }
        last?.append((found, edge))
        return (.init(iris: eye.inside(found?.centre ?? pupil ?? eye.middle), open: eye.open), eye.middle)
    }
}

/// The line around an eye.
struct Outline {
    let middle: SIMD2<Double>, width: Double, open: Double
    private let along: SIMD2<Double>

    init?(_ edge: [SIMD2<Double>]) {
        guard edge.count >= 6, let first = edge.min(by: { $0.x < $1.x }), let last = edge.max(by: { $0.x < $1.x }) else { return nil }
        let line = last - first
        (middle, width) = ((first + last) / 2, simd_length(line))
        guard width > 1 else { return nil }
        along = line / width
        // What is inside of the line, spread over the width. One point that is wrong counts little.
        var area = 0.0
        for (one, next) in zip(edge, edge.dropFirst() + [edge[0]]) { area += one.x * next.y - next.x * one.y }
        open = abs(area) / 2 / (width * width)
    }

    /// Seen from the middle, in widths of the eye.
    func inside(_ place: SIMD2<Double>) -> SIMD2<Double> {
        let way = place - middle
        return [simd_dot(way, along) / width, simd_dot(way, [-along.y, along.x]) / width]
    }
}
