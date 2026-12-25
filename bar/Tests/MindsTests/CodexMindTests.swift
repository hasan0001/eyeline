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
        #expect(servers["eyeline"]?["env"] as? [String: String] == ["EYELINE_SEES": "1", "EYELINE_WAITS": codex.folder.path + "/watch"])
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
        (#""type":"mcpToolCall","server":"eyeline","tool":"act","arguments":{"actions":[{"type":"open_app","app":"Safari"}]}"#, "Opening Safari"),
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
        try await Task.sleep(for: .milliseconds(100))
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
        try await Task.sleep(for: .milliseconds(100))
        #expect(codex.heard("turn/interrupt").first?["turnId"] as? String == "A")
    }

    private static func act(_ id: Int, in turn: String) -> String {
        #"{"method":"mcpServer/elicitation/request","id":\#(id),"params":{"threadId":"T","turnId":"\#(turn)","serverName":"eyeline","mode":"form","_meta":{"codex_approval_kind":"mcp_tool_call","tool_name":"act"},"message":"Allow?"}}"#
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
            "> "*) printf '%s\n' "${step#> }" | sed "s/\"id\":ID/\"id\":$id/" ;;
            wait) sleep 0.3 ;;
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
        Briefing.quiet = .milliseconds(50)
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
