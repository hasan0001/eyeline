import Foundation
import Testing

@testable import Sound

@MainActor struct CallsTests {
    private func changes(_ calls: Calls) -> () -> [Bool] {
        final class Told { var all: [Bool] = [] }
        let told = Told()
        calls.onChange = { told.all.append($0) }
        return { told.all }
    }

    @Test func aShortTryIsNoCallAndANewDeviceDoesNotEndOne() async {
        let calls = Calls(begins: .milliseconds(60), ends: .milliseconds(120)), told = changes(calls)
        calls.others(listen: true)
        try? await Task.sleep(for: .milliseconds(10))
        calls.others(listen: false)
        try? await Task.sleep(for: .milliseconds(200))
        #expect(told().isEmpty)
        // macOS says it again and again.
        for _ in 0..<8 {
            calls.others(listen: true)
            try? await Task.sleep(for: .milliseconds(25))
        }
        #expect(told() == [true])
        calls.others(listen: false)
        try? await Task.sleep(for: .milliseconds(10))
        calls.others(listen: true)
        try? await Task.sleep(for: .milliseconds(300))
        #expect(told() == [true])
        calls.others(listen: false)
        try? await Task.sleep(for: .milliseconds(300))
        #expect(told() == [true, false])
    }

    @Test func itselfAndWhatWaitsForSiriAreNoCall() {
        #expect(Calls.counts("com.hnc.Discord", 1) && Calls.counts("us.zoom.xos", 1) && Calls.counts("", 1))
        #expect(!Calls.counts("com.hnc.Discord", getpid()))
        #expect(!Calls.counts("dev.eyeline.bar", 1) && !Calls.counts("com.apple.CoreSpeech", 1))
    }
}
