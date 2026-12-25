import Foundation

/// Writes down how sure the ears were whose voice it was, and in which language: numbers only, no words and no sound. A small
/// file on this Mac.
final class HearingNotes {
    private let file: FileHandle?

    init?(_ place: URL = .applicationSupportDirectory.appending(path: "Eyeline/hearing.log")) {
        let path = place.path(percentEncoded: false)
        let size = (try? FileManager.default.attributesOfItem(atPath: path)[.size] as? Int) ?? 0
        if size > 400_000 || !FileManager.default.fileExists(atPath: path) {
            FileManager.default.createFile(atPath: path, contents: nil, attributes: [.posixPermissions: 0o600])
        }
        file = try? FileHandle(forWritingTo: place)
        guard file != nil else { return nil }
        _ = try? file?.seekToEnd()
    }

    func write(_ what: String, _ seconds: Double, _ likeness: Float?, _ level: Float, _ isCleaned: Bool, _ answer: Whose.Answer) {
        write(String(format: "%@\t%.2f s\t%.2f\t%.0f dB\t%@\t%@", what, seconds, likeness ?? .nan, level, isCleaned ? "cleaned" : "", "\(answer)"))
    }

    func write(_ numbers: String) {
        let time = Date.now.formatted(.iso8601.time(includingFractionalSeconds: true))
        try? file?.write(contentsOf: Data("\(time)\t\(numbers)\n".utf8))
    }
}
