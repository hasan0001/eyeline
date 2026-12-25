import simd

/// What one picture of the webcam tells about the eyes. The picture itself is forgotten.
public struct FaceReading: Sendable, Equatable, Codable {
    public struct Eye: Sendable, Equatable, Codable {
        /// Where the iris is, seen from the middle between the corners of the eye, in widths of the eye. The line between the
        /// corners counts as level, so a tilted head changes nothing.
        public var iris: SIMD2<Double>
        /// How far it is open, in widths of the eye.
        public var open: Double

        public init(iris: SIMD2<Double>, open: Double) { (self.iris, self.open) = (iris, open) }
    }

    /// In seconds.
    public var time: Double
    public var left: Eye, right: Eye
    /// How the head is turned, in radians.
    public var yaw: Double, pitch: Double, roll: Double
    /// The middle between the eyes, 0 to 1 in the picture, and how far apart they are, in widths of the picture. That is how
    /// near the person sits.
    public var place: SIMD2<Double>
    public var span: Double

    public init(
        time: Double, left: Eye, right: Eye, yaw: Double = 0, pitch: Double = 0, roll: Double = 0,
        place: SIMD2<Double> = [0.5, 0.5], span: Double = 0.09
    ) {
        (self.time, self.left, self.right) = (time, left, right)
        (self.yaw, self.pitch, self.roll, self.place, self.span) = (yaw, pitch, roll, place, span)
    }

    var open: Double { (left.open + right.open) / 2 }
}
