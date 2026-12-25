@preconcurrency import AVFoundation
import Foundation

/// Something that shows a person. In tests it is no camera.
protocol Source: AnyObject, Sendable {
    func start() async throws
    func stop()
    @MainActor func mirror() -> CALayer?
}

/// A camera. It is on only while somebody looks to click or sets it up, and macOS shows its light for all of that time.
final class Camera: NSObject, @unchecked Sendable, Source, AVCaptureVideoDataOutputSampleBufferDelegate {
    /// It has gone, or another program holds it.
    struct Missing: Error {}

    /// Reads one picture and forgets it. It is only used on `queue`.
    private let faces = Faces()
    private let session = AVCaptureSession()
    private let queue = DispatchQueue(label: "eyeline.camera", qos: .userInteractive)
    private let choice: CameraChoice
    /// One reading for each picture, or nil when there was no face.
    private let onReading: @Sendable (FaceReading?) -> Void

    init(_ choice: CameraChoice, onReading: @escaping @Sendable (FaceReading?) -> Void) { (self.choice, self.onReading) = (choice, onReading) }

    func start() async throws {
        try await withCheckedThrowingContinuation { (done: CheckedContinuation<Void, any Error>) in
            queue.async { [self] in done.resume(with: Result { try open() }) }
        }
    }

    private func open() throws {
        guard let device = AVCaptureDevice(uniqueID: choice.id) else { throw Missing() }
        session.beginConfiguration()
        session.inputs.forEach(session.removeInput)
        session.outputs.forEach(session.removeOutput)
        let output = AVCaptureVideoDataOutput()
        guard let input = try? AVCaptureDeviceInput(device: device), session.canAddInput(input), session.canAddOutput(output) else {
            session.commitConfiguration()
            throw Missing()
        }
        session.addInput(input)
        // The eyes are small in it, so every pixel counts.
        for size in [AVCaptureSession.Preset.hd1280x720, .high] where session.canSetSessionPreset(size) {
            session.sessionPreset = size
            break
        }
        output.videoSettings = [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_420YpCbCr8BiPlanarFullRange]
        // Rather an old picture less than a mark that lags behind the eyes.
        output.alwaysDiscardsLateVideoFrames = true
        output.setSampleBufferDelegate(self, queue: queue)
        session.addOutput(output)
        session.commitConfiguration()
        session.startRunning()
        guard session.isRunning else { throw Missing() }
    }

    func stop() {
        queue.async { [self] in
            session.stopRunning()
            session.inputs.forEach(session.removeInput)
        }
    }

    /// What it sees, for the person to sit right. Nothing of it is kept.
    @MainActor func mirror() -> CALayer? {
        let layer = AVCaptureVideoPreviewLayer(session: session)
        layer.videoGravity = .resizeAspectFill
        if let connection = layer.connection, connection.isVideoMirroringSupported {
            connection.automaticallyAdjustsVideoMirroring = false
            connection.isVideoMirrored = true
        }
        return layer
    }

    func captureOutput(_: AVCaptureOutput, didOutput sample: CMSampleBuffer, from _: AVCaptureConnection) {
        guard let picture = sample.imageBuffer else { return }
        onReading(faces.read(picture, at: sample.presentationTimeStamp.seconds))
    }
}
