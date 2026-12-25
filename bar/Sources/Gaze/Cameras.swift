@preconcurrency import AVFoundation
import Foundation

/// One line in the list of cameras, as in Zoom or Google Meet.
public struct CameraChoice: Identifiable, Hashable, Sendable {
    public let id: String
    public let name: String
    /// It exists only in a program, such as OBS, and shows what that program sends.
    public let isVirtual: Bool

    public init(id: String, name: String, isVirtual: Bool) { (self.id, self.name, self.isVirtual) = (id, name, isVirtual) }
}

/// The cameras that this computer has. In tests there are none.
@MainActor protocol CameraList: AnyObject {
    func all() -> [CameraChoice]
    /// macOS asks the person once. False: they do not want it.
    func mayUse() async -> Bool
    func open(_ choice: CameraChoice, _ onReading: @escaping @Sendable (FaceReading?) -> Void) -> any Source
    /// One came, or the one with this id has gone.
    var onChange: ((_ gone: String?) -> Void)? { get set }
}

@MainActor final class SystemCameras: CameraList {
    var onChange: ((String?) -> Void)?
    private var watches: [any NSObjectProtocol] = []

    /// The first time takes about a tenth of a second, so it is not done before somebody wants to know.
    private static func devices() -> [AVCaptureDevice] {
        AVCaptureDevice.DiscoverySession(deviceTypes: [.builtInWideAngleCamera, .external, .continuityCamera], mediaType: .video, position: .unspecified).devices
    }

    func all() -> [CameraChoice] {
        if watches.isEmpty { watch() }
        return Self.devices().map { CameraChoice(id: $0.uniqueID, name: $0.localizedName, isVirtual: Self.isVirtual($0)) }
    }

    private static func isVirtual(_ device: AVCaptureDevice) -> Bool {
        UInt32(bitPattern: device.transportType) == kAudioDeviceTransportTypeVirtual || device.modelID.localizedCaseInsensitiveContains("extension")
    }

    private func watch() {
        for (name, isGone) in [(AVCaptureDevice.wasConnectedNotification, false), (AVCaptureDevice.wasDisconnectedNotification, true)] {
            watches.append(NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) { [weak self] news in
                let id = isGone ? (news.object as? AVCaptureDevice)?.uniqueID : nil
                MainActor.assumeIsolated { self?.onChange?(id) }
            })
        }
    }

    func mayUse() async -> Bool { await AVCaptureDevice.requestAccess(for: .video) }
    func open(_ choice: CameraChoice, _ onReading: @escaping @Sendable (FaceReading?) -> Void) -> any Source { Camera(choice, onReading: onReading) }
}

/// Which cameras can be relied on. One with a loose cable, or on a hub that gives it too little power, comes and goes each
/// second: it is not offered before it has stayed for a moment, or everything would flicker.
struct Present {
    private var here: [(choice: CameraChoice, since: Double)]?
    private var losses: [(id: String, name: String, time: Double)] = []

    /// So long must one stay that was not there in the beginning.
    static let settles = 1.5
    /// So often within `span` is no accident.
    static let often = 3
    static let span = 10.0

    /// `gone`: the camera that has just been lost, also when it is back already.
    mutating func see(_ all: [CameraChoice], gone: String? = nil, at time: Double) {
        guard let before = here else { return here = all.map { ($0, -.infinity) } }
        for one in before where one.choice.id == gone || !all.contains(where: { $0.id == one.choice.id }) {
            losses.append((one.choice.id, one.choice.name, time))
        }
        losses = losses.filter { time - $0.time < 2 * Self.span }
        here = all.map { one in
            guard one.id != gone, let known = before.first(where: { $0.choice.id == one.id }) else { return (one, time) }
            return (one, known.since)
        }
    }

    func steady(at time: Double) -> [CameraChoice] { (here ?? []).filter { time - $0.since >= Self.settles }.map(\.choice) }

    /// The name of one that comes and goes.
    func loose(at time: Double) -> String? {
        let lately = losses.filter { time - $0.time < Self.span }
        return lately.last { last in lately.count { $0.id == last.id } >= Self.often }?.name
    }
}
