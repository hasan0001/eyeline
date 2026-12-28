import Foundation
import Testing

@testable import Minds

/// The same as in `app/mind/src/rest.rs`.
@MainActor @Suite struct RestTests {
    private func with(_ check: (Rest) -> Void) throws {
        let folder = FileManager.default.temporaryDirectory.appending(path: "rest-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        check(Rest(folder: folder))
    }

    /// How many steps the act in the file has, or nil without one.
    private func kept(_ rest: Rest) -> Int? {
        guard let kept = try? Data(contentsOf: rest.file) else { return nil }
        let args = (try? JSONSerialization.jsonObject(with: kept) as? [String: Any])?["args"] as? [String: Any]
        return (args?["actions"] as? [Any])?.count
    }

    private func fills(_ count: Int) -> [String: Any] { ["actions": Array(repeating: ["type": "type", "text": "4"], count: count)] }

    /// The connector does none that is older, so the AI would lose a step with it.
    @Test func nobodyHearsOfOneThatIsOld() throws {
        try with { rest in
            rest.keep([fills(3)])
            #expect(rest.before.contains("3 steps"))
            rest.at -= 170
            rest.isInterrupted([])
            #expect(rest.before == "" && kept(rest) == nil)
            rest.keep([["rest": true]])
            #expect(rest.before.hasPrefix("(Your last act has not"), "that one is new")
        }
    }

    /// The connector has stopped one, and the AI has written another one instead, of which only this here knows. When nobody does that
    /// either, the connector must not go on with the older one.
    @Test func aNewerOneThatIsGivenUpTakesTheOlderOneOfTheConnectorWithIt() throws {
        try with { rest in
            var isThere: Bool { FileManager.default.fileExists(atPath: rest.file.path) }
            rest.keep([fills(3)])
            _ = rest.before
            rest.goesOut(fills(1))
            #expect(isThere && kept(rest) == nil, "a step of its own came first")
            rest.keep([fills(3), fills(2)])
            #expect(isThere && kept(rest) == nil, "two were ready")
            rest.forget()
            rest.isInterrupted([fills(3)])
            #expect(isThere && kept(rest) == nil, "they said stop")
            // Nothing new was written here, so the connector knows best what is left.
            for wants in [["rest": true], fills(1).merging(["rest": true]) { $1 }] {
                rest.forget()
                rest.keep([wants])
                rest.keep([fills(1)])
                rest.forget()
                rest.isInterrupted([wants])
                rest.goesOut(fills(1))
                #expect(!isThere)
            }
        }
    }

    /// They go on with their sentence, or say stop, while something was ready. "Please just", and it wanted to go on with what it had ready:
    /// the list was thrown away then, and nobody told it of any.
    @Test func onlyAnotherActMakesTheOneBeforeItOld() throws {
        try with { rest in
            rest.isInterrupted([["rest": true]])
            #expect(rest.before.hasPrefix("(Your last act has not"), "the connector knows what it stopped")
            rest.keep([fills(3)])
            _ = rest.before
            rest.isInterrupted([["rest": true]])
            #expect(rest.before.contains("3 steps") && kept(rest) == 3, "it wanted just that")
            rest.isInterrupted([fills(1)])
            #expect(rest.before == "" && kept(rest) == nil)
            rest.keep([fills(3)])
            rest.isOld()
            #expect(rest.before == "" && kept(rest) == nil, "they said stop")
        }
    }

    /// It was to put one step right, and then the rest. Without that step the rest would be done as if nothing had been wrong.
    @Test func whatWasToBeDoneBeforeTheRestIsNotLeftOut() throws {
        try with { rest in
            let putsRight = fills(1).merging(["rest": true]) { $1 }
            rest.keep([putsRight])
            #expect(kept(rest) == 1, "the connector puts the two together")
            #expect(rest.before.hasPrefix("(Your last act has not"))
            rest.keep([fills(5)])
            _ = rest.before
            rest.keep([putsRight])
            #expect(rest.before == "" && kept(rest) == nil, "two do not fit into the file")
        }
    }

    /// The engine compares the screen with the newest picture, which came with their words. So the steps went to the places of the old one.
    @Test func placesOnAScreenThatHasChangedSinceAreNotOffered() throws {
        try with { rest in
            let act = { (window: Any) in ["window": window, "actions": [["type": "type", "x": 1, "y": 2, "text": "4"]]] as [String: Any] }
            for (window, hasChanged, isOffered) in [(NSNull(), true, false), (NSNull(), false, true), (812, true, true)] as [(Any, Bool, Bool)] {
                // They speak, and it hears of it with this message or, where the act is broken off later, with the next one.
                for comesLate in [false, true] {
                    rest.hears(screenHasChanged: hasChanged)
                    rest.keep([act(window)])
                    if comesLate { rest.hears(screenHasChanged: false) }
                    #expect(rest.before.isEmpty != isOffered, "\(window) \(hasChanged) \(comesLate)")
                    #expect((kept(rest) != nil) == isOffered)
                    rest.forget()
                }
            }
            rest.keep([fills(2)])
            rest.hears(screenHasChanged: true)
            #expect(rest.before.contains("2 steps"), "these have no place")
        }
    }

    /// Else the one before it is done for it.
    @Test func oneThatFindsNoRoomOnTheDiskLeavesNoOlderOneThere() throws {
        try with { rest in
            rest.keep([fills(5)])
            _ = rest.before
            // As when nothing can be written there.
            try? FileManager.default.createDirectory(at: rest.file.appendingPathExtension("new"), withIntermediateDirectories: false)
            rest.keep([fills(2)])
            #expect(kept(rest) == nil)
            rest.isInterrupted([])
            #expect(rest.before == "")
        }
    }

    @Test func aSecondOneOfTheSameAnswerTakesNothingForItself() throws {
        try with { rest in
            [2, 3, 4].forEach { rest.keep([fills($0)]) }
            #expect(rest.before == "" && kept(rest) == nil)
            rest.keep([fills(5)])
            #expect(rest.before.contains("5 steps"), "that is from the next answer")
        }
    }

    @Test func theRestIsKnownHoweverItIsWritten() throws {
        try with { rest in
            for wants: [String: Any] in [["rest": true], ["rest": "true"], ["actions": [["type": "rest"]]], ["actions": [["rest": true]]]] {
                rest.keep([fills(2)])
                _ = rest.before
                rest.goesOut(wants)
                #expect(kept(rest) == 2, "the connector has to find it: \(wants)")
                rest.keep([wants])
                #expect(rest.before.contains("2 steps"), "\(wants)")
            }
            rest.goesOut(["rest": false, "actions": [["type": "click"]]])
            #expect(kept(rest) == nil)
        }
    }

    /// It has asked for the rest by itself, before anybody had told it of that. Then it heard with the next order that all of it had not
    /// been done, and might have done it a second time.
    @Test func whatWasDoneFromTheFileIsNotToldAsLeft() throws {
        try with { rest in
            rest.keep([fills(2)])
            rest.goesOut(["rest": true])
            // The connector takes it.
            try? FileManager.default.removeItem(at: rest.file)
            #expect(rest.before == "")
        }
    }

    /// The connector says them when it has done what was left of one of these.
    @Test func theWordsOfAnActHoldForWhatWasLeftOfIt() throws {
        try with { rest in
            #expect(rest.closings(of: ["rest": true]) == [])
            #expect(rest.closings(of: ["done": "Filled in.", "actions": [["type": "click"]]]) == ["Filled in."])
            #expect(rest.closings(of: ["actions": [["type": "click"]]]) == [])
            #expect(rest.closings(of: ["rest": true]) == ["Filled in."])
            #expect(rest.closings(of: ["rest": true, "done": "All done."]) == ["All done."])
        }
    }

    /// The connector takes them from there and tells the AI that they were said, but nobody had said them.
    @Test func theWordsMayStandInTheLastAction() throws {
        try with { rest in
            let click: [String: Any] = ["type": "click", "done": "Sent."]
            for act: [String: Any] in [["actions": [["type": "key"], click]], ["actions": click], click] {
                #expect(rest.closings(of: act) == ["Sent."], "\(act)")
            }
            #expect(rest.closings(of: ["rest": true]) == ["Sent."])
        }
    }
}
