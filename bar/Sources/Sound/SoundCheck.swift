import BarCore

/// Tries the real microphone and speakers together, with a person at the Mac and without earphones. It speaks aloud and
/// prints what it finds. This is the one thing the tests cannot do.
@MainActor public func checkSound() async throws {
    let room = Room()
    let ears = Listener(microphone: room)
    let voice = Speaker(room: room)
    let clock = ContinuousClock()
    var heard: [String] = []
    var loudest: Float = 0
    ears.onHeard = {
        switch $0 {
        case .level(let level): loudest = max(loudest, level)
        case .words(let words): heard.append(words)
        case .said, .knowsOwner, .guess: break
        case .failed(let reason): print("FAILED: \(reason)")
        }
    }
    func say(_ text: String, thenWait seconds: Int) async throws {
        heard = []
        loudest = 0
        await withCheckedContinuation { done in
            voice.onSilence = {
                voice.onSilence = nil
                done.resume()
            }
            voice.say(text)
        }
        try await Task.sleep(for: .seconds(seconds))
    }

    print("Take off your earphones and play some music quietly in another app. Starting in 5 seconds.")
    try await Task.sleep(for: .seconds(5))
    let start = clock.now
    try await ears.open()
    print("The microphone opened in \(clock.now - start). Echo cancelling: \(room.takesVoiceOut ? "on" : "NOT AVAILABLE").")
    print("Listen: is the music as loud as before?")
    try await Task.sleep(for: .seconds(5))

    print("\n1. Stop the music and be quiet.")
    try await Task.sleep(for: .seconds(4))
    try await say("Nobody else is speaking now. A blue elephant walks slowly over the long bridge to the market.", thenWait: 3)
    print(heard.isEmpty ? "PASS: it did not hear itself." : "FAIL: it heard itself say \"\(heard.last!)\".")
    print("Loudest sound it let through: \(Int(loudest * 100)) of 100.")

    print("\n2. While the voice speaks, say: \"Stop, open the timeline.\"")
    try await Task.sleep(for: .seconds(3))
    try await say(
        "I will go on speaking for a while, so that you can speak at the same time. Please say your sentence now. "
            + "I am still speaking, and I go on until this little text is over, whatever you say to me.", thenWait: 3)
    let understood = heard.contains { $0.lowercased().contains("timeline") }
    print("\(understood ? "PASS" : "FAIL"): it heard \"\(heard.last ?? "nothing")\".")

    ears.close()
    print("\n3. The microphone is closed. The orange dot at the top of the screen goes out.")
    try await say("The microphone is off now, and you can still hear me.", thenWait: 0)
}
