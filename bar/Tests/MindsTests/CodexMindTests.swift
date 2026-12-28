import BarCore
import Foundation
import Testing
@testable import Minds

@MainActor @Suite(.timeLimit(.minutes(1))) struct CodexMindTests {
    @Test func speaksAboutThePicture() async throws {
        let codex = try StandIn("""
            \(ready)
            < turn*start
            > {"method":"turn/started","params":{"threadId":"T","turn":{"id":"A","status":"inProgress"}}}
            > {"method":"item/started","params":{"item":{"type":"agentMessage","id":"m1","text":""},"threadId":"T","turnId":"A"}}
            > {"method":"item/agentMessage/delta","params":{"threadId":"T","turnId":"A","itemId":"m1","delta":"Seven"}}
            > {"method":"item/agentMessage/delta","params":{"threadId":"T","turnId":"A","itemId":"m1","delta":" lemons."}}
            > {"method":"turn/completed","params":{"threadId":"T","turn":{"id":"A","status":"completed","error":null}}}
            """)
        codex.mind.start()
        #expect(await codex.thoughts(until: .ready) == [.ready])
        codex.mind.tell(Message(text: "What is third?", picture: Data([1, 2, 3])))
        #expect(await codex.thoughts(until: .done) == [.saying("Seven"), .saying(" lemons."), .done])

        let input = try #require(codex.heard("turn/start").first?["input"] as? [[String: Any]])
        #expect(input[0]["text"] as? String == "What is third?")
        #expect(input[1]["url"] as? String == "data:image/jpeg;base64,AQID")
    }

    @Test func opensAConversationThatIsKeptApartFromTheirOwn() async throws {
        let codex = try StandIn(ready)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)

        let thread = try #require(codex.heard("thread/start").first)
        let told = try #require(thread["baseInstructions"] as? String)
        #expect(told.hasPrefix("Be brief.") && told.contains(asking(worksAlone: false)))
        #expect(thread["ephemeral"] as? Bool == true)
        #expect(thread["approvalPolicy"] as? String == "on-request")
        #expect(thread["approvalsReviewer"] as? String == "user")
        let config = try #require(thread["config"] as? [String: Any])
        let servers = try #require(config["mcp_servers"] as? [String: [String: Any]])
        #expect(servers["figma"] as? [String: Bool] == ["enabled": false])
        #expect(servers["eyeline"]?["command"] as? String == codex.folder.path + "/connector/eyeline")
        #expect(servers["eyeline"]?["args"] as? [String] == ["mcp"])
        #expect(servers["eyeline"]?["env"] as? [String: String] == [
            "EYELINE_SEES": "1", "EYELINE_WAITS": codex.folder.path + "/watch", "EYELINE_TELLS": "1", "EYELINE_REST": codex.folder.path + "/rest.json",
        ])
        #expect(servers["eyeline"]?["tools"] as? [String: [String: String]] == ["act": ["approval_mode": "prompt"]])
    }

    /// All that Codex would tell its model before the person has said anything, and that the person pays for.
    @Test func aConversationBeginsWithFewWords() async throws {
        let codex = try StandIn(ready, models: #"{"models":[{"slug":"a","tool_mode":"code_mode_only","experimental_supported_tools":["clock"],"priority":1}]}"#)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        let thread = try #require(codex.heard("thread/start").first), config = try #require(thread["config"] as? [String: Any])
        #expect(config["include_permissions_instructions"] as? Bool == false && config["include_environment_context"] as? Bool == false)
        let notes = try #require(thread["developerInstructions"] as? String)
        #expect(notes.contains("require_escalated") && notes.contains(codex.folder.path), "it still knows how to ask for a command")

        let list = try Data(contentsOf: URL(filePath: try #require(config["model_catalog_json"] as? String)))
        let model = try #require((JSONSerialization.jsonObject(with: list) as? [String: [[String: Any]]])?["models"]?.first)
        #expect(model["slug"] as? String == "a" && model["priority"] as? Int == 1)
        #expect(model["tool_mode"] == nil && (model["experimental_supported_tools"] as? [String])?.isEmpty == true)
    }

    @Test func beginsWithoutTheListOfModelsWhenCodexDoesNotTakeIt() async throws {
        let codex = try StandIn(ready.replacing("< thread*start", with: """
            < thread*start
            > {"id":ID,"error":{"code":-32600,"message":"failed to load configuration"}}
            < thread*start
            """), models: #"{"models":[{"slug":"a"}]}"#)
        codex.mind.start()
        #expect(await codex.thoughts(until: .ready) == [.ready])
        #expect(codex.heard("thread/start").map { ($0["config"] as? [String: Any])?["model_catalog_json"] != nil } == [true, false])
    }

    @Test func knowsItsNotesAndChangesThemWithoutAQuestion() async throws {
        let codex = try StandIn("""
            \(ready)
            < turn*start
            > {"method":"turn/started","params":{"threadId":"T","turn":{"id":"A","status":"inProgress"}}}
            > {"method":"item/started","params":{"item":{"type":"fileChange","id":"e1","changes":[{"path":"MEMORY/Water the plants.md","kind":{"type":"update","move_path":null},"diff":"a"}]},"threadId":"T","turnId":"A"}}
            > {"method":"item/fileChange/requestApproval","id":4,"params":{"threadId":"T","turnId":"A","itemId":"e1","reason":null,"grantRoot":null}}
            < accept
            > {"method":"item/started","params":{"item":{"type":"fileChange","id":"e2","changes":[{"path":"MEMORY/Water the plants.md","kind":{"type":"update","move_path":"/work/a.md"},"diff":"a"}]},"threadId":"T","turnId":"A"}}
            > {"method":"item/fileChange/requestApproval","id":5,"params":{"threadId":"T","turnId":"A","itemId":"e2","reason":null,"grantRoot":null}}
            < decline
            > {"method":"turn/completed","params":{"threadId":"T","turn":{"id":"A","status":"completed","error":null}}}
            """)
        let notes = codex.folder.appending(path: "memory")
        try FileManager.default.createDirectory(at: notes, withIntermediateDirectories: true)
        try "For the balcony.".write(to: notes.appending(path: "Water the plants.md"), atomically: true, encoding: .utf8)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        let thread = try #require(codex.heard("thread/start").first)
        #expect((thread["baseInstructions"] as? String)?.contains("For the balcony.") == true)
        let files = ((thread["config"] as? [String: Any])?["permissions"] as? [String: [String: [String: Any]]])?["eyeline-bar"]?["filesystem"]
        #expect(files?[notes.path] as? String == "read")

        codex.mind.tell(Message(text: "Water them by hand."))
        let question = Thought.asks(
            id: "5", what: "Change the file \((notes.path as NSString).abbreviatingWithTildeInPath)/Water the plants.md and move it to /work/a.md:\na")
        #expect(await codex.thoughts(until: question) == [.doing("Making a note"), .doing("Changing files"), question])
        codex.mind.answer(id: "5", allow: false)
        #expect(await codex.thoughts(until: .done) == [.done])
    }

    @Test func isAskedForANoteOnceSeveralStepsHaveWorked() async throws {
        let codex = try StandIn("""
            \(ready)
            < turn*start
            > {"method":"turn/started","params":{"threadId":"T","turn":{"id":"A","status":"inProgress"}}}
            > {"method":"item/started","params":{"item":{"type":"mcpToolCall","id":"c1","tool":"act","arguments":{"actions":[{"type":"click"},{"type":"click"},{"type":"click"},{"type":"click"}]}},"threadId":"T","turnId":"A"}}
            > {"method":"turn/completed","params":{"threadId":"T","turn":{"id":"A","status":"completed","error":null}}}
            < Nobody said this
            > {"method":"turn/started","params":{"threadId":"T","turn":{"id":"B","status":"inProgress"}}}
            > {"method":"turn/completed","params":{"threadId":"T","turn":{"id":"B","status":"completed","error":null}}}
            """)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.tell(Message(text: "Post it."))
        #expect(await codex.thoughts(until: .done).last == .done)
        #expect(await codex.thoughts(until: .done) == [.done])
        #expect(codex.heard("turn/start").count == 2)
    }

    @Test func whoeverWasAskedSomethingIsNotKeptWaitingByANote() async throws {
        let codex = try StandIn("""
            \(ready)
            < turn*start
            > {"method":"turn/started","params":{"threadId":"T","turn":{"id":"A","status":"inProgress"}}}
            > {"method":"item/started","params":{"item":{"type":"mcpToolCall","id":"c1","tool":"act","arguments":{"actions":[{"type":"click"},{"type":"click"},{"type":"click"},{"type":"click"}]}},"threadId":"T","turnId":"A"}}
            > {"method":"item/agentMessage/delta","params":{"threadId":"T","turnId":"A","itemId":"m","delta":"Shall I empty the bin too?"}}
            > {"method":"turn/completed","params":{"threadId":"T","turn":{"id":"A","status":"completed","error":null}}}
            \(Self.turn("B", says: "Okay.", long: 14000))
            < Nobody said this
            """)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.tell(Message(text: "Tidy up."))
        _ = await codex.thoughts(until: .done)
        try await Task.sleep(for: .milliseconds(300))
        #expect(codex.heard("turn/start").count == 1, "they are about to answer")
        codex.mind.tell(Message(text: "Leave it."))
        _ = await codex.thoughts(until: .done)
        for _ in 0..<300 where codex.heard("turn/start").count < 3 { try await Task.sleep(for: .milliseconds(10)) }
        #expect(codex.heard("turn/start").count == 3)
    }

    private static func turn(_ id: String, says words: String, long tokens: Int) -> String {
        """
        < turn*start
        > {"method":"turn/started","params":{"threadId":"T","turn":{"id":"\(id)","status":"inProgress"}}}
        > {"method":"item/agentMessage/delta","params":{"threadId":"T","turnId":"\(id)","itemId":"m","delta":"\(words)"}}
        > {"method":"thread/tokenUsage/updated","params":{"threadId":"T","turnId":"\(id)","tokenUsage":{"last":{"inputTokens":\(tokens)}}}}
        > {"method":"turn/completed","params":{"threadId":"T","turn":{"id":"\(id)","status":"completed","error":null}}}
        """
    }

    /// The answer to a wish for a new conversation, and something behind it that the test can hear.
    private static let another = """
        < thread*start
        > {"id":ID,"result":{"thread":{"id":"U"}}}
        > {"method":"account/rateLimits/updated","params":{"rateLimits":{"primary":{"usedPercent":1,"windowDurationMins":300}}}}
        """
    private static let isThere = Thought.plan([Window(hours: 5, used: 1, until: nil)])

    @Test func goesOnInANewConversationWhenThisOneHasBecomeLong() async throws {
        let codex = try StandIn("""
            \(ready)
            \(Self.turn("A", says: "Yes.", long: 14000))
            \(Self.turn("B", says: "Sent.", long: 41000))
            \(Self.another)
            \(Self.turn("C", says: "At ten.", long: 14000))
            """)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.tell(Message(text: "Open Kim", picture: Data([0xff, 0xd8])))
        _ = await codex.thoughts(until: .done)
        codex.mind.tell(Message(text: "Tell her it starts at ten"))
        _ = await codex.thoughts(until: .done)
        #expect(await codex.thoughts(until: Self.isThere) == [Self.isThere], "nobody hears of the new conversation")
        codex.mind.tell(Message(text: "What did I tell her?"))
        #expect(await codex.thoughts(until: .done) == [.saying("At ten."), .done])

        let turns = codex.heard("turn/start")
        #expect(turns.map { $0["threadId"] as? String } == ["T", "T", "U"])
        let input = turns.last?["input"] as? [[String: Any]] ?? [], words = input.first?["text"] as? String ?? ""
        #expect(words.contains("User: Tell her it starts at ten\nYou: Sent.") && words.hasSuffix("What did I tell her?"))
        #expect(input.last?["type"] as? String == "image", "it has forgotten what it has seen")
        #expect(codex.heard("thread/unsubscribe").map { $0["threadId"] as? String } == ["T"])
    }

    @Test func theSmallModelDoesTheTalkWhileUsageIsSaved() async throws {
        let codex = try StandIn("""
            \(ready)
            \(Self.turn("A", says: "Yes.", long: 14000))
            \(Self.another)
            \(Self.turn("B", says: "Yes.", long: 14000))
            """)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.tell(Message(text: "hello"))
        _ = await codex.thoughts(until: .done)
        codex.mind.savesUsage = true
        _ = await codex.thoughts(until: Self.isThere)
        #expect(codex.heard("thread/start").map { $0["model"] as? String } == [Choices.codex[0].id, CodexMind.small])
        codex.mind.tell(Message(text: "hello"))
        _ = await codex.thoughts(until: .done)
        #expect(turns(codex) == ["T", "U"])
    }

    @Test func saysWhatThePlanIsBeforeItsFirstConversation() async throws {
        let codex = try StandIn(ready.replacing(#""account":{"type":"chatgpt"}"#, with: #""account":{"type":"chatgpt","planType":"plus"}"#))
        // As the talk does it, which knows the model before the first conversation begins.
        let think = codex.mind.onThought
        codex.mind.onThought = { [mind = codex.mind] in
            if case .account(let account) = $0 { mind.savesUsage = account?.isSmall == true }
            think?($0)
        }
        codex.mind.start()
        #expect(await codex.thoughts(until: .ready) == [.account(Account(name: "ChatGPT Plus", isSmall: true)), .ready])
        let thread = try #require(codex.heard("thread/start").first)
        #expect(thread["model"] as? String == CodexMind.small)
        #expect((thread["config"] as? [String: Any])?["model_reasoning_effort"] as? String == "high")
        #expect(!codex.mind.hold(), "half a sentence costs as much as a whole one")
    }

    // MARK: What it takes from the plan

    /// Codex tells after each request what it took, and what the conversation has taken until now.
    private static func asked(_ number: Int, in turn: String) -> String {
        let last = #"{"inputTokens":\#(900 + 1000 * number),"cachedInputTokens":\#(1000 * number),"outputTokens":60}"#
        return #"> {"method":"thread/tokenUsage/updated","params":{"threadId":"T","turnId":"\#(turn)","tokenUsage":{"last":\#(last),"total":{"totalTokens":\#(number)}}}}"#
    }

    private static func steps(_ numbers: ClosedRange<Int>, in turn: String) -> String {
        numbers.map { number in
            let item = #"{"type":"mcpToolCall","id":"c\#(number)","server":"eyeline","tool":"act","arguments":{"actions":[{"type":"key"}]}}"#
            return """
                > {"method":"item/started","params":{"item":\(item),"threadId":"T","turnId":"\(turn)"}}
                \(asked(number, in: turn))
                > {"method":"item/completed","params":{"item":\(item),"threadId":"T","turnId":"\(turn)"}}
                """
        }.joined(separator: "\n")
    }
    private static func begins(_ turn: String) -> String {
        #"> {"method":"turn/started","params":{"threadId":"T","turn":{"id":"\#(turn)","status":"inProgress"}}}"#
    }
    private static func ends(_ turn: String, _ status: String = "completed") -> String {
        #"> {"method":"turn/completed","params":{"threadId":"T","turn":{"id":"\#(turn)","status":"\#(status)","error":null}}}"#
    }
    private static let question = Thought.saying("I have taken 40 steps on this. Shall I go on?")

    @Test func asksAfterFortyStepsAndGoesOnInTheSameConversation() async throws {
        let codex = try StandIn("""
            \(ready)
            < turn*start
            \(Self.begins("A"))
            \(Self.steps(1...40, in: "A"))
            < turn*interrupt
            \(Self.ends("A", "interrupted"))
            < turn*start
            \(Self.begins("B"))
            \(Self.steps(41...59, in: "B"))
            > {"method":"item/agentMessage/delta","params":{"threadId":"T","turnId":"B","itemId":"m","delta":"All sorted."}}
            \(Self.asked(60, in: "B"))
            \(Self.asked(60, in: "B"))
            \(Self.ends("B"))
            """)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.tell(Message(text: "Sort all the pictures."))
        // While it thinks about a step that is over, the label says so and not what it did.
        let step = [Thought.doing("Pressing keys"), .doing("Thinking")]
        #expect(await codex.thoughts(until: .done) == Array(repeating: step, count: 39).joined() + [.doing("Pressing keys"), Self.question, .done])
        // It is no time for a new conversation either, with the small model.
        codex.mind.savesUsage = true
        try await Task.sleep(for: .milliseconds(200))
        #expect(codex.heard("turn/start").count == 1 && codex.heard("thread/start").count == 1, "the AI is not asked anything for that")

        codex.mind.tell(Message(text: "Yes, go on."))
        #expect(await codex.thoughts(until: .done) == Array(repeating: step, count: 19).joined() + [.saying("All sorted."), .done])
        #expect(Self.told(codex)[1] == Brake.stopped + "Yes, go on.")
        #expect(codex.heard("turn/interrupt").count == 1)
        let spent = try await codex.spent.until(2, by: "codex")
        // How full the plan is comes with the same numbers once more, and that was no request.
        #expect(spent == ["40 36000 820000 2400 \(Choices.codex[0].id) cancelled", "20 18000 1010000 1200 \(CodexMind.small)"])
    }

    /// Half a minute of "Thinking" looks as if it had got stuck. And what they break off with a word need not be written again.
    @Test func showsWhatItIsThinkingAboutAndKeepsWhatWasBrokenOff() async throws {
        let codex = try StandIn("""
            \(ready)
            < turn*start
            \(Self.begins("A"))
            > {"method":"item/started","params":{"item":{"type":"reasoning","id":"r1"},"threadId":"T","turnId":"A"}}
            > {"method":"item/reasoning/summaryTextDelta","params":{"threadId":"T","turnId":"A","itemId":"r1","summaryIndex":0,"delta":"**Checking the "}}
            > {"method":"item/reasoning/summaryTextDelta","params":{"threadId":"T","turnId":"A","itemId":"r1","summaryIndex":0,"delta":"board**"}}
            > {"method":"item/started","params":{"item":{"type":"mcpToolCall","id":"c1","server":"eyeline","tool":"act","arguments":{"actions":[{"type":"click"},{"type":"type"}]}},"threadId":"T","turnId":"A"}}
            > \(Self.act(0, in: "A"))
            < come
            > {"method":"serverRequest/resolved","params":{"threadId":"T","requestId":0}}
            \(Self.ends("A"))
            < turn*start
            """)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.letHandsWait(true)
        codex.mind.tell(Message(text: "Finish it."))
        #expect(await codex.thoughts(until: .doing("Clicking, typing")) == [
            .doing("Thinking\nWorking it out"), .doing("Thinking\nChecking the board"), .doing("Clicking, typing"),
        ])
        try await Task.sleep(for: .milliseconds(200))
        codex.mind.tell(Message(text: "Please come."))
        _ = await codex.thoughts(until: .done)
        #expect(Self.told(codex).last?.hasPrefix("(Your last act with 2 steps has not been done.") == true, "\(Self.told(codex))")
        let file = codex.folder.appending(path: "rest.json").path
        #expect(FileManager.default.fileExists(atPath: file))
        codex.mind.stop()
        #expect(!FileManager.default.fileExists(atPath: file), "what it wanted to type stays nowhere")
    }

    /// The bar lets its hands go on as soon as the new sentence is out. What had waited went out behind "no, the blue one", and so did the
    /// second act of the same answer, for which Codex asks when the first one was refused. One that does not say when it takes a message
    /// to the AI tells at least what the answer before has taken.
    @Test(arguments: [
        #"{"method":"item/started","params":{"item":{"type":"userMessage","id":"u2"},"threadId":"T","turnId":"A"}}"#,
        #"{"method":"thread/tokenUsage/updated","params":{"threadId":"T","turnId":"A","tokenUsage":{"total":{"totalTokens":9},"last":{"inputTokens":9}}}}"#,
    ]) func aNewSentenceKeepsWhatHasWaitedForItsEnd(readsIt: String) async throws {
        let codex = try StandIn("""
            \(ready)
            < turn*start
            \(Self.begins("A"))
            > {"method":"item/started","params":{"item":{"type":"mcpToolCall","id":"c1","server":"eyeline","tool":"act","arguments":{"actions":[{"type":"click","element":17}]}},"threadId":"T","turnId":"A"}}
            > \(Self.act(0, in: "A"))
            < blue
            < decline
            > \(Self.act(1, in: "A"))
            < decline
            > \(readsIt)
            > \(Self.act(2, in: "A"))
            < accept
            """)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.letHandsWait(true)
        codex.mind.tell(Message(text: "Press it."))
        _ = await codex.thoughts(until: .doing("Clicking"))
        try await Task.sleep(for: .milliseconds(200))
        codex.mind.tell(Message(text: "No, the blue one."))
        codex.mind.letHandsWait(false)
        for _ in 0..<300 where codex.answers.count < 3 { try await Task.sleep(for: .milliseconds(10)) }
        #expect(codex.answers == ["0 decline", "1 decline", "2 accept"])
        #expect(Self.told(codex).last?.hasPrefix("(Your last act with 1 step has not been done.") == true, "\(Self.told(codex))")
        let kept = try JSONSerialization.jsonObject(with: Data(contentsOf: codex.folder.appending(path: "rest.json"))) as? [String: Any]
        #expect((kept?["args"] as? [String: Any])?.isEmpty == true, "nobody knows which of the two is meant")
    }

    /// `says`: what comes back from `act`, which has "Done." for them.
    private static func pressed(_ says: String, isError: Bool = false) -> String {
        let act = #""type":"mcpToolCall","id":"c1","server":"eyeline","tool":"act","arguments":{"actions":[{"type":"click"}],"done":"Done."}"#
        return """
            \(ready)
            < turn*start
            \(begins("A"))
            > {"method":"item/started","params":{"item":{\(act)},"threadId":"T","turnId":"A"}}
            > {"method":"item/completed","params":{"item":{\(act),"status":"\(isError ? "failed" : "completed")","result":{"content":[{"type":"text","text":"\(says)"}]}},"threadId":"T","turnId":"A"}}
            """
    }
    private static let isTold = #"They have just been told: \"Done.\" Do not say it again."#
    private static func delta(_ words: String, _ turn: String = "A") -> String {
        #"> {"method":"item/agentMessage/delta","params":{"threadId":"T","turnId":"\#(turn)","itemId":"m1","delta":"\#(words)"}}"#
    }

    /// Until now they heard it only when ChatGPT had seen the picture and said so, two seconds later.
    @Test func theyHearThatItIsDoneAsSoonAsItIs() async throws {
        for (says, isError, words, comes) in [
            (Self.isTold, false, ["(noth", "ing)"], [Thought.saying("Done."), .settled, .done]),
            (Self.isTold, false, ["It is", " gone."], [.saying("Done."), .settled, .saying("It is"), .saying(" gone."), .done]),
            (Self.isTold, true, ["No."], [.doing("Thinking"), .saying("No."), .done]),
            ("STOPPED after step 1 of 2.", false, ["No."], [.doing("Thinking"), .saying("No."), .done]),
        ] {
            let codex = try StandIn(([Self.pressed(says, isError: isError)] + words.map { Self.delta($0) } + [Self.ends("A")]).joined(separator: "\n"))
            codex.mind.start()
            _ = await codex.thoughts(until: .ready)
            codex.mind.tell(Message(text: "Press it."))
            #expect(await codex.thoughts(until: .done) == [.doing("Clicking")] + comes, "\(says)")
        }
    }

    /// The new order would else wait until it has had its last look, and "(nothing)" would become its first words.
    @Test func whatTheyWantAfterThatDoesNotWaitForItsLastLook() async throws {
        let codex = try StandIn("""
            \(Self.pressed(Self.isTold))
            \(Self.delta("(noth"))
            < turn*interrupt
            < turn*start
            \(Self.delta("ing)"))
            \(Self.ends("A", "interrupted"))
            \(Self.begins("B"))
            \(Self.delta("Opening it.", "B"))
            \(Self.ends("B"))
            """)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.tell(Message(text: "Press it."))
        _ = await codex.thoughts(until: .settled)
        try await Task.sleep(for: .milliseconds(100))
        codex.mind.tell(Message(text: "Now open the next one."))
        #expect(await codex.thoughts(until: .done) == [.saying("Opening it."), .done])
    }

    /// "Thinking" stood there for ever, and "stop" and "try again" changed nothing.
    @Test(arguments: [true, false]) func oneThatHangsIsEndedAndBeginsAnew(stops: Bool) async throws {
        let codex = try StandIn("""
            \(ready)
            < turn*start
            > {"id":ID,"result":{}}
            \(Self.begins("A"))
            """)
        codex.mind.hearsWithin = .milliseconds(300)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.tell(Message(text: "Open it."))
        try await Task.sleep(for: .milliseconds(600))
        if stops { codex.mind.interrupt() } else { codex.mind.tell(Message(text: "Go on.")) }
        let failed = Thought.failed("Codex does not answer. Try again.")
        #expect(await codex.thoughts(until: failed) == (stops ? [.done, failed] : [failed]), "it has heard the first one, and may think for as long as it likes")
        codex.mind.start()
        #expect(await codex.thoughts(until: .ready) == [.ready])
    }

    /// It is asked to end first, and one that hangs does not hear that either.
    @Test func oneThatHangsLeavesNoProcessBehind() async throws {
        let codex = try StandIn("deaf\n" + ready)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        let pid = try #require(Int32(String(contentsOf: codex.folder.appending(path: "pid"), encoding: .utf8).trimmingCharacters(in: .whitespacesAndNewlines)))
        kill(pid, SIGSTOP)
        codex.mind.stop()
        for _ in 0..<100 where kill(pid, 0) == 0 { try await Task.sleep(for: .milliseconds(100)) }
        #expect(kill(pid, 0) != 0)
    }

    /// Its hands begin before Codex has told what the request took, and a command goes on for long.
    @Test func aCommandInTheBackgroundDoesNotKeepItFromAsking() async throws {
        let codex = try StandIn("""
            \(ready)
            < turn*start
            \(sleeping)
            \(Self.steps(1...40, in: "A"))
            < turn*interrupt
            \(Self.ends("A", "interrupted"))
            """)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.tell(Message(text: "Start it and sort all the pictures."))
        #expect(await codex.thoughts(until: .done).suffix(2) == [Self.question, .done])
        let goesOn = Thought.background([Errand(id: "e1", name: "Running sleep 9; echo ready")])
        #expect(await codex.thoughts(until: goesOn) == [goesOn], "nobody has said stop")
        #expect(codex.heard("thread/backgroundTerminals/terminate").isEmpty)
    }

    /// It wants to be told when something is ready.
    private static let watches = #"> {"method":"item/completed","params":{"item":{"type":"mcpToolCall","id":"w1","server":"eyeline","tool":"tell_me_when"},"threadId":"T","turnId":"A"}}"#
    /// The command of `sleeping` is over.
    private static let slept = #"> {"method":"item/completed","params":{"item":{"type":"commandExecution","id":"e1","command":"sleep 9","status":"completed","aggregatedOutput":"ready\n","exitCode":0},"threadId":"T","turnId":"A"}}"#
    /// What it was told of something that is ready.
    private static func news(_ codex: StandIn) -> [String] {
        codex.heard("turn/start").compactMap { ($0["toolOutput"] as? [String: Any])?["output"] as? String }
    }
    private static func told(_ codex: StandIn) -> [String] {
        codex.heard("turn/start").compactMap { ($0["input"] as? [[String: Any]])?.first?["text"] as? String }.map(Briefing.asSaid)
    }

    /// `tell_me_when` is ready, and what comes of it may take long.
    @Test func whatNobodyHasJustAskedForIsNotStopped() async throws {
        let codex = try StandIn("""
            \(ready)
            < turn*start
            \(Self.begins("A"))
            \(Self.watches)
            \(Self.ends("A"))
            < tell_me_when
            \(Self.begins("B"))
            \(Self.steps(1...50, in: "B"))
            \(Self.ends("B"))
            """)
        try codex.wantsToBeTold()
        codex.mind.start()
        codex.mind.tell(Message(text: "Put it away when it is ready."))
        _ = await codex.thoughts(until: .done)
        try Data().write(to: codex.folder.appending(path: "connector/ready"))
        let thoughts = await codex.thoughts(until: .done)
        #expect(thoughts.filter { $0 == .doing("Pressing keys") }.count == 50 && !thoughts.contains(Self.question))
        #expect(codex.heard("turn/interrupt").isEmpty)
        #expect(Self.news(codex).first?.hasPrefix("(Eyeline says this") == true, "they were asked nothing by then")
    }

    /// Or else it could begin one after the other for ever.
    @Test func whatItHasBegunItselfBelongsToTheSameOrder() async throws {
        let codex = try StandIn("""
            \(ready)
            < turn*start
            \(sleeping)
            \(Self.steps(1...20, in: "A"))
            \(Self.ends("A"))
            \(Self.slept)
            < finished_command
            \(Self.begins("B"))
            \(Self.steps(21...40, in: "B"))
            < turn*interrupt
            \(Self.ends("B", "interrupted"))
            """)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.tell(Message(text: "Render it and put it away."))
        _ = await codex.thoughts(until: .done)
        #expect(await codex.thoughts(until: .done).suffix(2) == [Self.question, .done])
        #expect(Self.news(codex).first?.hasPrefix("This command has finished") == true, "they were asked nothing by then")
    }

    /// Or else the order that was just stopped could go on with that for as long as it likes, while nobody is there.
    @Test(arguments: [true, false]) func whatIsReadyDoesNotLetAStoppedOrderGoOnWithoutAnEnd(isWatched: Bool) async throws {
        let codex = try StandIn("""
            \(ready)
            < turn*start
            \(isWatched ? Self.begins("A") + "\n" + Self.watches : sleeping)
            \(Self.steps(1...40, in: "A"))
            < turn*interrupt
            \(Self.ends("A", "interrupted"))
            \(isWatched ? "" : Self.slept)
            < toolOutput
            \(Self.begins("B"))
            \(Self.steps(41...80, in: "B"))
            < turn*interrupt
            \(Self.ends("B", "interrupted"))
            < turn*start
            """)
        if isWatched { try codex.wantsToBeTold() }
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.tell(Message(text: "Render it, and sort all the pictures."))
        _ = await codex.thoughts(until: Self.question)
        _ = await codex.thoughts(until: .done)
        if isWatched { try Data().write(to: codex.folder.appending(path: "connector/ready")) }
        #expect(await codex.thoughts(until: .done).suffix(2) == [Self.question, .done])
        let news = try #require(Self.news(codex).first)
        #expect(news.hasPrefix(Brake.unanswered + (isWatched ? "(Eyeline says this" : "This command has finished")), "\(news)")
        codex.mind.tell(Message(text: "Yes."))
        for _ in 0..<300 where Self.told(codex).count < 2 { try await Task.sleep(for: .milliseconds(10)) }
        #expect(Self.told(codex).last == Brake.stopped + "Yes.")
    }

    /// Codex adds it to what they have ordered.
    @Test func whatIsReadyWhileItWorksBelongsToTheirOrder() async throws {
        let codex = try StandIn("""
            \(ready)
            < turn*start
            \(Self.begins("A"))
            \(Self.watches)
            \(Self.steps(1...20, in: "A"))
            < tell_me_when
            \(Self.steps(21...40, in: "A"))
            < turn*interrupt
            """)
        try codex.wantsToBeTold()
        try Data().write(to: codex.folder.appending(path: "connector/ready"))
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.tell(Message(text: "Render it, and sort all the pictures."))
        #expect(await codex.thoughts(until: .done).suffix(2) == [Self.question, .done])
    }

    /// A new conversation was asked for before their order, and it is there since. Going there now would lose what their yes is about, also
    /// when something else was ready meanwhile.
    @Test func goesOnInTheSameConversationAlsoWhenAnotherOneIsThere() async throws {
        let codex = try StandIn("""
            \(ready)
            \(Self.turn("A", says: "Yes.", long: 14000))
            \(Self.turn("B", says: "Sent.", long: 41000))
            < thread*start
            < turn*start
            \(Self.begins("C"))
            \(Self.watches)
            > {"id":7,"result":{"thread":{"id":"U"}}}
            \(Self.steps(1...40, in: "C"))
            < turn*interrupt
            \(Self.ends("C", "interrupted"))
            < tell_me_when
            \(Self.begins("D"))
            \(Self.steps(41...41, in: "D"))
            > {"method":"item/agentMessage/delta","params":{"threadId":"T","turnId":"D","itemId":"m","delta":"It is saved."}}
            \(Self.ends("D"))
            < turn*start
            \(Self.begins("E"))
            \(Self.asked(42, in: "E"))
            \(Self.ends("E", "interrupted"))
            """)
        try codex.wantsToBeTold()
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        for words in ["Open Kim", "Tell her it starts at ten", "Sort all the pictures"] {
            codex.mind.tell(Message(text: words))
            _ = await codex.thoughts(until: .done)
        }
        try Data().write(to: codex.folder.appending(path: "connector/ready"))
        _ = await codex.thoughts(until: .saying("It is saved."))
        _ = await codex.thoughts(until: .done)
        codex.mind.tell(Message(text: "Yes"))
        _ = await codex.thoughts(until: .done)
        codex.mind.tell(Message(text: "What did I tell her?"))
        for _ in 0..<300 where codex.heard("turn/start").count < 6 { try await Task.sleep(for: .milliseconds(10)) }
        #expect(codex.heard("turn/start").map { $0["threadId"] as? String } == ["T", "T", "T", "T", "T", "U"])
        #expect(Self.told(codex)[3] == Brake.stopped + "Yes")
    }

    /// They have said yes, and what is over then belongs to the answer that begins with that.
    @Test func whatIsOverAfterTheYesDoesNotTakeItBack() async throws {
        let codex = try StandIn("""
            \(ready)
            < turn*start
            \(sleeping)
            \(Self.steps(1...40, in: "A"))
            < turn*interrupt
            \(Self.ends("A", "interrupted"))
            < turn*start
            \(Self.begins("B"))
            \(Self.slept)
            < finished_command
            """)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.tell(Message(text: "Render it, and sort all the pictures."))
        _ = await codex.thoughts(until: .done)
        codex.mind.tell(Message(text: "Yes."))
        for _ in 0..<300 where Self.news(codex).isEmpty { try await Task.sleep(for: .milliseconds(10)) }
        #expect(Self.news(codex).first?.hasPrefix("This command has finished") == true)
    }

    /// The eye stops by itself then, and the AI only hears of an interruption. What they say next has nothing to do with the question.
    @Test func whoeverSaysStopHasAnsweredTheQuestion() async throws {
        let codex = try StandIn("""
            \(ready)
            < turn*start
            \(Self.begins("A"))
            \(Self.steps(1...40, in: "A"))
            < turn*interrupt
            \(Self.ends("A", "interrupted"))
            < turn*start
            """)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.tell(Message(text: "Sort all the pictures."))
        _ = await codex.thoughts(until: .done)
        codex.mind.interrupt()
        codex.mind.tell(Message(text: "Open the calendar."))
        for _ in 0..<300 where Self.told(codex).count < 2 { try await Task.sleep(for: .milliseconds(10)) }
        #expect(Self.told(codex) == ["Sort all the pictures.", "Open the calendar."])
    }

    /// Codex takes what they say into the answer that it is working on, and that can be one that was let go.
    @Test(arguments: [false, true]) func aWordOfTheirsBeginsAnew(wasWatched: Bool) async throws {
        let turn = wasWatched ? "B" : "A"
        let says = { (words: String) in
            #"> {"method":"item/agentMessage/delta","params":{"threadId":"T","turnId":"\#(turn)","itemId":"m","delta":"\#(words)"}}"#
        }
        let codex = try StandIn("""
            \(ready)
            < turn*start
            \(Self.begins("A"))
            \(wasWatched ? [Self.watches, Self.ends("A"), "< tell_me_when", Self.begins("B")].joined(separator: "\n") : "")
            \(Self.steps(1...30, in: turn))
            \(says("Halfway."))
            < the blue ones
            \(Self.steps(31...69, in: turn))
            \(says("Soon."))
            \(Self.steps(70...70, in: turn))
            """)
        if wasWatched { try codex.wantsToBeTold() }
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.tell(Message(text: "Sort all the pictures."))
        if wasWatched {
            _ = await codex.thoughts(until: .done)
            try Data().write(to: codex.folder.appending(path: "connector/ready"))
        }
        _ = await codex.thoughts(until: .saying("Halfway."))
        codex.mind.tell(Message(text: "Also the blue ones."))
        let step = [Thought.doing("Pressing keys"), .doing("Thinking")]
        #expect(await codex.thoughts(until: .saying("Soon.")) == Array(repeating: step, count: 39).joined() + [.saying("Soon.")])
        #expect(await codex.thoughts(until: Self.question).last == Self.question)
    }

    /// Each yes to a command is a word of theirs. To whoever wants no questions the eye says it by itself.
    @Test(arguments: [false, true]) func whoeverAllowsEachStepIsNotAsked(worksAlone: Bool) async throws {
        let steps = (1...41).map { number in
            let item = #"{"type":"commandExecution","id":"e\#(number)","command":"ls","commandActions":[{"type":"unknown"}]}"#
            return """
                > {"method":"item/started","params":{"item":\(item),"threadId":"T","turnId":"A"}}
                \(Self.asked(number, in: "A"))
                > {"method":"item/commandExecution/requestApproval","id":\(number),"params":{"kind":"command","threadId":"T","turnId":"A","itemId":"e\(number)","command":"ls"}}
                > {"method":"item/completed","params":{"item":\(item),"threadId":"T","turnId":"A"}}
                """
        }
        // It need not wait for their yes, which comes at the moment of the question here.
        let codex = try StandIn("""
            \(ready)
            < turn*start
            \(Self.begins("A"))
            \(steps.joined(separator: "\n"))
            > {"method":"item/agentMessage/delta","params":{"threadId":"T","turnId":"A","itemId":"m","delta":"Tidy."}}
            \(Self.ends("A"))
            """)
        codex.mind.worksAlone = worksAlone
        let think = codex.mind.onThought
        codex.mind.onThought = { [mind = codex.mind] in
            think?($0)
            if case .asks(let id, _) = $0 { mind.answer(id: id, allow: true) }
        }
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.tell(Message(text: "Tidy up."))
        #expect(await codex.thoughts(until: .done).suffix(2) == [worksAlone ? Self.question : .saying("Tidy."), .done])
    }

    /// The conversation that looks it up belongs to the answer that wants it. Codex tells the numbers of either again when it hears how
    /// full the plan is.
    @Test func whatASearchTakesIsCountedOnce() async throws {
        let first = Self.asked(1, in: "A"), lookedUp = Self.asked(9, in: "B").replacing(#""threadId":"T""#, with: #""threadId":"S""#)
        let codex = try StandIn("""
            \(Self.searches.replacing("< thread*start", with: first + "\n< thread*start"))
            \(lookedUp)
            \(first)
            > {"method":"turn/completed","params":{"threadId":"S","turn":{"id":"B","status":"completed","error":null}}}
            < contentItems
            \(lookedUp)
            \(Self.asked(2, in: "A"))
            \(Self.asked(2, in: "A"))
            \(Self.ends("A"))
            """)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.tell(Message(text: "Who won?"))
        let spent = try await codex.spent.until(1, by: "codex")
        #expect(spent == ["3 2700 12000 180 \(Choices.codex[0].id)"])
    }

    @Test func aNoteIsWrittenDownAsOne() async throws {
        let codex = try StandIn("""
            \(ready)
            < turn*start
            \(Self.begins("A"))
            \(Self.steps(1...4, in: "A"))
            \(Self.ends("A"))
            < Nobody said this
            \(Self.begins("B"))
            \(Self.asked(5, in: "B"))
            \(Self.ends("B"))
            """)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.tell(Message(text: "Put it away."))
        let spent = try await codex.spent.until(2, by: "codex"), model = Choices.codex[0].id
        #expect(spent == ["4 3600 10000 240 \(model)", "1 900 5000 60 \(model) note"])
    }

    @Test func tellsHowFullThePlanIs() async throws {
        let limits = #"{"primary":{"usedPercent":40,"windowDurationMins":300,"resetsAt":1800000000},"secondary":{"usedPercent":7,"windowDurationMins":10080,"resetsAt":1800400000}}"#
        let codex = try StandIn("""
            \(ready)
            < turn*start
            > {"method":"account/rateLimits/updated","params":{"rateLimits":\(limits)}}
            > {"method":"account/rateLimits/updated","params":{"rateLimits":\(limits)}}
            > {"method":"turn/started","params":{"threadId":"T","turn":{"id":"A","status":"inProgress"}}}
            > {"method":"turn/completed","params":{"threadId":"T","turn":{"id":"A","status":"completed","error":null}}}
            """)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.tell(Message(text: "hello"))
        let plan = [Window(hours: 5, used: 40, until: 1_800_000_000), Window(hours: 168, used: 7, until: 1_800_400_000)]
        #expect(await codex.thoughts(until: .done) == [.plan(plan), .done])
    }

    /// What it was asked for with each answer: the conversation, and another model.
    private func turns(_ codex: StandIn) -> [String] {
        codex.heard("turn/start").map { turn in ["threadId", "model", "effort"].compactMap { turn[$0] as? String }.joined(separator: " ") }
    }

    /// The plan is known only after the conversation has begun.
    @Test func whereNothingWasSaidYetTheRightModelComesWithTheFirstSentence() async throws {
        let codex = try StandIn("\(ready)\n\(Self.turn("A", says: "Yes.", long: 14000))\n\(Self.turn("B", says: "Sent.", long: 15000))")
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.savesUsage = true
        for text in ["Open the chat", "Write to Kim"] {
            codex.mind.tell(Message(text: text))
            _ = await codex.thoughts(until: .done)
        }
        #expect(turns(codex) == ["T \(CodexMind.small) high", "T"], "it stays the small one")
        #expect(codex.heard("thread/start").count == 1, "a new conversation would have to read the instructions again")
    }

    @Test func whoeverChangesTheirMindGetsTheChosenModel() async throws {
        let codex = try StandIn("""
            \(ready)
            \(Self.turn("A", says: "Yes.", long: 14000))
            \(Self.another)
            < unsubscribe
            \(Self.turn("B", says: "Sent.", long: 15000))
            """)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.tell(Message(text: "Open the chat"))
        _ = await codex.thoughts(until: .done)
        codex.mind.savesUsage = true
        _ = await codex.thoughts(until: Self.isThere)
        codex.mind.savesUsage = false
        codex.mind.tell(Message(text: "Write to Kim"))
        _ = await codex.thoughts(until: .done)
        #expect(turns(codex) == ["T", "T"], "not in the one that was made for the small model")
    }

    /// An update names only what has changed.
    @Test func aFullWeekIsNotForgotten() async throws {
        let five = #""primary":{"usedPercent":40,"windowDurationMins":300,"resetsAt":1800000000}"#
        let week = #""secondary":{"usedPercent":80,"windowDurationMins":10080,"resetsAt":1800400000}"#
        let later = five.replacing("40", with: "41")
        let codex = try StandIn("""
            \(ready)
            > {"method":"account/rateLimits/updated","params":{"rateLimits":{\(five),\(week)}}}
            > {"method":"account/rateLimits/updated","params":{"rateLimits":{\(later),"secondary":null}}}
            """)
        codex.mind.start()
        let plan = [Window(hours: 5, used: 41, until: 1_800_000_000), Window(hours: 168, used: 80, until: 1_800_400_000)]
        #expect(await codex.thoughts(until: .plan(plan)).last == .plan(plan))
    }

    @Test func hearsThatItMayWorkAlone() async throws {
        let codex = try StandIn("""
            \(ready)
            < turn*start
            > {"method":"turn/started","params":{"threadId":"T","turn":{"id":"A","status":"inProgress"}}}
            > {"method":"turn/completed","params":{"threadId":"T","turn":{"id":"A","status":"completed","error":null}}}
            """)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.worksAlone = true
        codex.mind.tell(Message(text: "Go."))
        _ = await codex.thoughts(until: .done)
        let input = try #require(codex.heard("turn/start").first?["input"] as? [[String: Any]])
        let said = Briefing.asSaid(try #require(input.first?["text"] as? String))
        #expect(said.contains(asking(worksAlone: true)) && said.hasSuffix("Go."))
    }

    @Test func putsWhatIsSaidLaterOnANewLine() async throws {
        let codex = try StandIn("""
            \(ready)
            < turn*start
            > {"method":"turn/started","params":{"threadId":"T","turn":{"id":"A","status":"inProgress"}}}
            < Meanwhile
            > {"method":"item/started","params":{"item":{"type":"agentMessage","id":"m1","text":""},"threadId":"T","turnId":"A"}}
            > {"method":"item/agentMessage/delta","params":{"threadId":"T","turnId":"A","itemId":"m1","delta":"56."}}
            > {"method":"item/started","params":{"item":{"type":"agentMessage","id":"m2","text":""},"threadId":"T","turnId":"A"}}
            > {"method":"item/agentMessage/delta","params":{"threadId":"T","turnId":"A","itemId":"m2","delta":"The cake is ready."}}
            > {"method":"turn/completed","params":{"threadId":"T","turn":{"id":"A","status":"completed","error":null}}}
            """)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.tell(Message(text: "Bake a cake."))
        codex.mind.tell(Message(text: "Meanwhile, what is seven times eight?"))
        #expect(await codex.thoughts(until: .done) == [.saying("56."), .saying("\n"), .saying("The cake is ready."), .done])
    }

    @Test(arguments: [
        (#""type":"mcpToolCall","server":"eyeline","tool":"look","arguments":{}"#, "Looking at the screen"),
        (#""type":"mcpToolCall","server":"eyeline","tool":"elements","arguments":{}"#, "Looking for the right button"),
        (#""type":"mcpToolCall","server":"eyeline","tool":"wait_for_change","arguments":{}"#, "Waiting for the screen to change"),
        (#""type":"mcpToolCall","server":"eyeline","tool":"act","arguments":{"actions":[{"type":"click","x":979,"y":674}]}"#, "Clicking"),
        (#""type":"mcpToolCall","server":"eyeline","tool":"act","arguments":{"actions":[{"type":"wait","ms":9},{"type":"type","text":"hi"}]}"#, "Typing"),
        (#""type":"mcpToolCall","server":"eyeline","tool":"act","arguments":{"app":"Safari","actions":[{"type":"open_app"},{"type":"open","url":"https://a.example"}]}"#, "Opening Safari, opening a page"),
        (#""type":"mcpToolCall","server":"eyeline","tool":"act","arguments":{"actions":[{"type":"wait","ms":9}]}"#, "Waiting"),
        (#""type":"mcpToolCall","server":"eyeline","tool":"act","arguments":{"actions":[{"type":"click","area":[0,0,400,300],"times":30}]}"#, "Clicking what comes up"),
        (#""type":"mcpToolCall","server":"eyeline","tool":"act","arguments":{"actions":[{"type":"click"}],"watch":5}"#, "Clicking, watching the screen"),
        (#""type":"mcpToolCall","server":"eyeline","tool":"act","arguments":{"actions":[{"type":"wait","ms":9}],"watch":5}"#, "Watching the screen"),
        (#""type":"dynamicToolCall","tool":"search_web","arguments":{"question":"Who won?"}"#, "Searching the web"),
        (#""type":"commandExecution","command":"ls","processId":"7","commandActions":[{"type":"listFiles","command":"ls"}]"#, "Reading files"),
        (#""type":"commandExecution","command":"make","processId":"7","commandActions":[{"type":"unknown","command":"make"}]"#, "Running a command"),
    ])
    func saysWhatItDoes(item: String, words: String) async throws {
        let codex = try StandIn("""
            \(ready)
            < turn*start
            > {"method":"turn/started","params":{"threadId":"T","turn":{"id":"A","status":"inProgress"}}}
            > {"method":"item/started","params":{"item":{"id":"i1",\(item)},"threadId":"T","turnId":"A"}}
            """)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.tell(Message(text: "Go."))
        #expect(await codex.thoughts(until: .doing(words)) == [.doing(words)])
    }

    /// It wants to know something from the web, and a second conversation begins for that.
    private static let searches = """
        \(ready)
        < turn*start
        > {"method":"turn/started","params":{"threadId":"T","turn":{"id":"A","status":"inProgress"}}}
        > {"method":"item/tool/call","id":7,"params":{"threadId":"T","turnId":"A","callId":"c","tool":"search_web","arguments":{"question":"Who won?"}}}
        < thread*start
        > {"id":ID,"result":{"thread":{"id":"S"}}}
        < turn*start
        > {"method":"turn/started","params":{"threadId":"S","turn":{"id":"B","status":"inProgress"}}}
        > {"method":"item/agentMessage/delta","params":{"threadId":"S","turnId":"B","itemId":"m1","delta":"The reds"}}
        """

    @Test(arguments: [true, false]) func looksUpTheWebInAConversationOfItsOwn(isFound: Bool) async throws {
        let codex = try StandIn("""
            \(Self.searches)
            \(isFound ? #"> {"method":"item/completed","params":{"threadId":"S","turnId":"B","item":{"type":"agentMessage","id":"m1","text":"The reds won."}}}"# : "")
            > {"method":"turn/completed","params":{"threadId":"S","turn":{"id":"B","status":"\(isFound ? "completed" : "failed")","error":\(isFound ? "null" : #"{"message":"No network."}"#)}}}
            < contentItems
            > {"method":"item/agentMessage/delta","params":{"threadId":"T","turnId":"A","itemId":"m2","delta":"The reds."}}
            > {"method":"turn/completed","params":{"threadId":"T","turn":{"id":"A","status":"completed","error":null}}}
            """)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.tell(Message(text: "Who won?"))
        #expect(await codex.thoughts(until: .done) == [.saying("The reds."), .done], "what the second one writes is not for the person")

        let result = try #require(codex.results.first { $0["contentItems"] != nil }), text = (result["contentItems"] as? [[String: Any]])?.first?["text"]
        #expect(result["success"] as? Bool == isFound)
        #expect(text as? String == (isFound ? "The reds won." : "The search did not work: No network."))
        #expect(codex.heard("thread/unsubscribe").map { $0["threadId"] as? String } == ["S"])

        let threads = codex.heard("thread/start"), configs = threads.compactMap { $0["config"] as? [String: Any] }
        #expect(configs.map { $0["web_search"] as? String } == ["disabled", "live"])
        #expect((threads[0]["dynamicTools"] as? [[String: Any]])?.map { $0["name"] as? String } == ["search_web"] && threads[1]["dynamicTools"] == nil)
        // A web page can want something from it, but it can do nothing.
        #expect((configs[1]["mcp_servers"] as? [String: [String: Bool]]) == ["eyeline": ["enabled": false], "figma": ["enabled": false]])
        #expect((configs[1]["features"] as? [String: Bool])?["shell_tool"] == false && threads[1]["approvalPolicy"] as? String == "never")
    }

    /// Also when they say stop before the search has quite begun.
    @Test(arguments: [true, false]) func aSearchEndsWithTheAnswerThatWantedIt(hasBegun: Bool) async throws {
        let isBeginning = #"> {"method":"turn/started","params":{"threadId":"S","turn":{"id":"B","status":"inProgress"}}}"#
        let news = #"> {"method":"account/rateLimits/updated","params":{"rateLimits":{"primary":{"usedPercent":1,"windowDurationMins":300}}}}"#
        let codex = try StandIn("""
            \(hasBegun ? Self.searches : Self.searches.components(separatedBy: isBeginning)[0])
            \(news)
            < turn*interrupt
            \(hasBegun ? "" : isBeginning)
            < "S"
            > {"method":"item/completed","params":{"threadId":"S","turnId":"B","item":{"type":"agentMessage","id":"m1","text":"The reds won."}}}
            > {"method":"turn/completed","params":{"threadId":"S","turn":{"id":"B","status":"interrupted","error":null}}}
            < unsubscribe
            """)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.tell(Message(text: "Who won?"))
        _ = await codex.thoughts(until: Self.isThere)
        codex.mind.interrupt()
        #expect(await codex.thoughts(until: .done) == [.done])
        for _ in 0..<300 where codex.heard("thread/unsubscribe").isEmpty { try await Task.sleep(for: .milliseconds(10)) }
        #expect(codex.heard("turn/interrupt").map { $0["turnId"] as? String } == ["A", "B"])
        #expect(codex.heard("thread/unsubscribe").map { $0["threadId"] as? String } == ["S"])
        #expect(!codex.results.contains { $0["contentItems"] != nil })
    }

    @Test(arguments: [(true, "accept"), (false, "decline")])
    func asksBeforeACommand(allow: Bool, decision: String) async throws {
        let codex = try StandIn("""
            \(ready)
            < turn*start
            > {"method":"turn/started","params":{"threadId":"T","turn":{"id":"A","status":"inProgress"}}}
            > {"method":"item/commandExecution/requestApproval","id":0,"params":{"kind":"command","threadId":"T","turnId":"A","itemId":"e1","reason":"May I create the folder?","command":"/bin/zsh -lc 'mkdir -p ~/Desktop/Cake'"}}
            < \(decision)
            > {"method":"serverRequest/resolved","params":{"threadId":"T","requestId":0}}
            > {"method":"turn/completed","params":{"threadId":"T","turn":{"id":"A","status":"completed","error":null}}}
            """)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.tell(Message(text: "Make a folder."))
        let question = Thought.asks(id: "0", what: "Run a command: mkdir -p ~/Desktop/Cake\nCodex says: May I create the folder?")
        #expect(await codex.thoughts(until: question) == [question])
        codex.mind.answer(id: "0", allow: allow)
        #expect(await codex.thoughts(until: .done) == [.done])
    }

    @Test func asksBeforeAFileUntilCodexNoLongerNeedsIt() async throws {
        let codex = try StandIn("""
            \(ready)
            < turn*start
            > {"method":"turn/started","params":{"threadId":"T","turn":{"id":"A","status":"inProgress"}}}
            > {"method":"item/started","params":{"item":{"type":"fileChange","id":"e1","changes":[{"path":"/work/a.txt","kind":{"type":"add"},"diff":"a"},{"path":"/work/b.txt","kind":{"type":"update","move_path":null},"diff":"b"}]},"threadId":"T","turnId":"A"}}
            > {"method":"item/fileChange/requestApproval","id":4,"params":{"threadId":"T","turnId":"A","itemId":"e1","reason":null,"grantRoot":"/work"}}
            > {"method":"serverRequest/resolved","params":{"threadId":"T","requestId":4}}
            """)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.tell(Message(text: "Write it down."))
        #expect(await codex.thoughts(until: .askedNoMore(id: "4")) == [
            .doing("Changing files"),
            .asks(id: "4", what: "Create the file /work/a.txt:\na\nChange the file /work/b.txt:\nb\nAnd change anything else in /work"),
            .askedNoMore(id: "4"),
        ])
    }

    @Test func saysNoToWhatItCannotShow() async throws {
        let codex = try StandIn("""
            \(ready)
            < turn*start
            > {"method":"turn/started","params":{"threadId":"T","turn":{"id":"A","status":"inProgress"}}}
            > {"method":"item/permissions/requestApproval","id":0,"params":{"threadId":"T","turnId":"A","itemId":"e1","permissions":{}}}
            < error
            > {"method":"turn/completed","params":{"threadId":"T","turn":{"id":"A","status":"completed","error":null}}}
            """)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.tell(Message(text: "Go."))
        #expect(await codex.thoughts(until: .done) == [.done])
    }

    @Test func tellsTheResultOfWorkThatOutlivesItsAnswer() async throws {
        let codex = try StandIn("""
            \(ready)
            < turn*start
            \(sleeping)
            > {"method":"turn/completed","params":{"threadId":"T","turn":{"id":"A","status":"completed","error":null}}}
            > {"method":"item/completed","params":{"item":{"type":"commandExecution","id":"e1","command":"/bin/zsh -lc 'sleep 9; echo ready'","processId":"93387","status":"completed","aggregatedOutput":"ready\\n","exitCode":0},"threadId":"T","turnId":"A"}}
            < finished_command
            > {"method":"turn/started","params":{"threadId":"T","turn":{"id":"B","status":"inProgress"}}}
            > {"method":"item/agentMessage/delta","params":{"threadId":"T","turnId":"B","itemId":"m1","delta":"Ready."}}
            """)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.tell(Message(text: "Start it."))
        #expect(await codex.thoughts(until: .saying("Ready.")) == [
            .doing("Running a command"), .background([Errand(id: "e1", name: "Running sleep 9; echo ready")]), .done, .background([]), .saying("Ready."),
        ])
        let result = try #require(codex.heard("turn/start").last?["toolOutput"] as? [String: Any])
        #expect(result["output"] as? String == "This command has finished with exit code 0: sleep 9; echo ready\nIt printed:\nready\n")
    }

    @Test func hearsWhatWasSaidWhileItStarted() async throws {
        let codex = try StandIn("""
            \(ready)
            < turn*start
            > {"method":"turn/started","params":{"threadId":"T","turn":{"id":"A","status":"inProgress"}}}
            > {"method":"turn/completed","params":{"threadId":"T","turn":{"id":"A","status":"completed","error":null}}}
            """)
        codex.mind.start()
        codex.mind.tell(Message(text: "What is this?", picture: Data([1])))
        #expect(await codex.thoughts(until: .done) == [.ready, .done])
        let input = try #require(codex.heard("turn/start").first?["input"] as? [[String: Any]])
        #expect(input.first?["text"] as? String == "What is this?" && input.count == 2)
    }

    @Test func anAnswerThatWasStoppedBeforeItBeganEndsAtOnce() async throws {
        let codex = try StandIn("""
            \(ready)
            < turn*start
            > {"method":"turn/started","params":{"threadId":"T","turn":{"id":"A","status":"inProgress"}}}
            """)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.tell(Message(text: "Delete it."))
        codex.mind.interrupt()
        #expect(await codex.thoughts(until: .done) == [.done])
        for _ in 0..<300 where codex.heard("turn/interrupt").isEmpty { try await Task.sleep(for: .milliseconds(10)) }
        #expect(codex.heard("turn/interrupt").first?["turnId"] as? String == "A")
    }

    private static func act(_ id: Int, in turn: String) -> String {
        #"{"method":"mcpServer/elicitation/request","id":\#(id),"params":{"threadId":"T","turnId":"\#(turn)","serverName":"eyeline","mode":"form","_meta":{"codex_approval_kind":"mcp_tool_call","tool_name":"act"},"message":"Allow?"}}"#
    }

    /// They are silent, and their words lack nothing.
    @Test(arguments: [(#"{"type":"click","name":"Second garden"}"#, true), (#"{"type":"type","name":"Title","text":"Roses"}"#, false)])
    func whatDoesNoHarmGoesOutInThePause(step: String, goesOut: Bool) async throws {
        let codex = try StandIn("""
            \(ready)
            < turn*start
            > {"method":"turn/started","params":{"threadId":"T","turn":{"id":"A","status":"inProgress"}}}
            > {"method":"item/started","params":{"item":{"type":"mcpToolCall","id":"c1","tool":"act","arguments":{"actions":[\(step)]}},"threadId":"T","turnId":"A"}}
            > \(Self.act(0, in: "A"))
            """)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        #expect(codex.mind.hold())
        codex.mind.tell(Message(text: "Open the second garden.\(Past.controls) in the app in front: 7 link \"Second garden\".)"))
        try await Task.sleep(for: .milliseconds(200))
        #expect(codex.answers.isEmpty)
        codex.mind.letHarmlessOut(true)
        try await Task.sleep(for: .milliseconds(100))
        #expect(codex.answers == (goesOut ? ["0 accept"] : []))
        codex.mind.release()
        for _ in 0..<300 where codex.answers.isEmpty { try await Task.sleep(for: .milliseconds(10)) }
        #expect(codex.answers == ["0 accept"])
    }

    @Test func itsHandsWaitUntilTheSentenceIsOver() async throws {
        let codex = try StandIn("""
            \(ready)
            < turn*start
            > {"method":"turn/started","params":{"threadId":"T","turn":{"id":"A","status":"inProgress"}}}
            > \(Self.act(0, in: "A"))
            > {"method":"item/agentMessage/delta","params":{"threadId":"T","turnId":"A","itemId":"m1","delta":"Clicking."}}
            < accept
            > {"method":"serverRequest/resolved","params":{"threadId":"T","requestId":0}}
            > \(Self.act(1, in: "A"))
            < accept
            > {"method":"turn/completed","params":{"threadId":"T","turn":{"id":"A","status":"completed","error":null}}}
            """)
        #expect(!codex.mind.hold())
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        #expect(codex.mind.hold())
        codex.mind.tell(Message(text: "Click on archive."))
        #expect(!codex.mind.hold(), "it is busy")
        #expect(await codex.thoughts(until: .saying("Clicking.")) == [.saying("Clicking.")])
        try await Task.sleep(for: .milliseconds(100))
        #expect(codex.answers.isEmpty)
        codex.mind.release()
        // The second one comes when nobody has to wait any more.
        #expect(await codex.thoughts(until: .done) == [.done])
        #expect(codex.answers == ["0 accept", "1 accept"])
    }

    @Test func nothingIsLeftOfASentenceThatWentOn() async throws {
        let codex = try StandIn("""
            \(ready)
            < turn*start
            wait
            > {"method":"turn/started","params":{"threadId":"T","turn":{"id":"A","status":"inProgress"}}}
            < turn*interrupt
            > \(Self.act(0, in: "A"))
            > {"method":"item/agentMessage/delta","params":{"threadId":"T","turnId":"A","itemId":"m1","delta":"Deleted."}}
            < turn*start
            < decline
            > {"method":"turn/completed","params":{"threadId":"T","turn":{"id":"A","status":"interrupted","error":null}}}
            > {"method":"turn/started","params":{"threadId":"T","turn":{"id":"B","status":"inProgress"}}}
            > {"method":"item/agentMessage/delta","params":{"threadId":"T","turnId":"B","itemId":"m2","delta":"Okay."}}
            > \(Self.act(1, in: "B"))
            < accept
            > {"method":"turn/completed","params":{"threadId":"T","turn":{"id":"B","status":"completed","error":null}}}
            """)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        #expect(codex.mind.hold())
        codex.mind.tell(Message(text: "Delete it"))
        // It has not even begun when the person goes on. The whole sentence must not become a part of the old answer.
        codex.mind.interrupt()
        codex.mind.tell(Message(text: "Delete it never"))
        codex.mind.release()
        try await Task.sleep(for: .milliseconds(100))
        #expect(codex.heard("turn/start").count == 1 && codex.heard("turn/interrupt").isEmpty)
        #expect(await codex.thoughts(until: .saying("Okay.")) == [.done, .saying("Okay.")])
        #expect(await codex.thoughts(until: .done) == [.done])
        #expect(codex.answers == ["0 decline", "1 accept"])
    }

    @Test func fallsSilentWhenInterrupted() async throws {
        let codex = try StandIn("""
            \(ready)
            < turn*start
            \(sleeping)
            < turn*interrupt
            > {"method":"item/agentMessage/delta","params":{"threadId":"T","turnId":"A","itemId":"m1","delta":"too late"}}
            > {"method":"turn/completed","params":{"threadId":"T","turn":{"id":"A","status":"interrupted","error":null}}}
            < 93387
            > {"method":"item/completed","params":{"item":{"type":"commandExecution","id":"e1","command":"sleep 9","status":"failed","aggregatedOutput":null,"exitCode":143},"threadId":"T","turnId":"A"}}
            < turn*start
            > {"method":"turn/started","params":{"threadId":"T","turn":{"id":"B","status":"inProgress"}}}
            > {"method":"item/agentMessage/delta","params":{"threadId":"T","turnId":"B","itemId":"m2","delta":"Four."}}
            """)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.tell(Message(text: "Start it."))
        _ = await codex.thoughts(until: .doing("Running a command"))
        codex.mind.interrupt()
        codex.mind.tell(Message(text: "What is two plus two?"))
        #expect(await codex.thoughts(until: .saying("Four.")) == [.done, .saying("Four.")])
        #expect(codex.heard("turn/start").count == 2)
    }

    /// A click that is over is no longer what it does. Nobody else says that it thinks then.
    @Test func theLabelOfAStepGoesWhenTheStepIsOver() async throws {
        func tells(_ what: String, _ id: String, _ tool: String) -> String {
            let item = #"{"type":"mcpToolCall","id":"\#(id)","server":"eyeline","tool":"\#(tool)","arguments":{"actions":[{"type":"click"}]}}"#
            return #"> {"method":"item/\#(what)","params":{"item":\#(item),"threadId":"T","turnId":"A"}}"#
        }
        let says = { (words: String) in
            #"> {"method":"item/agentMessage/delta","params":{"threadId":"T","turnId":"A","itemId":"m","delta":"\#(words)"}}"#
        }
        let codex = try StandIn("""
            \(ready)
            < turn*start
            \(Self.begins("A"))
            \(tells("started", "c1", "act"))
            \(tells("started", "l1", "look"))
            \(tells("completed", "l1", "look"))
            \(says("One more."))
            \(tells("completed", "c1", "act"))
            \(tells("started", "c2", "act"))
            \(tells("completed", "c2", "act"))
            \(tells("completed", "c2", "act"))
            \(says("Fine."))
            \(Self.ends("A"))
            """)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.tell(Message(text: "Click on both."))
        // Only when all of them are over, once, and not into what it says.
        #expect(await codex.thoughts(until: .done) == [
            .doing("Clicking"), .doing("Looking at the screen"), .saying("One more."), .doing("Clicking"), .doing("Thinking"), .saying("Fine."), .done,
        ])
    }

    @Test func goesOnInTheSameConversationAfterAUsedUpPlan() async throws {
        let codex = try StandIn("""
            \(ready)
            < turn*start
            > {"method":"turn/started","params":{"threadId":"T","turn":{"id":"A","status":"inProgress"}}}
            > {"method":"turn/completed","params":{"threadId":"T","turn":{"id":"A","status":"failed","error":{"message":"You have hit your usage limit. Try again at 9 PM.","codexErrorInfo":"usageLimitExceeded"}}}}
            """)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.tell(Message(text: "Hello?"))
        let failed = Thought.failed("Codex says: You have hit your usage limit. Try again at 9 PM.")
        #expect(await codex.thoughts(until: failed) == [failed])
        codex.mind.start()
        #expect(await codex.thoughts(until: .ready) == [.ready])
        #expect(codex.heard("thread/start").count == 1)
    }

    @Test func startsAgainAfterItDied() async throws {
        let codex = try StandIn("""
            \(ready)
            < turn*start
            \(sleeping)
            wait
            exit
            """)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        codex.mind.tell(Message(text: "Start it."))
        let failed = Thought.failed("Codex has stopped by itself. Try again. If it stops again, type codex in the Terminal app to see why.")
        #expect(await codex.thoughts(until: failed) == [.doing("Running a command"), failed])
        codex.mind.start()
        #expect(await codex.thoughts(until: .ready) == [.ready])
    }

    @Test func saysThatItsHandsAreMissing() async throws {
        let codex = try StandIn("""
            \(ready)
            > {"method":"mcpServer/startupStatus/updated","params":{"name":"figma","status":"failed","error":"no such file"}}
            > {"method":"mcpServer/startupStatus/updated","params":{"name":"eyeline","status":"starting"}}
            > {"method":"mcpServer/startupStatus/updated","params":{"name":"eyeline","status":"failed","error":"no such file"}}
            """)
        codex.mind.start()
        let failed = Thought.failed("Eyeline's hands did not start. Quit Eyeline and open it again.")
        #expect(await codex.thoughts(until: failed) == [.ready, failed])
    }

    @Test func saysThatNobodyIsSignedIn() async throws {
        let codex = try StandIn("""
            < initialize
            > {"id":ID,"result":{}}
            < account
            > {"id":ID,"result":{"account":null,"requiresOpenaiAuth":true}}
            """)
        codex.mind.start()
        #expect(await codex.thoughts(until: .signedOut) == [.signedOut])
    }

    @Test func saysThatCodexIsMissing() async throws {
        let codex = try StandIn(nil)
        codex.mind.start()
        let failed = Thought.failed("Codex is not installed. Install the ChatGPT app or Codex, then try again.")
        #expect(await codex.thoughts(until: failed) == [failed])
    }

    /// It calls `tell_me_when`, ends its answer, and hears later what came of it.
    @Test(arguments: [true, false]) func eyelineWatchesWhatIsSlow(untilItIsReady: Bool) async throws {
        let codex = try StandIn("""
            \(ready)
            < turn*start
            > {"method":"turn/started","params":{"threadId":"T","turn":{"id":"A","status":"inProgress"}}}
            > {"method":"item/completed","params":{"item":{"type":"mcpToolCall","id":"w1","server":"eyeline","tool":"tell_me_when"},"threadId":"T","turnId":"A"}}
            > {"method":"turn/completed","params":{"threadId":"T","turn":{"id":"A","status":"completed"}}}
            < tell_me_when
            > {"method":"turn/started","params":{"threadId":"T","turn":{"id":"B","status":"inProgress"}}}
            > {"method":"item/agentMessage/delta","params":{"threadId":"T","turnId":"B","itemId":"m1","delta":"It is ready."}}
            """)
        try codex.wantsToBeTold()
        codex.mind.start()
        codex.mind.tell(Message(text: "Render it."))
        let waits = Thought.background([Errand(id: "watch-1", name: "Waiting until Studio says \u{201C}Render complete\u{201D}")])
        #expect(await codex.thoughts(until: .done) == [.ready, waits, .done])
        guard untilItIsReady else {
            codex.mind.stopTask("watch-1")
            return #expect(await codex.thoughts(until: .background([])) == [.background([])])
        }
        try Data().write(to: codex.folder.appending(path: "connector/ready"))
        #expect(await codex.thoughts(until: .saying("It is ready.")) == [.background([]), .saying("It is ready.")])
        let output = (codex.heard("turn/start").last?["toolOutput"] as? [String: Any])?["output"] as? String ?? ""
        #expect(output.contains("Render complete\u{201D}: Ready after 9 seconds."), "\(output)")
    }

    @Test func leavesNoProcessBehind() async throws {
        let codex = try StandIn(ready)
        codex.mind.start()
        _ = await codex.thoughts(until: .ready)
        let process = try #require(pid_t(String(contentsOf: codex.folder.appending(path: "pid"), encoding: .utf8).trimmingCharacters(in: .newlines)))
        #expect(kill(process, 0) == 0)
        codex.mind.stop()
        for _ in 0..<100 where kill(process, 0) == 0 { try await Task.sleep(for: .milliseconds(20)) }
        #expect(kill(process, 0) == -1)
    }
}

/// How codex-cli 0.179.0 opens a conversation. These lines and those in the tests are recorded, without the fields that nobody reads.
private let ready = """
    < initialize
    > {"id":ID,"result":{"userAgent":"eyeline/0.179.0"}}
    < account
    > {"id":ID,"result":{"account":{"type":"chatgpt"},"requiresOpenaiAuth":true}}
    < config
    > {"id":ID,"result":{"config":{"mcp_servers":{"figma":{"command":"figma"},"eyeline":{"command":"old"}}}}}
    < thread*start
    > {"id":ID,"result":{"thread":{"id":"T","ephemeral":true}}}
    """

private let sleeping = """
    > {"method":"turn/started","params":{"threadId":"T","turn":{"id":"A","status":"inProgress"}}}
    > {"method":"item/started","params":{"item":{"type":"commandExecution","id":"e1","command":"/bin/zsh -lc 'sleep 9; echo ready'","processId":"93387","commandActions":[{"type":"unknown","command":"sleep 9; echo ready"}]},"threadId":"T","turnId":"A"}}
    """

/// A `codex` that plays a recording. After "< word" it waits for a line with that word, after "> " comes what it answers.
@MainActor private final class StandIn {
    let folder = FileManager.default.temporaryDirectory.appending(path: "codex-\(UUID().uuidString)")
    let mind: CodexMind
    private let stream: AsyncStream<Thought>
    private let sink: AsyncStream<Thought>.Continuation

    private static let script = #"""
        cd "$(dirname "$0")"
        [ "$1" = debug ] && exec cat list
        echo $$ > pid
        exec 3< recording
        while IFS= read -r step <&3; do
            case $step in
            "< "*)
                while IFS= read -r line; do
                    printf '%s\n' "$line" >> heard
                    case $line in *${step#< }*) break ;; esac
                done
                id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p') ;;
            "> "*'"id":ID'*) printf '%s\n' "${step#> }" | sed "s/\"id\":ID/\"id\":$id/" ;;
            "> "*) printf '%s\n' "${step#> }" ;;
            wait) sleep 0.3 ;;
            deaf) trap '' TERM ;;
            exit) exit 1 ;;
            esac
        done
        while IFS= read -r line; do printf '%s\n' "$line" >> heard; done
        """#

    /// `models`: what `codex debug models` writes. Nil: this Codex does not know that.
    init(_ recording: String?, models: String? = nil) throws {
        (stream, sink) = AsyncStream.makeStream()
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        var program = folder.appending(path: "codex")
        if let recording {
            try recording.replacing("MEMORY", with: folder.path + "/memory").appending("\n").write(to: folder.appending(path: "recording"), atomically: true, encoding: .utf8)
            try models?.write(to: folder.appending(path: "list"), atomically: true, encoding: .utf8)
            program = try standIn("codex", in: folder, script: Self.script)
        }
        mind = CodexMind(eyeline: folder.appending(path: "connector/eyeline"), folder: folder, instructions: "Be brief.",
            memory: Memory(folder: folder.appending(path: "memory")), places: [program])
        // That the plan is not known is no news to most of them.
        mind.onThought = { [sink] in if $0 != .account(nil) { sink.yield($0) } }
        _ = quiet
    }

    isolated deinit {
        mind.stop()
        try? FileManager.default.removeItem(at: folder)
    }

    /// Something slow that Codex wants to be told of, as the connector writes it down, and a connector that says it is ready
    /// once there is a file with that name.
    func wantsToBeTold() throws {
        let connector = folder.appending(path: "connector"), watch = folder.appending(path: "watch")
        for folder in [connector, watch] { try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true) }
        try #"{"app":"Studio","says":"Render complete"}"#.write(to: watch.appending(path: "1.json"), atomically: true, encoding: .utf8)
        _ = try standIn("eyeline", in: connector, script: #"""
            cd "${0%/*}"
            read -r line
            while [ ! -e ready ]; do sleep 0.02; done
            echo '{"jsonrpc":"2.0","id":1,"result":{"content":[{"type":"text","text":"Ready after 9 seconds."}]}}'
            """#)
    }

    func thoughts(until last: Thought) async -> [Thought] {
        let nothing = Thought.failed("Nothing more came.")
        let timer = Task { [sink] in
            try await Task.sleep(for: .seconds(5))
            sink.yield(nothing)
        }
        defer { timer.cancel() }
        var thoughts: [Thought] = []
        for await thought in stream {
            thoughts.append(thought)
            if thought == last || thought == nothing { break }
        }
        return thoughts
    }

    var spent: SpentFiles { SpentFiles(folder: folder.appending(path: "spent")) }

    /// What it has answered Codex.
    var results: [[String: Any]] {
        let lines = (try? String(contentsOf: folder.appending(path: "heard"), encoding: .utf8)) ?? ""
        return lines.split(separator: "\n").compactMap {
            (try? JSONSerialization.jsonObject(with: Data($0.utf8)) as? [String: Any])?["result"] as? [String: Any]
        }
    }

    /// Its answers to what Codex wanted to do: "0 accept".
    var answers: [String] {
        let lines = (try? String(contentsOf: folder.appending(path: "heard"), encoding: .utf8)) ?? ""
        return lines.split(separator: "\n").compactMap { line in
            let message = try? JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any]
            guard let action = (message?["result"] as? [String: Any])?["action"] else { return nil }
            return "\(message?["id"] ?? "") \(action)"
        }
    }

    /// What was sent to codex with this method.
    func heard(_ method: String) -> [[String: Any]] {
        let lines = (try? String(contentsOf: folder.appending(path: "heard"), encoding: .utf8)) ?? ""
        return lines.split(separator: "\n").compactMap { line in
            let message = try? JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any]
            return message?["method"] as? String == method ? message?["params"] as? [String: Any] : nil
        }
    }
}
