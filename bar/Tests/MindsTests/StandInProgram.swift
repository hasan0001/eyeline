import Foundation

@testable import Minds

/// macOS checks every program that it has not seen, and everything waits for that. So all tests start the same one.
func standIn(_ name: String, in folder: URL, script: String) throws -> URL {
    let program = folder.appending(path: name)
    try script.write(to: folder.appending(path: "script"), atomically: true, encoding: .utf8)
    try FileManager.default.createSymbolicLink(
        at: program, withDestinationURL: URL(filePath: #filePath).deletingLastPathComponent().appending(path: "../stand-in").standardized)
    return program
}

/// How long nobody has said anything when an AI is asked for a note. No test waits for that: whoever looks here makes it short.
@MainActor let quiet: Duration = {
    let real = Briefing.quiet
    Briefing.quiet = .milliseconds(50)
    return real
}()
