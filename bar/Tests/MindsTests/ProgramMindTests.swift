import BarCore
import Foundation
import Testing

@testable import Minds

/// Against a stand-in for `eyeline-mind`, which gets the orders and answers with thoughts, one JSON value a line.
@MainActor @Suite(.timeLimit(.minutes(1))) struct ProgramMindTests {
    @Test func saysWhatItSaysAndDoes() async throws {
        let mind = try StandIn(
            #"""
            '"start"') say '"ready"' ;;
            *'"tell"'*) cat <<'END'
            {"saying":"Opening"}
            {"saying":" it now."}
            {"doing":"Clicking"}
            {"background":[{"id":"kim","name":"Write to Kim"},{"id":"k7","name":"Waiting"}]}
            {"something new":1}
            {"saying":"Done."}
            "done"
            END
            ;;
            """#)
        mind.mind.start()
        try await mind.until(.ready)
        mind.mind.tell(Message(text: "open the mail\nfrom \"tom\"", picture: Data([0xff, 0xd8])))
        try await mind.until(.done)
        #expect(
            mind.thoughts == [
                .ready, .saying("Opening"), .saying(" it now."), .doing("Clicking"), .background([Errand(id: "kim", name: "Write to Kim"), Errand(id: "k7", name: "Waiting")]), .saying("Done."), .done,
            ])
        let told = try #require((mind.orders.last as? [String: Any])?["tell"] as? [String: String])
        #expect(told == ["text": "open the mail\nfrom \"tom\"", "picture": "/9g="])
        #expect(
            mind.arguments == [
                "run", "opencode", "a/one", "--eyeline", "/Apps/eyeline", "--folder", mind.folder.path + "/work", "--memory",
                mind.folder.path + "/memory",
            ])
    }

    @Test func asksAndHearsTheAnswer() async throws {
        let mind = try StandIn(
            #"""
            '"start"') say '"ready"' ;;
            *'"tell"'*) say '{"asks":{"id":"7","what":"Run a command: ls"}}' ;;
            *'"answer"'*) say '{"asked_no_more":"7"}' '"done"' ;;
            """#)
        mind.mind.start()
        mind.mind.tell(Message(text: "make a folder"))
        try await mind.until(.asks(id: "7", what: "Run a command: ls"))
        mind.mind.answer(id: "7", allow: false)
        try await mind.until(.done)
        #expect(mind.thoughts.contains(.askedNoMore(id: "7")))
        let answer = try #require((mind.orders.last as? [String: Any])?["answer"] as? [String: Any])
        #expect(answer["id"] as? String == "7" && answer["allow"] as? Bool == false)
    }

    @Test func theSwitchIsKnownFromTheStartAndWhenItChanges() async throws {
        let mind = try StandIn(#"'"start"') say '"ready"' ;;"#)
        mind.mind.worksAlone = true
        mind.mind.start()
        try await mind.until(.ready)
        mind.mind.worksAlone = false
        try await mind.untilOrders(["works_alone 1", "start", "works_alone 0"])
    }

    @Test func savesUsageWhereASmallModelIsKnown() async throws {
        let branches = Self.canWait.replacing(
            #"say '"ready"'"#, with: #"say '{"account":{"name":"Google AI Pro","is_small":false}}' '{"share":{"today":0,"week":2.5}}' '{"share":null}' '"ready"' '{"account":null}'"#)
        let google = try StandIn(branches, provider: "antigravity")
        #expect(google.mind.canSaveUsage)
        google.mind.savesUsage = true
        google.mind.start()
        try await google.until(.account(nil))
        #expect(google.thoughts == [.account(Account(name: "Google AI Pro", isSmall: false)), .share(Share(today: 0, week: 2.5)), .share(nil), .ready, .account(nil)])
        google.mind.tell(Message(text: "hello"))
        try await google.until(.done)
        #expect(!google.mind.hold(), "half a sentence costs as much as a whole one")
        google.mind.savesUsage = false
        try await google.untilOrders(["saves_usage 1", "start", "tell hello", "saves_usage 0"])

        let other = try StandIn(#"'"start"') say '"ready"' ;;"#)
        #expect(!other.mind.canSaveUsage)
        other.mind.savesUsage = true
        other.mind.start()
        try await other.until(.ready)
        try await other.untilOrders(["start"])
    }

    @Test func whereNoSmallModelIsKnownNothingIsSaved() async throws {
        let other = try StandIn(Self.canWait)
        other.mind.savesUsage = true
        other.mind.start()
        try await other.until(.ready)
        #expect(!other.mind.savesUsage, "the bar turns sentences away while this is true")
        other.mind.tell(Message(text: "hello"))
        try await other.until(.done)
        _ = other.mind.hold()
        try await other.pause()
        other.mind.interrupt()
        try await other.pause()
        #expect(other.mind.hold(), "its hands can wait, as before")
    }

    /// It deletes what Antigravity has kept of the conversation.
    @Test func hasTimeToTidyUpBeforeItEnds() async throws {
        let mind = try StandIn(#"'"start"') say '"ready"' ;;"#, atTheEnd: "sleep 0.5; touch tidy")
        mind.mind.start()
        try await mind.until(.ready)
        mind.mind.stop()
        let tidy = mind.folder.appending(path: "tidy").path
        for _ in 0..<300 where !FileManager.default.fileExists(atPath: tidy) { try await Task.sleep(for: .milliseconds(10)) }
        #expect(FileManager.default.fileExists(atPath: tidy))
    }

    /// The order is done and they know it, though the AI still looks. What comes of that must not end the next answer.
    @Test func whoeverSpeaksWhenItIsDoneHearsNothingMoreOfThat() async throws {
        let mind = try StandIn(
            #"""
            '"start"') say '"ready"' ;;
            '"hold"') say '{"holds":false}' ;;
            *'"tell"'*) if [ -e told ]; then (sleep 0.1; say '{"saying":"Hello."}' '"done"') & else touch told; say '{"saying":"Sent."}' '"settled"'; sleep 0.3; say '"done"'; fi ;;
            """#)
        // They speak at that moment. On a busy Mac the old answer would be over before the test has looked.
        let think = mind.mind.onThought
        mind.mind.onThought = { [mind = mind.mind] in
            think?($0)
            if $0 == .settled { mind.tell(Message(text: "say hello")) }
        }
        mind.mind.start()
        mind.mind.tell(Message(text: "send it"))
        try await mind.until(.saying("Hello."))
        try await mind.pause()
        #expect(mind.thoughts == [.ready, .saying("Sent."), .settled, .saying("Hello."), .done])
    }

    /// The old answer ends while the next message is on its way: `eyeline-mind` has read what comes before that message, and not yet
    /// the message, which can hold a large picture.
    @Test func theEndOfWhatWasDoneIsNotTheEndOfTheNextAnswer() async throws {
        let mind = try StandIn(
            #"""
            '"start"') say '"ready"' ;;
            '"hold"') say '{"holds":false}'; [ -e over ] || { [ -e told ] && touch over && say '"done"'; } ;;
            *'"tell"'*) if [ -e told ]; then [ -e over ] || { touch over; say '"done"'; }; (sleep 0.2; say '{"saying":"Hello."}' '"done"') & else touch told; say '{"saying":"Sent."}' '"settled"'; fi ;;
            """#)
        mind.mind.start()
        mind.mind.tell(Message(text: "send it"))
        try await mind.until(.settled)
        mind.mind.tell(Message(text: "say hello"))
        try await mind.until(.saying("Hello."))
        try await mind.pause()
        #expect(mind.thoughts == [.ready, .saying("Sent."), .settled, .saying("Hello."), .done])
    }

    /// It says that its hands can wait as soon as it has been told something once.
    private static let canWait = #"""
        '"start"') say '"ready"' ;;
        '"hold"') if [ -e told ]; then say '{"holds":true}'; else say '{"holds":false}'; fi ;;
        *'"tell"'*) touch told; say '"done"' ;;
        """#

    @Test func theFirstTimeItDoesNotKnowWhetherItsHandsCanWait() async throws {
        let mind = try StandIn(Self.canWait)
        #expect(!mind.mind.hold(), "it is not there")
        mind.mind.start()
        try await mind.until(.ready)
        #expect(!mind.mind.hold())
        mind.mind.tell(Message(text: "hello"))
        #expect(!mind.mind.hold(), "it is busy")
        try await mind.until(.done)
        // The next time it knows only what it was told before that. This one brings the news.
        #expect(!mind.mind.hold())
        try await mind.untilOrders(["start", "hold", "release", "tell hello", "hold", "release"])
        try await mind.pause()
        #expect(mind.mind.hold())
        mind.mind.tell(Message(text: "click on archive"))
        try await mind.untilOrders(["start", "hold", "release", "tell hello", "hold", "release", "hold", "tell click on archive"])
        mind.mind.release()
        try await mind.untilOrders([
            "start", "hold", "release", "tell hello", "hold", "release", "hold", "tell click on archive", "release",
        ])
    }

    /// It could wait, and then it cannot any more.
    @Test func nothingIsToldTooEarlyWhenItsHandsCannotWait() async throws {
        let mind = try StandIn(
            #"""
            '"start"') say '"ready"' ;;
            '"hold"') echo >> holds; if [ "$(wc -l < holds)" -eq 2 ]; then say '{"holds":true}'; else say '{"holds":false}'; fi ;;
            """#)
        mind.mind.start()
        try await mind.until(.ready)
        #expect(!mind.mind.hold())
        try await mind.untilOrders(["start", "hold", "release"])
        try await mind.pause()
        #expect(!mind.mind.hold(), "it could not the last time")
        try await mind.pause()
        #expect(mind.mind.hold())
        mind.mind.tell(Message(text: "delete it"))
        try await mind.pause()
        #expect(mind.said == ["start", "hold", "release", "hold", "release", "hold"], "the sentence may go on")
        mind.mind.release()
        try await mind.untilOrders(["start", "hold", "release", "hold", "release", "hold", "release", "tell delete it"])

        // And of a sentence that went on nothing is left.
        let other = try StandIn(
            #"""
            '"start"') say '"ready"' ;;
            '"hold"') echo >> holds; if [ "$(wc -l < holds)" -eq 1 ]; then say '{"holds":true}'; else say '{"holds":false}'; fi ;;
            """#)
        other.mind.start()
        try await other.until(.ready)
        #expect(!other.mind.hold())
        try await other.pause()
        #expect(other.mind.hold())
        other.mind.tell(Message(text: "delete it"))
        other.mind.interrupt()
        other.mind.tell(Message(text: "delete it not"))
        try await other.untilOrders([
            "start", "hold", "release", "hold", "interrupt", "hold", "release", "tell delete it not",
        ])
    }

    /// The old answer has just ended by itself when it is interrupted, so that two ends are on their way.
    @Test func whatIsLeftOfAnInterruptedAnswerIsNotTheNextOne() async throws {
        let mind = try StandIn(
            #"""
            '"start"') say '"ready"' ;;
            *archive*) say '{"saying":"Clicking."}' ;;
            '"interrupt"') sleep 0.2; say '{"saying":" Clicked."}' '{"asks":{"id":"1","what":"Delete it"}}' '"done"' '"done"' ;;
            '"hold"') say '{"holds":false}' ;;
            *weather*) say '{"saying":"Sunny."}' '"done"' ;;
            """#)
        mind.mind.start()
        mind.mind.tell(Message(text: "archive it"))
        try await mind.until(.saying("Clicking."))
        mind.mind.interrupt()
        #expect(mind.thoughts.last == .done, "at once")
        mind.thoughts = []
        mind.mind.tell(Message(text: "how is the weather"))
        try await mind.until(.done)
        #expect(mind.thoughts == [.saying("Sunny."), .done])
    }

    @Test func afterAFailureItTriesAgain() async throws {
        let mind = try StandIn(
            #"""
            '"start"') if [ -e tried ]; then say '"ready"'; else touch tried; say '{"failed":"OpenCode is not logged in."}'; fi ;;
            """#)
        mind.mind.start()
        try await mind.until(.failed("OpenCode is not logged in."))
        #expect(!mind.mind.hold())
        mind.mind.start()
        try await mind.until(.ready)
        #expect(mind.starts == 1)
    }

    /// Something was done for the beginning of a sentence. From then on it is at work, and its hands wait like in the middle of that.
    @Test(arguments: [true, false]) func whatDoesNoHarmGoesOutInThePause(goesOn: Bool) async throws {
        let mind = try StandIn(
            #"""
            '"start"') say '"ready"' ;;
            '"hold"') say '{"holds":true}' ;;
            '{"harmless":true}') say '"went_out"' ;;
            """#)
        mind.mind.start()
        try await mind.until(.ready)
        mind.mind.letHarmlessOut(true)
        _ = mind.mind.hold()
        try await mind.pause()
        #expect(mind.mind.hold())
        mind.mind.tell(Message(text: "open it"))
        try await mind.pause()
        mind.mind.letHarmlessOut(true)
        try await mind.until(.wentOut)
        let begins = ["start", "hold", "release", "hold", "tell open it", "harmless 1"]
        if goesOn {
            mind.mind.letHandsWait(true)
            mind.mind.tell(Message(text: "open it and write"))
            mind.mind.letHandsWait(false)
            try await mind.untilOrders(begins + ["wait", "tell open it and write", "release"])
        } else {
            mind.mind.release()
            mind.mind.release()
            try await mind.untilOrders(begins + ["release"])
        }
    }

    /// It has begun with a sentence in a pause, and that failed. Else the hands of its program would wait for ever.
    @Test func afterAFailureItsHandsNoLongerWait() async throws {
        let mind = try StandIn(
            #"""
            '"start"') say '"ready"' ;;
            '"hold"') say '{"holds":true}' ;;
            *'"tell"'*) say '{"failed":"No connection."}' ;;
            """#)
        mind.mind.start()
        try await mind.until(.ready)
        #expect(!mind.mind.hold(), "it does not know yet")
        try await mind.pause()
        #expect(mind.mind.hold())
        mind.mind.tell(Message(text: "delete it"))
        try await mind.until(.failed("No connection."))
        mind.mind.release()
        try await mind.untilOrders(["start", "hold", "release", "hold", "tell delete it", "release"])
    }

    @Test func oneClickSignsInAndThenItStarts() async throws {
        let mind = try StandIn(
            #"""
            '"start"') if [ -e page ]; then say '"ready"'; else say '"signed_out"'; fi ;;
            '"sign_in"') if [ -e account ]; then touch page; say '{"signed_in":true}'
                elif [ -e company ]; then say '{"failed":"Gemini says: Only for companies."}'
                else touch company; say '{"signed_in":false}'; fi ;;
            """#)
        #expect(await !mind.mind.signIn(), "it does not run yet")
        mind.mind.start()
        try await mind.until(.signedOut)
        #expect(await !mind.mind.signIn())
        #expect(mind.thoughts == [.signedOut])
        // Why it did not work comes before the end, so that nothing else is said about it.
        #expect(await !mind.mind.signIn())
        #expect(mind.thoughts == [.signedOut, .failed("Gemini says: Only for companies.")])
        try Data().write(to: mind.folder.appending(path: "account"))
        #expect(await mind.mind.signIn())
        mind.mind.start()
        try await mind.until(.ready)
        #expect(mind.starts == 1)
    }

    @Test func whoeverCancelsThePageDoesNotWait() async throws {
        let mind = try StandIn(#"'"start"') say '"signed_out"' ;;"#)
        mind.mind.start()
        try await mind.until(.signedOut)
        // That nothing is open is no reason to close it.
        mind.mind.cancelSignIn()
        for ends in [mind.mind.cancelSignIn, mind.mind.stop] {
            Task {
                try? await Task.sleep(for: .milliseconds(100))
                ends()
            }
            #expect(await !mind.mind.signIn())
        }
        #expect(mind.said == ["start", "sign_in", "cancel_sign_in", "sign_in"])
    }

    @Test func oneThatStopsByItselfIsStartedAnew() async throws {
        let mind = try StandIn(
            #"""
            '"start"') say '"ready"' ;;
            *'"tell"'*) exit 1 ;;
            """#)
        mind.mind.start()
        mind.mind.tell(Message(text: "hello"))
        try await mind.until(.failed("OpenCode has stopped by itself. Try again. If it stops again, choose another AI in the menu."))
        mind.thoughts = []
        mind.mind.start()
        try await mind.until(.ready)
        #expect(mind.starts == 2)
    }

    @Test func saysWhenAPartOfEyelineIsMissing() {
        let mind = ProgramMind(
            program: nil, provider: "opencode", name: "OpenCode", model: "", eyeline: URL(filePath: "/Apps/eyeline"),
            folder: URL(filePath: "/nowhere"))
        var thoughts: [Thought] = []
        mind.onThought = { thoughts.append($0) }
        mind.start()
        #expect(thoughts == [.failed("Eyeline cannot use OpenCode: a part of Eyeline is missing. Please install Eyeline again.")])
    }

    @Test func itEndsWithTheEye() async throws {
        let mind = try StandIn(#"'"start"') say '"ready"' ;;"#)
        mind.mind.start()
        try await mind.until(.ready)
        let program = try #require(mind.processID)
        #expect(kill(program, 0) == 0)
        mind.mind.stop()
        for _ in 0..<300 where kill(program, 0) == 0 { try await Task.sleep(for: .milliseconds(10)) }
        #expect(kill(program, 0) != 0)
        #expect(mind.thoughts == [.ready], "that is no failure")
    }

    /// The real `eyeline-mind`, and behind it a stand-in for a program that speaks the Agent Client Protocol:
    /// `EYELINE_MIND=app/target/release/eyeline-mind swift test --filter ProgramMindTests`.
    @Test(.enabled(if: ProcessInfo.processInfo.environment["EYELINE_MIND"] != nil)) func theRealOneUnderstandsAll() async throws {
        let folder = FileManager.default.temporaryDirectory.appending(path: "real-mind-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let agent = try standIn("my-agent", in: folder, script: #"""
            cd "${0%/*}"
            echo $$ > pid
            while IFS= read -r line; do
            id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
            case "$line" in
            *'"initialize"'*) echo '{"jsonrpc":"2.0","id":'$id',"result":{"protocolVersion":1,"agentCapabilities":{}}}' ;;
            *'"session/new"'*) echo '{"jsonrpc":"2.0","id":'$id',"result":{"sessionId":"S"}}' ;;
            *'"session/prompt"'*hello*) cat <<END
            {"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"S","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Hi."}}}}
            {"jsonrpc":"2.0","id":$id,"result":{"stopReason":"end_turn"}}
            END
            ;;
            *'"session/prompt"'*) old=$id ;;
            *'"session/cancel"'*) echo '{"jsonrpc":"2.0","id":'$old',"result":{"stopReason":"cancelled"}}' ;;
            esac
            done
            """#)
        let mind = ProgramMind(
            program: URL(filePath: try #require(ProcessInfo.processInfo.environment["EYELINE_MIND"])),
            provider: "program:'\(agent.path)' --acp", name: "my-agent", model: "", eyeline: URL(filePath: "/usr/bin/true"),
            folder: folder.appending(path: "work"), memory: Memory(folder: folder.appending(path: "memory")))
        var thoughts: [Thought] = []
        mind.onThought = { thoughts.append($0) }
        func until(_ thought: Thought) async throws {
            for _ in 0..<1000 where !thoughts.contains(thought) { try await Task.sleep(for: .milliseconds(10)) }
            try #require(thoughts.contains(thought), "\(thoughts)")
        }
        mind.start()
        try await until(.ready)
        #expect(!mind.hold())
        mind.tell(Message(text: "hello", picture: Data([1])))
        try await until(.done)
        #expect(thoughts == [.ready, .saying("Hi."), .done])
        mind.worksAlone = true
        mind.tell(Message(text: "work for long"))
        mind.interrupt()
        thoughts = []
        mind.tell(Message(text: "hello again"))
        try await until(.done)
        #expect(thoughts == [.saying("Hi."), .done])

        let program = try #require(pid_t((try String(contentsOf: folder.appending(path: "pid"), encoding: .utf8)).trimmingCharacters(in: .newlines)))
        #expect(kill(program, 0) == 0)
        mind.stop()
        for _ in 0..<800 where kill(program, 0) == 0 { try await Task.sleep(for: .milliseconds(10)) }
        #expect(kill(program, 0) != 0, "the AI's own program ends too")
    }
}

/// An `eyeline-mind` that answers the lines it hears, by the branches of a shell `case`, in a folder of its own.
@MainActor private final class StandIn {
    let mind: ProgramMind
    var thoughts: [Thought] = []
    let folder = FileManager.default.temporaryDirectory.appending(path: "mind-\(UUID().uuidString)")

    init(_ branches: String, provider: String = "opencode", atTheEnd: String = "") throws {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let program = try standIn("eyeline-mind", in: folder, script: """
            cd "${0%/*}"
            echo $$ >> starts
            printf '%s\\n' "$@" > arguments
            say() { printf '%s\\n' "$@"; }
            while IFS= read -r line; do
            printf '%s\\n' "$line" >> heard
            case "$line" in
            \(branches)
            esac
            done
            \(atTheEnd)
            """)
        mind = ProgramMind(
            program: program, provider: provider, name: "OpenCode", model: "a/one", eyeline: URL(filePath: "/Apps/eyeline"),
            folder: folder.appending(path: "work"), memory: Memory(folder: folder.appending(path: "memory")))
        mind.onThought = { [weak self] in self?.thoughts.append($0) }
    }

    isolated deinit {
        mind.stop()
        try? FileManager.default.removeItem(at: folder)
    }

    func until(_ thought: Thought) async throws {
        for _ in 0..<500 where !thoughts.contains(thought) { try await Task.sleep(for: .milliseconds(10)) }
        try #require(thoughts.contains(thought), "\(thoughts)")
    }

    /// Long enough for an answer to come.
    func pause() async throws { try await Task.sleep(for: .milliseconds(300)) }

    var orders: [Any] {
        lines("heard").compactMap { try? JSONSerialization.jsonObject(with: Data($0.utf8), options: .fragmentsAllowed) }
    }

    /// The orders in short: "hold", "tell hello".
    var said: [String] {
        orders.compactMap { order in
            guard let (what, more) = (order as? [String: Any])?.first else { return order as? String }
            return "\(what) \((more as? [String: Any])?["text"] ?? more)"
        }
    }

    func untilOrders(_ orders: [String]) async throws {
        for _ in 0..<300 where said != orders { try await Task.sleep(for: .milliseconds(10)) }
        #expect(said == orders)
    }

    var arguments: [String] { lines("arguments") }
    var starts: Int { lines("starts").count }
    var processID: pid_t? { lines("starts").last.flatMap { pid_t($0) } }

    private func lines(_ file: String) -> [String] {
        let text = (try? String(contentsOf: folder.appending(path: file), encoding: .utf8)) ?? ""
        return text.split(separator: "\n").map(String.init)
    }
}
