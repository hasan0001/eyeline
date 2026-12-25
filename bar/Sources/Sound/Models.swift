import Foundation

/// Where the models of the ear and of the voice lie.
enum Models {
    /// Those that `scripts/ear.sh` and `scripts/voice.sh` have put on this Mac come first, because they may be newer. Then
    /// those that have come with the app, which `scripts/dmg.sh` puts there.
    static let places = [URL.applicationSupportDirectory.appending(path: "Eyeline")] + [Bundle.main.resourceURL].compactMap(\.self)

    /// The first folder with this name in which there is this file. Nil: this model is not on this Mac.
    static func folder(_ name: String, with file: String, in places: [URL] = places) -> URL? {
        places.map { $0.appending(path: name) }
            .first { FileManager.default.isReadableFile(atPath: $0.appending(path: file).path(percentEncoded: false)) }
    }
}
