import Foundation

/// Eyeline's engine, whose app this one lies in. `EYELINE_APP` may name another app or program.
struct Engine {
    let app: URL
    var program: URL { app.pathExtension == "app" ? app.appending(path: "Contents/MacOS/eyeline") : app }
    let address: URL

    init(environment: [String: String] = ProcessInfo.processInfo.environment) {
        app = environment["EYELINE_APP"].map { URL(filePath: $0) }
            ?? Bundle.main.bundleURL.deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        address = environment["EYELINE_URL"].flatMap(URL.init) ?? URL(string: "http://127.0.0.1:7878")!
    }

    func start() { run("--background") }

    /// Eyeline's window, a page in the browser: there one lets AIs click and type, pauses, and sees who is watching. When the
    /// engine does not run, this starts it.
    func showPage() { run("--window") }

    private func run(_ option: String) {
        let start = Process()
        let options = [option, "--port", String(address.port ?? 7878)]
        if app.pathExtension == "app" {
            // As an app of its own, it has its own permission to see the screen.
            start.executableURL = URL(filePath: "/usr/bin/open")
            // The page is meant to come to the front, and the engine alone is not.
            start.arguments = (option == "--window" ? [] : ["-g"]) + ["-n", app.path, "--args"] + options
        } else {
            start.executableURL = program
            start.arguments = options
        }
        try? start.run()
    }
}
