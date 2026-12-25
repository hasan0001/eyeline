import Foundation
import Testing
@testable import Sound

/// On the Mac of somebody else the models come with the app. Where both are, those that were put on this Mac later count.
@Test func theModelsAreFoundInBothPlaces() throws {
    let folder = FileManager.default.temporaryDirectory.appending(path: "models-\(UUID().uuidString)")
    defer { try? FileManager.default.removeItem(at: folder) }
    let places = ["mac", "app"].map { folder.appending(path: $0) }
    func find() -> String? { Models.folder("voice/phonon", with: "model", in: places)?.path(percentEncoded: false) }
    #expect(find() == nil)
    for place in places.reversed() {
        let voice = place.appending(path: "voice/phonon")
        // Not complete yet.
        try FileManager.default.createDirectory(at: voice, withIntermediateDirectories: true)
        #expect(find() != voice.path(percentEncoded: false))
        try Data().write(to: voice.appending(path: "model"))
        #expect(find() == voice.path(percentEncoded: false))
    }
}
