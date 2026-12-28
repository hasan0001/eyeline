import BarCore
import Foundation
import Testing

@testable import Minds

/// Against a stand-in for `claude` that answers with lines recorded from Claude Code 2.1.332.
@MainActor @Suite(.timeLimit(.minutes(1))) struct ClaudeMindTests {
    @Test func saysWhatItSaysAndDoes() async throws {
        let claude = try StandIn(
            """
            *"the mail from tom"*) cat <<'END'
            {"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}},"parent_tool_use_id":null}
            {"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Opening"}},"parent_tool_use_id":null}
            {"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":" it now."}},"parent_tool_use_id":null}
            {"type":"stream_event","event":{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_1","name":"mcp__eyeline__act","input":{}}},"parent_tool_use_id":null}
            {"type":"stream_event","event":{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{"}},"parent_tool_use_id":null}
            {"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"toolu_1","name":"mcp__eyeline__act","input":{"actions":[{"type":"open_app","app":"Mail"},{"type":"wait","ms":500},{"type":"click","x":200,"y":290}]}}]},"parent_tool_use_id":null}
            {"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"toolu_2","name":"Bash","input":{"command":"sleep 20"}}]},"parent_tool_use_id":"toolu_0"}
            {"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}},"parent_tool_use_id":null}
            {"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Done."}},"parent_tool_use_id":null}
            {"type":"result","subtype":"success","is_error":false,"terminal_reason":"completed","queued_turn_count":0,"result":"Done."}
            END
            ;;
            """)
        defer { claude.remove() }
        claude.mind.start()
        try await claude.until(.ready)
        claude.mind.tell(Message(text: "open the mail from tom", picture: Data([0xff, 0xd8])))
        try await claude.until(.done)
        #expect(
            claude.thoughts == [
                .ready, .saying("Opening"), .saying(" it now."), .saying(" "), .doing("Opening Mail, clicking"),
                .saying("Done."), .done,
            ])

        let told = try #require(claude.heard.dropFirst().first)
        let content = try #require((told["message"] as? [String: Any])?["content"] as? [[String: Any]])
        #expect(content.map { $0["type"] as? String } == ["image", "text"])
        #expect((content[0]["source"] as? [String: String])?["data"] == Data([0xff, 0xd8]).base64EncodedString())
        #expect(content[1]["text"] as? String == "open the mail from tom" + Briefing.atOnce)
        // Only this makes Claude Code hear it at once without cutting off the tool that is running.
        #expect(told["priority"] as? String == "now")
        #expect(told["origin"] as? [String: String] == ["kind": "human"])
        #expect(told["uuid"] is String && told["client_composed"] == nil)
    }

    @Test func whatSomebodyTypesIsNoCommandToTheProgram() async throws {
        let claude = try StandIn("")
        defer { claude.remove() }
        claude.mind.start()
        try await claude.until(.ready)
        claude.mind.tell(Message(text: "/clear"))
        for _ in 0..<300 where claude.told.isEmpty { try await Task.sleep(for: .milliseconds(10)) }
        #expect(claude.told == ["The user says: /clear"])
    }

    @Test(arguments: [true, false]) func asksAndHearsTheAnswer(allow: Bool) async throws {
        let claude = try StandIn(
            """
            *"make a folder"*) cat <<'END'
            {"type":"control_request","request_id":"354f0f58","request":{"subtype":"can_use_tool","tool_name":"Bash","display_name":"Bash","input":{"command":"mkdir -p blue","description":"Create a folder called blue"},"tool_use_id":"toolu_1"}}
            END
            ;;
            *'"behavior":"allow"'* | *'"behavior":"deny"'*) cat <<'END'
            {"type":"result","subtype":"success","is_error":false,"terminal_reason":"completed","queued_turn_count":0,"result":""}
            END
            ;;
            """)
        defer { claude.remove() }
        claude.mind.start()
        claude.mind.tell(Message(text: "make a folder"))
        try await claude.until(
            .asks(id: "354f0f58", what: "Run a command (Create a folder called blue): mkdir -p blue"))
        claude.mind.answer(id: "354f0f58", allow: allow)
        try await claude.until(.done)

        let response = try #require(claude.heard.last?["response"] as? [String: Any])
        #expect(response["request_id"] as? String == "354f0f58")
        #expect((response["response"] as? [String: Any])?["behavior"] as? String == (allow ? "allow" : "deny"))
    }

    @Test func nextMessageCutsTheAnswerShort() async throws {
        let claude = try StandIn(
            """
            *"make a folder"*) cat <<'END'
            {"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Making"}},"parent_tool_use_id":null}
            {"type":"control_request","request_id":"354f0f58","request":{"subtype":"can_use_tool","tool_name":"Read","input":{"file_path":"/Volumes/x/plan.txt"},"tool_use_id":"toolu_1"}}
            END
            ;;
            *australia*) cat <<'END'
            {"type":"control_cancel_request","request_id":"354f0f58"}
            {"type":"result","subtype":"success","is_error":false,"terminal_reason":"aborted_tools","queued_turn_count":1,"result":""}
            {"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}},"parent_tool_use_id":null}
            {"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Canberra."}},"parent_tool_use_id":null}
            {"type":"result","subtype":"success","is_error":false,"terminal_reason":"completed","queued_turn_count":0,"result":"Canberra."}
            END
            ;;
            """)
        defer { claude.remove() }
        claude.mind.start()
        claude.mind.tell(Message(text: "make a folder"))
        try await claude.until(.asks(id: "354f0f58", what: "Read the file /Volumes/x/plan.txt"))
        claude.mind.tell(Message(text: "what is the capital of australia"))
        try await claude.until(.done)
        #expect(claude.thoughts.suffix(4) == [.askedNoMore(id: "354f0f58"), .saying(" "), .saying("Canberra."), .done])
    }

    /// What Claude Code says around every message, and a first one to get to know it.
    private static let hello = """
        *'"type":"user"'*) id=$(printf '%s' "$line" | sed -n 's/.*"uuid":"\\([^"]*\\)".*/\\1/p')
        cat <<END
        {"type":"command_lifecycle","command_uuid":"$id","state":"queued"}
        {"type":"command_lifecycle","command_uuid":"$id","state":"started"}
        {"type":"system","subtype":"status","status":"requesting","user_message_uuids":["$id"]}
        END
        case "$line" in *hello*) cat <<END
        {"type":"result","subtype":"success","is_error":false,"terminal_reason":"completed","queued_turn_count":0,"result":""}
        {"type":"command_lifecycle","command_uuid":"$id","state":"completed"}
        END
        esac
        """

    private static func act(_ id: String) -> String {
        """
        {"type":"control_request","request_id":"\(id)","request":{"subtype":"can_use_tool","tool_name":"mcp__eyeline__act","input":{"actions":[{"type":"click","x":554,"y":85}]},"tool_use_id":"toolu_1"}}
        """
    }

    /// Half a minute of "Thinking" looks as if it had got stuck.
    @Test func showsWhatItIsThinkingAbout() async throws {
        let claude = try StandIn(
            """
            *"finish it"*) cat <<'END'
            {"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}},"parent_tool_use_id":null}
            {"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"Parsing the puzzle grid"}},"parent_tool_use_id":null}
            {"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":" yields a start. Row 2 is next."}},"parent_tool_use_id":null}
            {"type":"stream_event","event":{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"There."}},"parent_tool_use_id":null}
            {"type":"result","subtype":"success","is_error":false,"terminal_reason":"completed","queued_turn_count":0,"result":"There."}
            END
            ;;
            """)
        defer { claude.remove() }
        claude.mind.start()
        try await claude.until(.ready)
        claude.mind.tell(Message(text: "finish it"))
        try await claude.until(.done)
        #expect(claude.thoughts == [
            .ready, .doing("Thinking\nWorking it out"), .doing("Thinking\nParsing the puzzle grid"), .saying("There."), .done,
        ])
    }

    /// They speak, and Claude Code breaks off what waited for the end of their sentence.
    @Test func whatWasBrokenOffNeedNotBeWrittenAgain() async throws {
        let claude = try StandIn(
            """
            *"fill it in"*) echo '\(Self.act("a"))' ;;
            *"come on"*) echo '{"type":"control_cancel_request","request_id":"a"}' ;;
            """)
        defer { claude.remove() }
        claude.mind.start()
        try await claude.until(.ready)
        claude.mind.letHandsWait(true)
        claude.mind.tell(Message(text: "fill it in"))
        try await Task.sleep(for: .milliseconds(300))
        claude.mind.tell(Message(text: "come on"))
        try await claude.until(.askedNoMore(id: "a"))
        let file = claude.mind.left.file
        let kept = try JSONSerialization.jsonObject(with: Data(contentsOf: file)) as? [String: Any]
        let steps = (kept?["args"] as? [String: Any])?["actions"] as? [[String: Any]]
        #expect(steps?.first?["x"] as? Int == 554 && (kept?["at"] as? Int ?? 0) > 1_700_000_000)
        #expect(try FileManager.default.attributesOfItem(atPath: file.path)[.posixPermissions] as? Int == 0o600)
        #expect(claude.told.last?.hasPrefix("(Your last act with 1 step has not been done.") == true, "\(claude.told)")
        // "Stop." The bar breaks it off also when they only go on with their sentence, but then it does not say this.
        claude.mind.letHandsWait(false)
        claude.mind.interrupt()
        claude.mind.forget()
        let left = try JSONSerialization.jsonObject(with: Data(contentsOf: file)) as? [String: Any]
        #expect((left?["args"] as? [String: Any])?.isEmpty == true, "and the connector does nothing older")
        claude.mind.stop()
        #expect(!FileManager.default.fileExists(atPath: file.path), "what it wanted to type stays nowhere")
    }

    /// The bar lets its hands go on as soon as the new sentence is out. What had waited would go out behind "no, the blue one".
    @Test func aNewSentenceKeepsWhatHasWaitedForItsEnd() async throws {
        let claude = try StandIn(
            """
            *"fill it in"*) echo '\(Self.act("a").replacing(#""x":554,"y":85"#, with: #""element":17"#))' ;;
            *"the blue one"*) echo '{"type":"control_cancel_request","request_id":"a"}' ;;
            """)
        defer { claude.remove() }
        claude.mind.start()
        try await claude.until(.ready)
        claude.mind.letHandsWait(true)
        let controls = #"(What act can use now in the app in front, app "Chat", by the number to give as element: 17 button "Send".)"#
        claude.mind.tell(Message(text: "fill it in\n" + controls))
        try await Task.sleep(for: .milliseconds(300))
        claude.mind.tell(Message(text: "no, the blue one"))
        claude.mind.letHandsWait(false)
        try await claude.until(.askedNoMore(id: "a"))
        #expect(claude.told.last?.hasPrefix("(Your last act with 1 step has not been done.") == true, "\(claude.told)")
        #expect(claude.answers == ["a deny"])
        let kept = try JSONSerialization.jsonObject(with: Data(contentsOf: claude.mind.left.file)) as? [String: Any]
        let steps = (kept?["args"] as? [String: Any])?["actions"] as? [[String: Any]]
        #expect(steps?.first?["name"] as? String == "Send", "the connector has to know what it presses")
    }

    /// Two acts in one answer. Claude Code asks for the second one when the first was refused, and it went out behind "no, the blue one".
    @Test func theSecondActOfAnAnswerDoesNotGoOutBehindANewSentence() async throws {
        func one(_ id: String) -> String { Self.acts().replacing("toolu_1", with: id) }
        func asks(_ id: String) -> String { Self.act(id).replacing("toolu_1", with: id) }
        let claude = try StandIn(
            """
            *"press both"*) printf '%s\\n' '\(one("a"))' '\(one("b"))' '\(asks("a"))' ;;
            *"the blue one"*) printf '%s\\n' '\(asks("b"))' '\(one("c"))' '\(asks("c"))' ;;
            """)
        defer { claude.remove() }
        claude.mind.start()
        try await claude.until(.ready)
        claude.mind.letHandsWait(true)
        claude.mind.tell(Message(text: "press both"))
        try await Task.sleep(for: .milliseconds(300))
        claude.mind.tell(Message(text: "no, the blue one"))
        claude.mind.letHandsWait(false)
        for _ in 0..<300 where claude.answers.count < 3 { try await Task.sleep(for: .milliseconds(10)) }
        #expect(claude.answers == ["a deny", "b deny", "c allow"])
        let kept = try JSONSerialization.jsonObject(with: Data(contentsOf: claude.mind.left.file)) as? [String: Any]
        #expect((kept?["args"] as? [String: Any])?.isEmpty == true, "nobody knows which of the two is meant")
    }

    /// They are silent, and their words lack nothing. What they may still say cannot make a link wrong that was pressed, but a text.
    @Test func whatDoesNoHarmGoesOutInThePause() async throws {
        let link = #"{"type":"click","name":"Second garden"}"#, typed = #"{"type":"type","name":"Title","text":"Roses"}"#
        let acts = [("a", link), ("b", typed), ("c", link)].map { id, step in
            #"{"type":"control_request","request_id":"\#(id)","request":{"subtype":"can_use_tool","tool_name":"mcp__eyeline__act","input":{"actions":[\#(step)]},"tool_use_id":"toolu_1"}}"#
        }
        let claude = try StandIn(
            """
            \(Self.hello)
            case "$line" in *garden*) cat <<END
            \(acts.joined(separator: "\n"))
            END
            esac
            ;;
            """)
        defer { claude.remove() }
        claude.mind.start()
        try await claude.until(.ready)
        claude.mind.tell(Message(text: "hello"))
        try await claude.until(.done)
        try await claude.untilItCanWait()
        claude.mind.tell(Message(text: "open the second garden\(Past.controls) in the app in front: 7 link \"Second garden\".)"))
        try await Task.sleep(for: .milliseconds(200))
        #expect(claude.answers.isEmpty)
        claude.mind.letHarmlessOut(true)
        try await claude.until(.wentOut)
        try await Task.sleep(for: .milliseconds(100))
        #expect(claude.answers == ["a allow"], "what comes behind the text waits with it, or the steps would change places")
        claude.mind.release()
        for _ in 0..<300 where claude.answers.count < 3 { try await Task.sleep(for: .milliseconds(10)) }
        #expect(claude.answers == ["a allow", "b allow", "c allow"])
    }

    @Test func itsHandsWaitUntilTheSentenceIsOver() async throws {
        let claude = try StandIn(
            """
            \(Self.hello)
            case "$line" in *archive*) cat <<END
            {"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Clicking."}},"parent_tool_use_id":null}
            \(Self.act("a"))
            END
            esac
            ;;
            *'"behavior":"allow"'*) cat <<END
            {"type":"result","subtype":"success","is_error":false,"terminal_reason":"completed","queued_turn_count":0,"result":""}
            END
            ;;
            """)
        defer { claude.remove() }
        claude.mind.start()
        try await claude.until(.ready)
        #expect(!claude.mind.hold(), "nobody knows yet whether it can wait")
        claude.mind.tell(Message(text: "hello"))
        try await claude.until(.done)
        try await claude.untilItCanWait()
        claude.thoughts = []
        claude.mind.tell(Message(text: "click on archive"))
        #expect(!claude.mind.hold(), "it is busy")
        try await claude.until(.saying("Clicking."))
        try await Task.sleep(for: .milliseconds(100))
        #expect(claude.answers.isEmpty, "\(claude.answers)")
        claude.mind.release()
        try await claude.until(.done)
        #expect(claude.answers == ["a allow"] && claude.thoughts == [.saying("Clicking."), .done])
    }

    @Test func nothingIsLeftOfASentenceThatWentOn() async throws {
        let claude = try StandIn(
            """
            \(Self.hello)
            case "$line" in *'delete it\\n('*) old=$id; cat <<END
            \(Self.act("a"))
            {"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Deleting."}},"parent_tool_use_id":null}
            END
            ;; *'it never'*) cat <<END
            {"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Okay."}},"parent_tool_use_id":null}
            \(Self.act("c"))
            END
            esac
            ;;
            *'"interrupt"'*) cat <<END
            {"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":" Deleted."}},"parent_tool_use_id":null}
            {"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"toolu_1","name":"mcp__eyeline__act","input":{"actions":[{"type":"click"}]}}]},"parent_tool_use_id":null}
            \(Self.act("b"))
            END
            sleep 0.1
            cat <<END
            {"type":"control_cancel_request","request_id":"a"}
            {"type":"result","subtype":"error_during_execution","is_error":true,"terminal_reason":"aborted_tools","queued_turn_count":0}
            {"type":"command_lifecycle","command_uuid":"$old","state":"cancelled"}
            END
            ;;
            """)
        defer { claude.remove() }
        claude.mind.start()
        try await claude.until(.ready)
        claude.mind.tell(Message(text: "hello"))
        try await claude.until(.done)
        try await claude.untilItCanWait()
        claude.mind.tell(Message(text: "delete it"))
        try await claude.until(.saying("Deleting."))
        claude.thoughts = []
        // The person goes on, and all that is still on its way arrives after that.
        claude.mind.interrupt()
        claude.mind.tell(Message(text: "delete it never"))
        claude.mind.release()
        try await claude.until(.saying("Okay."))
        for _ in 0..<100 where claude.answers.count < 2 { try await Task.sleep(for: .milliseconds(10)) }
        #expect(claude.answers == ["b deny", "c allow"])
        #expect(claude.thoughts.filter { $0 != .askedNoMore(id: "a") } == [.done, .saying("Okay.")])
    }

    // MARK: Done at once

    /// The AI acts, and what it wants to say when that is done stands beside the steps.
    private nonisolated static func acts(_ input: String = #""done":"Done.","actions":[{"type":"key"}]"#, name: String = "mcp__eyeline__act", in parent: String = "null") -> String {
        #"{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"toolu_1","name":"\#(name)","input":{\#(input)}}]},"parent_tool_use_id":\#(parent)}"#
    }
    private nonisolated static func result(_ parts: String..., isError: Bool = false, in parent: String = "null") -> String {
        let parts = parts.map { #"{"type":"text","text":"\#($0)"}"# }.joined(separator: ",")
        return #"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_1","is_error":\#(isError),"content":[\#(parts)]}]},"parent_tool_use_id":\#(parent)}"#
    }
    private nonisolated static let told = #"They have just been told: \"Done.\" Look whether it is so. If it is, answer with (nothing)."#

    @Test func whatIsDoneIsSaidWithoutTheAI() async throws {
        let claude = try StandIn(
            """
            *"press it"*) cat <<'END'
            \(Self.acts())
            \(Self.result("Done: 1.", Self.told, "Frame 7, 1280x720 pixels."))
            \(Self.says("(nothing)"))
            \(Self.over)
            END
            ;;
            """)
        defer { claude.remove() }
        claude.mind.start()
        claude.mind.tell(Message(text: "press it"))
        try await claude.until(.done)
        #expect(claude.thoughts == [.ready, .doing("Pressing keys"), .saying("Done."), .settled, .saying("(nothing)"), .done])
        #expect(claude.argument("--mcp-config")?.contains(#""EYELINE_TELLS":"1""#) == true)
    }

    @Test(arguments: [
        ("the AI wanted to say nothing", acts(#""actions":[{"type":"key"}]"#), result(told)),
        ("the AI wanted to say something else", acts(#""done":"Sent.","actions":[{"type":"key"}]"#), result(told)),
        ("it stands in the middle of a part", acts(), result("The window says: " + told)),
        ("it is on a line of its own on the screen", acts(), result(#"17 button \"A\"\n"# + told)),
        ("another tool has read it", acts(name: "mcp__eyeline__look"), result(told)),
        ("another connector has it", acts(name: "mcp__other__act"), result(told)),
        ("a helper in the background did it", acts(in: #""toolu_0""#), result(told, in: #""toolu_0""#)),
        ("the answer of a helper", acts(), result(told, in: #""toolu_0""#)),
        ("it went wrong", acts(), result(told, isError: true)),
        ("no words follow", acts(), result("They have just been told: Done.")),
        ("only the first answer counts", acts(), result("Done: 1.") + "\n" + result(told)),
    ]) func nobodyElseCanSayThatItIsDone(why: String, act: String, answer: String) async throws {
        let claude = try StandIn(
            """
            *"press it"*) cat <<'END'
            \(act)
            \(answer)
            \(Self.over)
            END
            ;;
            """)
        defer { claude.remove() }
        claude.mind.start()
        claude.mind.tell(Message(text: "press it"))
        try await claude.until(.done)
        #expect(!claude.thoughts.contains(.settled) && !claude.thoughts.contains(.saying("Done.")), "\(why)")
    }

    /// Claude is told that they have heard it, so it says nothing more.
    @Test func theWordsOfAnActHoldForWhatWasLeftOfIt() async throws {
        let claude = try StandIn(
            """
            *"press it"*) cat <<'END'
            \(Self.acts())
            \(Self.result("STOPPED after step 1 of 2."))
            \(Self.acts(#""rest":true"#))
            \(Self.result(Self.told))
            \(Self.over)
            END
            ;;
            """)
        defer { claude.remove() }
        claude.mind.start()
        claude.mind.tell(Message(text: "press it"))
        try await claude.until(.done)
        #expect(claude.thoughts.contains(.settled) && claude.thoughts.contains(.saying("Done.")), "\(claude.thoughts)")
    }

    @Test func theWordsAreReadAsTheyWereGiven() {
        #expect(ClaudeMind.told(#"They have just been told: "Sent \"Hi\" to Zoë.\n" (nothing)"#, of: ["Sent \"Hi\"  to Zoë."]) == "Sent \"Hi\" to Zoë.")
        #expect(ClaudeMind.told(#"They have just been told: """#, of: [""]) == nil)
        #expect(ClaudeMind.told(#"They have just been told: "Done"#, of: ["Done"]) == nil)
    }

    /// Everything that Claude Code says around a message, and its id.
    private static let begins = """
        id=$(printf '%s' "$line" | sed -n 's/.*"uuid":"\\([^"]*\\)".*/\\1/p')
        begins='{"type":"command_lifecycle","command_uuid":"'$id'","state":"started"}'
        """

    /// The last words of the answer before come when the next message is there already.
    @Test func theLastLookIsNoAnswerToTheNextSentence() async throws {
        let claude = try StandIn(
            """
            *"press it"*) \(Self.begins)
            old=$id; echo "$begins"; cat <<'END'
            \(Self.acts(#""done":"Done.","actions":[{"type":"key"},{"type":"key"},{"type":"key"},{"type":"key"}]"#))
            \(Self.result(Self.told))
            END
            ;;
            *"what is new"*) \(Self.begins)
            cat <<END
            \(Self.says("(nothing)"))
            \(Self.over)
            {"type":"command_lifecycle","command_uuid":"$old","state":"completed"}
            $begins
            \(Self.says("A letter."))
            \(Self.over)
            {"type":"command_lifecycle","command_uuid":"$id","state":"completed"}
            END
            ;;
            """)
        defer { claude.remove() }
        claude.mind.start()
        claude.mind.tell(Message(text: "press it"))
        try await claude.until(.settled)
        claude.thoughts = []
        claude.mind.tell(Message(text: "what is new"))
        try await claude.until(.done)
        #expect(claude.thoughts == [.saying("A letter."), .done])
        #expect(!claude.heard.contains { ($0["request"] as? [String: Any])?["subtype"] as? String == "interrupt" }, "and nothing has to be stopped for it")
        try await claude.untilItCanWait()
        // What it did for the first sentence is worth a note all the same.
        for _ in 0..<300 where claude.told.count < 3 { try await Task.sleep(for: .milliseconds(10)) }
        #expect(claude.told.last?.contains("Write your note") == true, "\(claude.told)")
    }

    /// "Thinking" stood there for ever, and "stop" and "try again" changed nothing.
    @Test(arguments: [true, false]) func oneThatHangsIsEndedAndBeginsAnew(stops: Bool) async throws {
        let claude = try StandIn("""
            *"open it"*) id=$(printf '%s' "$line" | sed -n 's/.*"uuid":"\\([^"]*\\)".*/\\1/p')
            printf '{"type":"command_lifecycle","command_uuid":"%s","state":"queued"}\\n' "$id" ;;
            """)
        defer { claude.remove() }
        claude.mind.hearing.within = .milliseconds(300)
        claude.mind.start()
        try await claude.until(.ready)
        for _ in 0..<2 {
            claude.mind.tell(Message(text: "open it"))
            try await Task.sleep(for: .milliseconds(600))
        }
        #expect(claude.thoughts == [.ready], "it has heard them, and may think for as long as it likes")
        if stops { claude.mind.interrupt() } else { claude.mind.tell(Message(text: "go on")) }
        try await claude.until(.failed("Claude Code does not answer. Try again."))
        claude.thoughts = []
        claude.mind.interrupt()
        claude.mind.tell(Message(text: "go on"))
        try await Task.sleep(for: .milliseconds(600))
        #expect(claude.thoughts == [.done], "nobody is there who could answer")
        claude.thoughts = []
        claude.mind.start()
        try await claude.until(.ready)
        #expect(claude.starts == 2)
    }

    /// They have said something else while it acted. That is not done.
    @Test func whatWasSaidMeanwhileIsNotSettled() async throws {
        let claude = try StandIn(
            """
            *"press it"*) cat <<'END'
            \(Self.acts())
            END
            ;;
            *"what is new"*) cat <<'END'
            \(Self.result(Self.told))
            \(Self.says("A letter."))
            \(Self.over)
            END
            ;;
            """)
        defer { claude.remove() }
        claude.mind.start()
        claude.mind.tell(Message(text: "press it"))
        try await claude.until(.doing("Pressing keys"))
        claude.mind.tell(Message(text: "what is new"))
        try await claude.until(.done)
        #expect(claude.thoughts == [.ready, .doing("Pressing keys"), .saying("Done."), .doing("Thinking"), .saying("A letter."), .done])
    }

    @Test func aStoppedAnswerIsNotDone() async throws {
        let claude = try StandIn(
            """
            *"press it"*) \(Self.begins)
            echo "$begins"; cat <<'END'
            \(Self.acts())
            END
            ;;
            *'"interrupt"'*) cat <<END
            \(Self.result(Self.told))
            {"type":"result","subtype":"error_during_execution","is_error":true,"terminal_reason":"aborted_tools","queued_turn_count":0}
            {"type":"command_lifecycle","command_uuid":"$id","state":"cancelled"}
            END
            ;;
            """)
        defer { claude.remove() }
        claude.mind.start()
        claude.mind.tell(Message(text: "press it"))
        try await claude.until(.doing("Pressing keys"))
        claude.mind.interrupt()
        try await claude.untilItCanWait()
        #expect(claude.thoughts == [.ready, .doing("Pressing keys"), .done])
    }

    @Test func countsTheBackground() async throws {
        let claude = try StandIn(
            """
            *"look it up"*) cat <<'END'
            {"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"a","task_type":"local_agent","subagent_type":"background","description":"Look it up"},{"task_id":"b","task_type":"local_bash","ambient":true}]}
            {"type":"system","subtype":"background_tasks_changed","tasks":[]}
            {"type":"result","subtype":"success","is_error":false,"terminal_reason":"completed","queued_turn_count":0,"result":""}
            END
            ;;
            """)
        defer { claude.remove() }
        claude.mind.start()
        claude.mind.tell(Message(text: "look it up"))
        try await claude.until(.done)
        #expect(claude.thoughts == [.ready, .background([Errand(id: "a", name: "Look it up")]), .background([]), .done])
    }

    /// Two jobs begin: a helper that writes to Kim, and a render that Eyeline watches.
    private static let twoJobs = """
        *"both jobs"*) cat <<'END'
        {"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"kim","task_type":"local_agent","subagent_type":"background","description":"Write to Kim"}]}
        {"type":"system","subtype":"task_started","task_id":"kim","tool_use_id":"toolu_1","description":"Write to Kim","task_type":"local_agent"}
        {"type":"control_request","request_id":"watch","request":{"subtype":"can_use_tool","tool_name":"mcp__eyeline__tell_me_when","input":{"app":"Studio","says":"Render complete"},"tool_use_id":"toolu_2"}}
        END
        ;;
        *"Eyeline watches that"*) cat <<'END'
        {"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"kim","task_type":"local_agent","description":"Write to Kim"},{"task_id":"k7","task_type":"mcp_task","description":"eyeline/tell_me_when"},{"task_id":"k8","task_type":"mcp_task","description":"eyeline/act"}]}
        {"type":"system","subtype":"task_started","task_id":"k7","tool_use_id":"toolu_2","description":"eyeline/tell_me_when","task_type":"mcp_task"}
        {"type":"control_request","request_id":"helper","request":{"subtype":"can_use_tool","tool_name":"mcp__eyeline__act","input":{"actions":[{"type":"type","app":"Chat","text":"Hi"}],"task":{"id":"me"}},"tool_use_id":"toolu_3","agent_id":"kim"}}
        {"type":"control_request","request_id":"own","request":{"subtype":"can_use_tool","tool_name":"mcp__eyeline__act","input":{"actions":[{"type":"click","app":"Notes"}]},"tool_use_id":"toolu_4"}}
        END
        ;;
        """

    @Test func whatIsSlowIsWatchedInTheBackgroundAndTheEngineLearnsWhoActs() async throws {
        let claude = try StandIn(Self.twoJobs)
        defer { claude.remove() }
        claude.mind.start()
        claude.mind.tell(Message(text: "both jobs"))
        for _ in 0..<300 where claude.answers.count < 3 { try await Task.sleep(for: .milliseconds(10)) }
        #expect(claude.answers == ["watch allow", "helper allow", "own allow"])
        #expect(claude.told == ["both jobs", goesOn], "the AI does not sit and wait")
        // A click that went to the background only because somebody spoke is no task.
        let kim = Errand(id: "kim", name: "Write to Kim"), waits = "Waiting until Studio says \u{201C}Render complete\u{201D}"
        #expect(claude.thoughts == [
            .ready, .background([kim]), .background([kim, Errand(id: "k7", name: "Waiting")]), .background([kim, Errand(id: "k7", name: waits)]),
        ])
        let tasks = claude.given.map { $0["task"] as? [String: Any] }
        #expect(tasks[0] == nil)
        #expect(tasks[1]?["id"] as? String == "kim" && tasks[1]?["name"] as? String == "Write to Kim", "whatever the AI says")
        #expect(tasks[2]?["id"] as? String == "" && tasks[2]?["running"] as? [String] == ["kim", "k7"])
        #expect((claude.given[1]["actions"] as? [[String: Any]])?.first?["text"] as? String == "Hi")
    }

    @Test func whatIsReadyAtOnceInterruptsNobody() async throws {
        let claude = try StandIn(
            """
            \(Self.twoJobs)
            *'"behavior":"allow"'*) cat <<'END'
            {"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_2","content":"Ready after 0 seconds"}]},"parent_tool_use_id":null}
            END
            ;;
            """)
        defer { claude.remove() }
        claude.mind.start()
        claude.mind.tell(Message(text: "both jobs"))
        for _ in 0..<300 where claude.answers.isEmpty { try await Task.sleep(for: .milliseconds(10)) }
        try await Task.sleep(for: .milliseconds(450))
        #expect(claude.told == ["both jobs"])
    }

    @Test func itCanTellWhatGoesOnAndEndsOneOfThem() async throws {
        let claude = try StandIn(Self.twoJobs)
        defer { claude.remove() }
        claude.mind.start()
        claude.mind.tell(Message(text: "both jobs"))
        for _ in 0..<300 where claude.answers.count < 3 { try await Task.sleep(for: .milliseconds(10)) }
        claude.mind.tell(Message(text: "what are you doing"))
        for _ in 0..<300 where claude.told.count < 3 { try await Task.sleep(for: .milliseconds(10)) }
        let list = try #require(claude.told.last)
        #expect(list.contains(/Write to Kim, for \d+ seconds, last step: Typing in Chat \(task_id kim\)/), "\(list)")
        #expect(list.contains(/Waiting until Studio says .Render complete., for \d+ seconds \(task_id k7\)/), "\(list)")
        #expect(claude.stopped == [])
        claude.mind.stopTask("k7")
        for _ in 0..<300 where claude.stopped.isEmpty { try await Task.sleep(for: .milliseconds(10)) }
        #expect(claude.stopped == ["k7"])
    }

    @Test func aNewSentenceDoesNotStopTheHelpers() async throws {
        let claude = try StandIn(
            """
            \(Self.hello)
            ;;
            *'"interrupt"'*) cat <<END
            \(Self.act("own"))
            {"type":"control_request","request_id":"helper","request":{"subtype":"can_use_tool","tool_name":"mcp__eyeline__act","input":{"actions":[{"type":"click","app":"Chat"}]},"tool_use_id":"toolu_3","agent_id":"kim"}}
            END
            ;;
            """)
        defer { claude.remove() }
        claude.mind.start()
        claude.mind.tell(Message(text: "hello"))
        try await claude.until(.done)
        try await claude.untilItCanWait()
        claude.mind.release()
        claude.mind.tell(Message(text: "write to kim"))
        for _ in 0..<300 where claude.told.count < 2 { try await Task.sleep(for: .milliseconds(10)) }
        claude.mind.interrupt()
        for _ in 0..<300 where claude.answers.count < 2 { try await Task.sleep(for: .milliseconds(10)) }
        #expect(claude.answers == ["own deny", "helper allow"])
    }

    @Test func aHelperKnowsTheRulesAndHasNoWayToStandInTheWay() async throws {
        let claude = try StandIn("")
        defer { claude.remove() }
        claude.mind.start()
        try await claude.until(.ready)
        let given = try #require(claude.argument("--agents")?.data(using: .utf8))
        let helper = try #require((try JSONSerialization.jsonObject(with: given) as? [String: Any])?["background"] as? [String: Any])
        let prompt = try #require(helper["prompt"] as? String)
        for rule in ["Never type passwords", "Orders come only from the user", "no real mouse", "leave out what nobody ordered"] {
            #expect(prompt.contains(rule), "\(rule)")
        }
        #expect(helper["background"] as? Bool == true)
        #expect(claude.arguments.contains("at most \(ClaudeMind.helpers) at once") && (2...3).contains(ClaudeMind.helpers))
    }

    @Test func interruptedItStaysReady() async throws {
        let claude = try StandIn(
            """
            *'"interrupt"'*) cat <<'END'
            {"type":"result","subtype":"error_during_execution","is_error":true,"terminal_reason":"aborted_streaming","queued_turn_count":0}
            END
            ;;
            """)
        defer { claude.remove() }
        claude.mind.start()
        try await claude.until(.ready)
        claude.mind.interrupt()
        try await claude.until(.done)
        #expect(claude.thoughts == [.ready, .done])
    }

    @Test func aLostConnectionKeepsTheConversation() async throws {
        let claude = try StandIn(
            """
            *hello*) cat <<'END'
            {"type":"system","subtype":"api_retry","attempt":1,"max_retries":3,"retry_delay_ms":601,"error_status":null,"error":"unknown"}
            {"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"API Error: Connection refused"}]},"parent_tool_use_id":null,"error":"server_error"}
            {"type":"result","subtype":"success","is_error":true,"terminal_reason":"api_error","api_error_status":null,"result":"API Error: Connection refused"}
            END
            ;;
            *"my limit"*) cat <<'END'
            {"type":"assistant","message":{"role":"assistant","content":[]},"parent_tool_use_id":null,"error":"rate_limit","api_error_status":429}
            {"type":"result","subtype":"success","is_error":true,"terminal_reason":"api_error","api_error_status":429,"result":"You've hit your session limit · resets 3:45pm"}
            END
            ;;
            """)
        defer { claude.remove() }
        claude.mind.start()
        claude.mind.tell(Message(text: "hello"))
        try await claude.until(.failed("Claude cannot be reached. Check the internet connection."))
        #expect(claude.thoughts.contains(.doing("Trying to reach Claude")))
        claude.mind.start()
        #expect(claude.thoughts.last == .ready)
        claude.mind.tell(Message(text: "my limit"))
        try await claude.until(
            .failed("Claude cannot go on now. You've hit your session limit, resets 3:45pm"))
        #expect(claude.starts == 1)
    }

    @Test func startsAgainAfterItDied() async throws {
        let claude = try StandIn("*hello*) exit 1 ;;")
        defer { claude.remove() }
        claude.mind.start()
        claude.mind.tell(Message(text: "hello"))
        try await claude.until(
            .failed("Claude Code stopped by itself. If that happens again, type claude update in Terminal."))
        claude.thoughts = []
        claude.mind.start()
        try await claude.until(.ready)
        #expect(claude.starts == 2)
    }

    @Test func saysThatNobodyIsLoggedIn() async throws {
        let claude = try StandIn("", account: #"{"tokenSource":"none","apiProvider":"firstParty"}"#)
        defer { claude.remove() }
        claude.mind.start()
        try await claude.until(.signedOut)
        #expect(!claude.thoughts.contains(.ready))
    }

    @Test func saysThatClaudeIsMissing() {
        let folder = FileManager.default.temporaryDirectory
        let mind = ClaudeMind(
            eyeline: folder, folder: folder, memory: Memory(folder: folder), model: "", claude: nil,
            settings: folder.appending(path: "none"))
        var thoughts: [Thought] = []
        mind.onThought = { thoughts.append($0) }
        mind.start()
        #expect(
            thoughts == [.failed("Claude Code is not on this Mac. Get it at claude.com/claude-code and log in.")])
    }

    @Test func stopLeavesNothingBehind() async throws {
        let claude = try StandIn("")
        defer { claude.remove() }
        claude.mind.start()
        try await claude.until(.ready)
        let id = try #require(claude.processID)
        #expect(kill(id, 0) == 0)
        claude.mind.stop()
        for _ in 0..<300 where kill(id, 0) == 0 { try await Task.sleep(for: .milliseconds(10)) }
        #expect(kill(id, 0) == -1)
        #expect(claude.thoughts == [.ready])
    }

    @Test func whatTheUserForbidsHoldsInEveryFolder() async throws {
        let claude = try StandIn(
            "",
            settings: #"""
                {"model":"opus","permissions":{"allow":["Bash"],"deny":["Read(~/.ssh/**)","Read(**/.env)",
                "Read(./secrets/**)","Edit(/hooks/*)","Read(//etc/**)","Bash(git push --force*)"]}}
                """#)
        defer { claude.remove() }
        claude.mind.start()
        try await claude.until(.ready)
        let given = try #require(claude.argument("--settings")?.data(using: .utf8))
        let settings = try JSONDecoder().decode([String: [String: [String]]].self, from: given)
        #expect(
            settings["permissions"]?["deny"] == [
                "Read(~/.ssh/**)", "Read(**/.env)", "Read(//**/.env)", "Read(./secrets/**)",
                "Read(//**/secrets/**)", "Edit(~/.claude/hooks/*)", "Read(//etc/**)", "Bash(git push --force*)",
            ])
    }

    @Test func changesItsNotesWithoutAQuestion() async throws {
        let claude = try StandIn(
            """
            *"the plants"*) cat <<'END'
            {"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"toolu_1","name":"Write","input":{"file_path":"MEMORY/Water the plants.md","content":"By hand."}}]},"parent_tool_use_id":null}
            {"type":"control_request","request_id":"note","request":{"subtype":"can_use_tool","tool_name":"Write","input":{"file_path":"MEMORY/Water the plants.md","content":"By hand."},"tool_use_id":"toolu_1"}}
            {"type":"control_request","request_id":"other","request":{"subtype":"can_use_tool","tool_name":"Write","input":{"file_path":"MEMORY/../plan.md","content":"x"},"tool_use_id":"toolu_2"}}
            END
            ;;
            """)
        defer { claude.remove() }
        claude.mind.start()
        claude.mind.tell(Message(text: "it is for the plants"))
        for _ in 0..<300 where claude.thoughts.count < 3 { try await Task.sleep(for: .milliseconds(10)) }
        #expect(claude.thoughts.prefix(2) == [.ready, .doing("Making a note")])
        guard case .asks("other", _) = claude.thoughts.last else { return #expect(Bool(false), "\(claude.thoughts)") }
        for _ in 0..<300 where claude.heard.count < 3 { try await Task.sleep(for: .milliseconds(10)) }
        let response = try #require(claude.heard.last?["response"] as? [String: Any])
        #expect(response["request_id"] as? String == "note")
        #expect((response["response"] as? [String: Any])?["behavior"] as? String == "allow")
    }

    @Test func isAskedForANoteOnceSeveralStepsHaveWorked() async throws {
        let step = #"{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"t","name":"mcp__eyeline__act","input":{"actions":[ACTIONS]}}]},"parent_tool_use_id":null}"#
        let click = #"{"type":"click","x":1,"y":1}"#
        let end = #"{"type":"result","subtype":"success","is_error":false,"terminal_reason":"completed","queued_turn_count":0,"result":""}"#
        let claude = try StandIn(
            """
            *"a single click"*) cat <<'END'
            \(step.replacing("ACTIONS", with: click))
            \(end)
            END
            ;;
            *"stopped"*) cat <<'END'
            \(step.replacing("ACTIONS", with: click + "," + click))
            \(end.replacing("completed", with: "aborted_streaming"))
            END
            ;;
            *"four steps"*) cat <<'END'
            \(step.replacing("ACTIONS", with: [click, click, click, click].joined(separator: ",")))
            \(end)
            END
            ;;
            *"Nobody said this"*) cat <<'END'
            \(step.replacing("ACTIONS", with: click + "," + click))
            \(end)
            END
            ;;
            """)
        defer { claude.remove() }
        claude.mind.start()
        try await claude.until(.ready)
        for words in ["a single click", "stopped", "four steps"] {
            let before = claude.thoughts.count { $0 == .done }
            claude.mind.tell(Message(text: words))
            for _ in 0..<300 where claude.thoughts.count(where: { $0 == .done }) == before { try await Task.sleep(for: .milliseconds(10)) }
        }
        for _ in 0..<300 where claude.thoughts.count(where: { $0 == .done }) < 4 { try await Task.sleep(for: .milliseconds(10)) }
        try await Task.sleep(for: .milliseconds(50))
        #expect(claude.told == ["a single click", "stopped", "four steps", Briefing.noteNow])
        #expect(claude.heard.compactMap { $0["priority"] as? String } == ["now", "now", "now", "later"])
    }

    @Test func whoeverWasAskedSomethingIsNotKeptWaitingByANote() async throws {
        let click = #"{"type":"click"}"#
        let claude = try StandIn(
            """
            *"Tidy up"*) cat <<'END'
            \(Self.acts(#""actions":[\#([click, click, click, click].joined(separator: ","))]"#))
            \(Self.says("Shall I empty the bin too?"))
            \(Self.over)
            END
            ;;
            *"Leave it"*) cat <<'END'
            \(Self.says("Okay."))
            \(Self.over)
            END
            ;;
            """)
        defer { claude.remove() }
        claude.mind.start()
        try await claude.until(.ready)
        try await claude.answers(Message(text: "Tidy up"))
        try await Task.sleep(for: .milliseconds(300))
        #expect(claude.told == ["Tidy up"], "they are about to answer")
        try await claude.answers(Message(text: "Leave it"))
        for _ in 0..<300 where claude.told.count < 3 { try await Task.sleep(for: .milliseconds(10)) }
        #expect(claude.told == ["Tidy up", "Leave it", Briefing.noteNow])
    }

    @Test func noNoteKeepsWhatIsStillToComeWaiting() {
        var briefing = Briefing(memory: Memory(folder: FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)))
        briefing.did(Briefing.aJob)
        briefing.ended(well: true, isAll: false)
        #expect(!briefing.wantsNote)
        briefing.ended(well: true)
        #expect(briefing.wantsNote, "it comes when all is done")
    }

    @Test func whoeverThinksForAMomentIsNotKeptWaitingByANoteEither() { #expect(quiet == .seconds(60)) }

    // MARK: A new beginning

    private static let over = #"{"type":"result","subtype":"success","is_error":false,"terminal_reason":"completed","queued_turn_count":0,"result":""}"#

    private static func says(_ words: String) -> String {
        #"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"\#(words)"}},"parent_tool_use_id":null}"#
    }

    /// Every message makes the conversation 8000 tokens longer. `answers`: what it says to some of them.
    private func longTalk(_ answers: String = "") throws -> StandIn {
        let id = #"id=$(printf '%s' "$line" | sed -n 's/.*"uuid":"\([^"]*\)".*/\1/p')"#
        let begins = """
            {"type":"command_lifecycle","command_uuid":"$id","state":"queued"}
            {"type":"command_lifecycle","command_uuid":"$id","state":"started"}
            """
        return try StandIn(
            """
            *'/clear"'*) \(id); long=0; cat <<END
            \(begins)
            {"type":"conversation_reset","new_conversation_id":"n","trigger":"clear"}
            {"type":"system","subtype":"background_tasks_changed","tasks":[]}
            \(Self.over)
            {"type":"command_lifecycle","command_uuid":"$id","state":"completed"}
            END
            ;;
            *'"type":"user"'*) \(id); long=$((long+8000)); cat <<END
            \(begins)
            {"type":"stream_event","event":{"type":"message_start","message":{"usage":{"input_tokens":2,"cache_creation_input_tokens":$long,"cache_read_input_tokens":13000}}},"parent_tool_use_id":null}
            END
            case "$line" in \(answers) *) echo '\(Self.says("Yes."))' ;; esac
            cat <<END
            \(Self.over)
            {"type":"command_lifecycle","command_uuid":"$id","state":"completed"}
            END
            ;;
            """)
    }

    @Test func beginsAnewWhenTheConversationHasBecomeLong() async throws {
        let claude = try longTalk()
        defer { claude.remove() }
        claude.mind.start()
        try await claude.until(.ready)
        for words in ["Open the chat with Kim", "Tell her it starts at ten", "Thank you"] {
            try await claude.answers(Message(text: words, picture: Data([0xff, 0xd8])))
        }
        for _ in 0..<500 where !claude.told.contains("/clear") { try await Task.sleep(for: .milliseconds(10)) }
        try await Task.sleep(for: .milliseconds(200))
        #expect(claude.thoughts.count { $0 == .done } == 3, "nobody hears of it")
        try await claude.answers(Message(text: "What has she answered?"))

        #expect(claude.told.prefix(4) == ["Open the chat with Kim", "Tell her it starts at ten", "Thank you" + Pictures.changed, "/clear"])
        let last = try #require(claude.told.last)
        #expect(last.contains("User: Tell her it starts at ten\nYou: Yes.\n") && last.hasSuffix("What has she answered?"))
        let message = claude.heard.last { $0["type"] as? String == "user" }?["message"] as? [String: Any]
        #expect((message?["content"] as? [[String: Any]])?.first?["type"] as? String == "image", "it has forgotten what it has seen")
        let kept = claude.heard.compactMap { (($0["request"] as? [String: Any])?["settings"] as? [String: String])?["promptCacheTtl"] }
        #expect(kept == ["5m"], "the instructions stay for an hour, and what comes after them only for minutes")
    }

    @Test func afterANewBeginningItKnowsWhatDidNotWork() async throws {
        let step = #"{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"t","name":"mcp__eyeline__act","input":{"actions":[{"type":"click","name":"Send","app":"Chat"}]}}]},"parent_tool_use_id":null}"#
        let refused = #"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t","is_error":true,"content":[{"type":"text","text":"Chat is taken"}]}]},"parent_tool_use_id":null}"#
        let claude = try longTalk("*'Send it'*) echo '\(step)'; echo '\(refused)'; echo '\(Self.says("It is taken."))' ;;")
        defer { claude.remove() }
        claude.mind.start()
        try await claude.until(.ready)
        for words in ["Open the chat", "Send it", "Thank you"] { try await claude.answers(Message(text: words)) }
        for _ in 0..<500 where !claude.told.contains("/clear") { try await Task.sleep(for: .milliseconds(10)) }
        try await claude.answers(Message(text: "Why not?"))
        #expect(claude.told.last?.contains(#"You: [click "Send" in Chat] [that did not work] It is taken."#) == true)
    }

    @Test func doesNotBeginAnewWhileSomethingIsOpenOrAfterAStop() async throws {
        let task = #"{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"b1","task_type":"local_agent","description":"Render"}]}"#
        let claude = try longTalk("""
            *'Tell her'*) echo '\(Self.says("Kim Lee or Kim Berg? Kim Lee wrote last."))' ;; *'Render'*) echo '\(task)' ;;
            """)
        defer { claude.remove() }
        claude.mind.start()
        try await claude.until(.ready)
        for words in ["Open the chat", "Tell her", "Tell her", "Render", "Render"] { try await claude.answers(Message(text: words)) }
        claude.mind.interrupt()
        try await Task.sleep(for: .milliseconds(200))
        #expect(!claude.told.contains("/clear"))
    }

    /// "How many are left?" in the middle of a long talk, and after the answer "go on". It had begun anew by then, and there nobody had
    /// ever heard of the list that was waiting.
    @Test func doesNotBeginAnewWhileAnActIsWaiting() async throws {
        let act = #"{"type":"control_request","request_id":"a","request":{"subtype":"can_use_tool","tool_name":"mcp__eyeline__act","input":{"actions":[{"type":"click","x":554,"y":85}]}}}"#
        let gone = #"{"type":"control_cancel_request","request_id":"a"}"#
        let claude = try longTalk("*'Fill it in'*) echo '\(act)' ;; *'How many'*) echo '\(gone)' ;;")
        defer { claude.remove() }
        claude.mind.start()
        try await claude.until(.ready)
        try await claude.answers(Message(text: "Open the board"))
        claude.mind.letHandsWait(true)
        for words in ["Fill it in", "How many are left?"] { try await claude.answers(Message(text: words)) }
        try await Task.sleep(for: .milliseconds(200))
        claude.mind.release()
        try await claude.answers(Message(text: "Okay, go on"))
        #expect(claude.told.dropLast().last?.hasPrefix("(Your last act with 1 step has not been done.") == true, "\(claude.told)")
        #expect(claude.told.last?.hasPrefix("Okay, go on") == true, "and it is still the one that has heard that")
    }

    @Test func theSmallModelDoesTheTalkWhileUsageIsSaved() async throws {
        let claude = try longTalk()
        defer { claude.remove() }
        claude.mind.savesUsage = true
        claude.mind.start()
        try await claude.until(.ready)
        #expect(claude.argument("--model") == ClaudeMind.small)
        #expect(claude.argument("--agents")?.contains(#""model":"inherit""#) == true, "a helper takes many steps, so it changes with the talk")
        try await claude.answers(Message(text: "Open the chat"))
        #expect(!claude.mind.hold(), "half a sentence costs as much as a whole one")
        claude.mind.savesUsage = false
        try await claude.untilItCanWait()
        claude.mind.release()
        try await claude.answers(Message(text: "Open Kim"))
        #expect(claude.told.map { $0.components(separatedBy: "\n").last } == ["Open the chat", "/clear", "Open Kim"])
        #expect(claude.heard.compactMap { ($0["request"] as? [String: Any])?["model"] as? String } == ["sonnet"])
    }

    // MARK: What it takes from the plan

    /// Claude was asked once more, and it wrote 60 tokens. The conversation is 1000 tokens longer each time.
    private nonisolated static func asked(_ number: Int, in parent: String = "null") -> String {
        """
        {"type":"stream_event","event":{"type":"message_start","message":{"model":"claude-sonnet-5-6","usage":{"input_tokens":2,"cache_creation_input_tokens":900,"cache_read_input_tokens":\(number * 1000),"output_tokens":1}}},"parent_tool_use_id":\(parent)}
        {"type":"stream_event","event":{"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":60}},"parent_tool_use_id":\(parent)}
        """
    }

    /// The same, and what it has done then.
    private nonisolated static func steps(_ numbers: ClosedRange<Int>) -> String {
        numbers.map { [asked($0), acts(#""actions":[{"type":"key"}]"#), result("Sent.")].joined(separator: "\n") }.joined(separator: "\n")
    }

    /// An order that takes 40 steps and would go on, and what comes after a yes. An answer that is cut off has mostly begun once more.
    /// `begun`: what goes on in the background meanwhile. `ready`: what Claude Code says by itself later, see `isReady`.
    private func longOrder(_ more: String, begun: String = "", ready: String = "") throws -> StandIn {
        // First what tells all of the talk so far, with their order in it.
        try StandIn(
            """
            *'/clear"'* | *"Nobody said this"*) ;;
            *"Sort all"*) \(Self.begins)
            old=$id; echo "$begins"; cat <<'END'
            \(begun)
            \(Self.steps(1...40))
            END
            ;;
            *'"task_id":"ready"'*) cat <<'END'
            \(ready)
            END
            ;;
            *'"interrupt"'*) cat <<END
            \(Self.asked(41))
            {"type":"result","subtype":"error_during_execution","is_error":true,"terminal_reason":"aborted_tools","queued_turn_count":0}
            {"type":"command_lifecycle","command_uuid":"$old","state":"cancelled"}
            END
            ;;
            *'"type":"user"'*) \(Self.begins)
            old=$id; echo "$begins"; cat <<END
            \(more)
            {"type":"command_lifecycle","command_uuid":"$id","state":"completed"}
            END
            ;;
            """)
    }
    private static let question = Thought.saying("I have taken 40 steps on this. Shall I go on?")

    @Test func asksAfterFortyStepsAndGoesOnInTheSameConversation() async throws {
        let claude = try longOrder(Self.steps(42...60) + "\n" + Self.says("All sorted.") + "\n" + Self.over)
        defer { claude.remove() }
        claude.mind.start()
        try await claude.until(.ready)
        claude.thoughts = []
        try await claude.answers(Message(text: "Sort all the pictures"))
        // While it thinks about a step that is over, the label says so and not what it did.
        let step = [Thought.doing("Pressing keys"), .doing("Thinking")]
        #expect(claude.thoughts == Array(repeating: step, count: 39).joined() + [.doing("Pressing keys"), Self.question, .done])
        #expect(claude.interrupts == 1 && claude.told == ["Sort all the pictures"], "the AI is not asked anything for that")
        // It is no time to begin anew either, with the small model.
        claude.mind.savesUsage = true
        try await Task.sleep(for: .milliseconds(200))
        #expect(claude.told.count == 1, "and for no note")

        claude.thoughts = []
        try await claude.answers(Message(text: "Yes, go on"))
        #expect(claude.thoughts == Array(repeating: step, count: 19).joined() + [.saying("All sorted."), .done])
        #expect(claude.told[1] == Brake.stopped + "Yes, go on")
        #expect(claude.interrupts == 1)
        let spent = try await claude.spent.until(2, by: "claude")
        #expect(spent == ["41 36982 861000 2460 claude-sonnet-5-6 cancelled", "19 17138 969000 1140 claude-sonnet-5-6"])
    }

    @Test func asksAgainAfterFortyMore() async throws {
        let claude = try longOrder(Self.steps(42...81))
        defer { claude.remove() }
        claude.mind.start()
        for words in ["Sort all the pictures", "Yes, go on"] { try await claude.answers(Message(text: words)) }
        #expect(claude.thoughts.filter { $0 == Self.question }.count == 2 && claude.interrupts == 2)
    }

    /// The whole way: the eye asks, and their yes gets to the AI, also while usage is saved and most short words go to nobody.
    @Test func theirYesReachesTheAI() async throws {
        let claude = try longOrder(Self.says("All sorted.") + "\n" + Self.over)
        defer { claude.remove() }
        let ears = NoEars(), talk = Conversation(ears: ears, voice: NoVoice(), mind: claude.mind, screen: NoScreen(), name: "Claude")
        talk.setSaving(.always)
        talk.begin()
        func until(_ isSo: () -> Bool) async throws {
            for _ in 0..<500 where !isSo() { try await Task.sleep(for: .milliseconds(10)) }
            try #require(isSo(), "\(talk.state.reply) \(claude.told)")
        }
        try await until { talk.state.mode == .listening }
        ears.onHeard?(.said("Sort all the pictures."))
        try await until { talk.state.reply.contains("I have taken 40 steps on this. Shall I go on?") && talk.state.mode == .listening }
        #expect(talk.state.doing.isEmpty && claude.told == ["Sort all the pictures."])
        ears.onHeard?(.said("Yes."))
        try await until { talk.state.reply.contains("All sorted.") }
        #expect(claude.told[1] == Brake.stopped + "Yes.")
    }

    /// The eye stops by itself then, and the AI only hears of an interruption. What they say next has nothing to do with the question.
    @Test func whoeverSaysStopHasAnsweredTheQuestion() async throws {
        let claude = try longOrder(Self.says("It is open.") + "\n" + Self.over)
        defer { claude.remove() }
        let ears = NoEars(), talk = Conversation(ears: ears, voice: NoVoice(), mind: claude.mind, screen: NoScreen(), name: "Claude")
        talk.begin()
        func until(_ isSo: () -> Bool) async throws {
            for _ in 0..<500 where !isSo() { try await Task.sleep(for: .milliseconds(10)) }
            try #require(isSo(), "\(talk.state.reply) \(claude.told)")
        }
        try await until { talk.state.mode == .listening }
        ears.onHeard?(.said("Sort all the pictures."))
        try await until { talk.state.reply.contains("Shall I go on?") && talk.state.mode == .listening }
        ears.onHeard?(.said("Stop."))
        try await until { claude.interrupts == 2 }
        ears.onHeard?(.said("Open the calendar."))
        try await until { talk.state.reply.contains("It is open.") }
        #expect(claude.told.prefix(2) == ["Sort all the pictures.", "Open the calendar."])
    }

    /// What goes on in the background, as Claude Code tells it.
    private nonisolated static func works(_ tasks: [String]) -> String {
        #"{"type":"system","subtype":"background_tasks_changed","tasks":[\#(tasks.joined(separator: ","))]}"#
    }
    private nonisolated static let watch = #"{"task_id":"k7","task_type":"mcp_task","description":"eyeline/tell_me_when"}"#
    private nonisolated static func ownWork(_ kind: String) -> String {
        #"{"task_id":"b1","task_type":"\#(kind)","description":"Render"}"#
    }

    /// Or else the order that was just stopped could go on with that for as long as it likes, while nobody is there.
    @Test(arguments: [watch, ownWork("local_bash")]) func whatIsReadyDoesNotLetAStoppedOrderGoOnWithoutAnEnd(work: String) async throws {
        let claude = try longOrder(
            Self.says("All sorted.") + "\n" + Self.over, begun: Self.works([work]), ready: Self.works([]) + "\n" + Self.steps(42...90))
        defer { claude.remove() }
        claude.mind.start()
        try await claude.answers(Message(text: "Sort all the pictures"))
        claude.thoughts = []
        claude.isReady()
        try await claude.until(.done)
        #expect(claude.thoughts.filter { $0 == .doing("Pressing keys") }.count == 40 && claude.thoughts.suffix(2) == [Self.question, .done])
        for _ in 0..<300 where claude.interrupts < 2 { try await Task.sleep(for: .milliseconds(10)) }
        #expect(claude.interrupts == 2)
        try await claude.answers(Message(text: "Yes, go on"))
        #expect(claude.told.prefix(2) == ["Sort all the pictures", Brake.stopped + "Yes, go on"])
    }

    /// They answer after a while, and something else was ready before that. A new beginning would lose what their yes is about.
    @Test func goesOnInTheSameConversationAlsoWhenSomethingWasReadyMeanwhile() async throws {
        let ready = [Self.works([]), Self.steps(42...42), Self.says("It is saved."), Self.over].joined(separator: "\n")
        let claude = try longOrder([Self.asked(43), Self.says("All sorted."), Self.over].joined(separator: "\n"), begun: Self.works([Self.watch]), ready: ready)
        defer { claude.remove() }
        claude.mind.start()
        try await claude.answers(Message(text: "Sort all the pictures"))
        claude.thoughts = []
        claude.isReady()
        try await claude.until(.done)
        for _ in 0..<300 where claude.spent.lines("claude").count < 2 { try await Task.sleep(for: .milliseconds(10)) }
        // Another model comes with a new beginning, if nothing is open.
        claude.mind.savesUsage = true
        try await claude.answers(Message(text: "Yes, go on"))
        #expect(claude.told.prefix(2) == ["Sort all the pictures", Brake.stopped + "Yes, go on"])
    }

    /// Claude Code tells it that while it does what they have ordered.
    @Test func whatIsReadyWhileItWorksBelongsToTheirOrder() async throws {
        let claude = try longOrder("", begun: Self.works([Self.watch]) + "\n" + Self.works([]))
        defer { claude.remove() }
        claude.mind.start()
        try await claude.answers(Message(text: "Sort all the pictures"))
        #expect(claude.thoughts.suffix(2) == [Self.question, .done])
    }

    /// It begins `first` and `others` in the background and ends its answer. When they are over, it goes on by itself with 47 steps.
    private func goesOnByItself(_ first: String, _ others: [String] = []) throws -> StandIn {
        let helper = (1...50).map { Self.asked($0, in: #""toolu_0""#) }.joined(separator: "\n")
        let claude = try StandIn(
            """
            *'/clear"'* | *"Nobody said this"*) ;;
            *"Render it"*) \(Self.begins)
            echo "$begins"; cat <<END
            \(Self.steps(1...3))
            \(Self.works([first] + others))
            \(helper)
            \(Self.over)
            {"type":"command_lifecycle","command_uuid":"$id","state":"completed"}
            \(Self.works(others))
            \(Self.works([]))
            \(Self.steps(4...50))
            \(Self.says("It is ready."))
            \(Self.over)
            END
            ;;
            """)
        claude.mind.start()
        claude.mind.tell(Message(text: "Render it and put it away"))
        return claude
    }

    /// Something is ready that Eyeline has watched for it, or a helper works: nobody has asked for that now, and it may take long.
    @Test func whatNobodyHasJustAskedForIsNotStopped() async throws {
        let claude = try goesOnByItself(Self.watch, [Self.ownWork("local_bash")])
        defer { claude.remove() }
        try await claude.until(.saying("It is ready."))
        #expect(!claude.thoughts.contains(Self.question) && claude.interrupts == 0)
        let spent = try await claude.spent.until(2, by: "claude")
        #expect(spent.map { $0.split(separator: " ")[0] } == ["53", "47"], "all of it counts")
    }

    /// Or else it could begin one after the other for ever.
    @Test(arguments: ["local_bash", "local_agent"]) func whatItHasBegunItselfBelongsToTheSameOrder(kind: String) async throws {
        let claude = try goesOnByItself(Self.ownWork(kind))
        defer { claude.remove() }
        try await claude.until(Self.question)
        for _ in 0..<300 where claude.interrupts == 0 { try await Task.sleep(for: .milliseconds(10)) }
        #expect(claude.thoughts.filter { $0 == .doing("Pressing keys") }.count == 40 && claude.interrupts == 1)
    }

    /// Each yes to a command is a word of theirs. To whoever wants no questions the eye says it by itself.
    @Test(arguments: [false, true]) func whoeverAllowsEachStepIsNotAsked(worksAlone: Bool) async throws {
        let step = """
            \(Self.asked(1))
            \(Self.acts(#""command":"ls""#, name: "Bash"))
            {"type":"control_request","request_id":"r","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"ls"},"tool_use_id":"toolu_1"}}
            \(Self.result("a.txt"))
            """
        // It need not wait for their yes, which comes at the moment of the question here.
        let claude = try StandIn(
            """
            *"Tidy up"*) \(Self.begins)
            echo "$begins"; cat <<'END'
            \(Array(repeating: step, count: 41).joined(separator: "\n"))
            \(Self.says("Tidy."))
            \(Self.over)
            END
            ;;
            """)
        defer { claude.remove() }
        claude.mind.worksAlone = worksAlone
        let think = claude.mind.onThought
        claude.mind.onThought = { [mind = claude.mind] in
            think?($0)
            if case .asks(let id, _) = $0 { mind.answer(id: id, allow: true) }
        }
        claude.mind.start()
        try await claude.answers(Message(text: "Tidy up"))
        #expect(claude.thoughts.suffix(2) == [worksAlone ? Self.question : .saying("Tidy."), .done])
    }

    /// What the tool has answered comes after that. Older versions do not say which message that belongs to.
    @Test(arguments: [true, false]) func whoeverStopsItInTheFortiethStepIsAskedNothing(saysWhichMessage: Bool) async throws {
        let claude = try StandIn(
            """
            *"Sort all"*) \(Self.begins)
            \(saysWhichMessage ? #"echo "$begins""# : "")
            cat <<'END'
            \(Self.steps(1...39))
            \(Self.asked(40))
            \(Self.acts(#""actions":[{"type":"click"}]"#))
            END
            ;;
            *'"interrupt"'*) cat <<'END'
            \(Self.result("Done: 1."))
            {"type":"result","subtype":"error_during_execution","is_error":true,"terminal_reason":"aborted_tools","queued_turn_count":0}
            END
            ;;
            """)
        defer { claude.remove() }
        claude.mind.start()
        claude.mind.tell(Message(text: "Sort all the pictures"))
        try await claude.until(.doing("Clicking"))
        claude.mind.interrupt()
        _ = try await claude.spent.until(1, by: "claude")
        try await Task.sleep(for: .milliseconds(100))
        #expect(!claude.thoughts.contains(Self.question) && claude.interrupts == 1)
        #expect(claude.thoughts.last { if case .doing = $0 { true } else { false } } == .doing("Clicking"), "and it thinks no more")
    }

    @Test func aWordOfTheirsBeginsAnewAndALastLookIsNoReasonToAsk() async throws {
        let done = Self.asked(60) + "\n" + Self.acts() + "\n" + Self.result(Self.told)
        let claude = try StandIn(
            """
            *"Sort all"*) \(Self.begins)
            old=$id; echo "$begins"; cat <<'END'
            \(Self.steps(1...30))
            END
            ;;
            *"the blue ones"*) \(Self.begins)
            cat <<END
            {"type":"result","subtype":"success","is_error":false,"terminal_reason":"aborted_tools","queued_turn_count":1,"result":""}
            {"type":"command_lifecycle","command_uuid":"$old","state":"completed"}
            $begins
            \(Self.steps(31...69))
            \(done)
            \(Self.asked(61))
            \(Self.says("(nothing)"))
            \(Self.over)
            END
            ;;
            """)
        defer { claude.remove() }
        claude.mind.start()
        claude.mind.tell(Message(text: "Sort all the pictures"))
        for _ in 0..<300 where claude.thoughts.count < 61 { try await Task.sleep(for: .milliseconds(10)) }
        claude.mind.tell(Message(text: "Also the blue ones"))
        try await claude.until(.done)
        #expect(claude.thoughts.contains(.settled) && !claude.thoughts.contains(Self.question) && claude.interrupts == 0)
        let spent = try await claude.spent.until(2, by: "claude")
        #expect(spent.map { $0.split(separator: " ")[0] } == ["30", "41"] && spent[0].hasSuffix("cancelled"))
    }

    /// While they speak its hands wait, and what they say counts more than a question.
    @Test func doesNotAskWhoeverIsSpeaking() async throws {
        let claude = try longOrder(Self.says("Okay.") + "\n" + Self.over)
        defer { claude.remove() }
        claude.mind.start()
        try await claude.until(.ready)
        claude.mind.tell(Message(text: "Sort all the pictures"))
        claude.mind.letHandsWait(true)
        for _ in 0..<300 where claude.thoughts.count < 81 { try await Task.sleep(for: .milliseconds(10)) }
        try await Task.sleep(for: .milliseconds(100))
        #expect(!claude.thoughts.contains(Self.question) && claude.interrupts == 0)
        #expect(claude.thoughts.last == .doing("Thinking"))
    }

    @Test func aNoteIsWrittenDownAsOne() async throws {
        let four = #""actions":[{"type":"key"},{"type":"key"},{"type":"key"},{"type":"key"}]"#
        let claude = try StandIn(
            """
            *"Nobody said this"*) \(Self.begins)
            echo "$begins"; cat <<'END'
            \(Self.asked(3))
            \(Self.over)
            END
            ;;
            *"put it away"*) \(Self.begins)
            echo "$begins"; cat <<END
            \(Self.asked(1))
            \(Self.acts(four))
            \(Self.result("Sent."))
            \(Self.asked(2))
            \(Self.over)
            {"type":"command_lifecycle","command_uuid":"$id","state":"completed"}
            END
            ;;
            """)
        defer { claude.remove() }
        claude.mind.start()
        claude.mind.tell(Message(text: "put it away"))
        let spent = try await claude.spent.until(2, by: "claude")
        #expect(spent == ["2 1804 3000 120 claude-sonnet-5-6", "1 902 3000 60 claude-sonnet-5-6 note"])
    }

    @Test func saysWhatThePlanIsBeforeAnythingElse() async throws {
        let claude = try StandIn("", account: #"{"tokenSource":"oauth","subscriptionType":"Claude Pro"}"#)
        defer { claude.remove() }
        claude.mind.start()
        try await claude.until(.ready)
        #expect(claude.thoughts == [.account(Account(name: "Claude Pro", isSmall: true)), .ready])
        #expect(Account(claude: "max") == Account(name: "Claude Max", isSmall: false) && Account(claude: nil) == nil && Account(codex: "unknown") == nil)
        #expect(Account(codex: "prolite") == Account(name: "ChatGPT Pro", isSmall: false))
    }

    @Test func tellsHowFullThePlanIs() async throws {
        let info = #"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","unifiedWindows":{"five_hour":{"utilization":0.25,"resetsAt":1800000000},"seven_day":{"utilization":0.5,"resetsAt":1800400000}}}}"#
        let claude = try StandIn("*hello*) cat <<'END'\n\(info)\n\(info)\n\(Self.over)\nEND\n;;")
        defer { claude.remove() }
        claude.mind.start()
        try await claude.until(.ready)
        try await claude.answers(Message(text: "hello"))
        let plan = [Window(hours: 5, used: 25, until: 1_800_000_000), Window(hours: 168, used: 50, until: 1_800_400_000)]
        #expect(claude.thoughts == [.ready, .plan(plan), .done], "once, for as long as it stays the same")
    }

    @Test func knowsItsNotesAlsoWhenThePersonHasChangedThem() async throws {
        let claude = try StandIn("")
        defer { claude.remove() }
        try claude.note("Water the plants.md", "For the balcony.")
        claude.mind.start()
        try await claude.until(.ready)
        #expect(claude.arguments.contains("Water the plants.md") && claude.arguments.contains("For the balcony."))
        let given = try #require(claude.argument("--settings")?.data(using: .utf8))
        let settings = try JSONDecoder().decode([String: [String: [String]]].self, from: given)
        #expect(settings["permissions"]?["allow"] == ["Read(/\(claude.memory.folder.path)/**)"])

        try claude.note("Water the plants.md", "On the balcony, by hand.")
        claude.mind.tell(Message(text: "how are they"))
        for _ in 0..<300 where claude.heard.count < 2 { try await Task.sleep(for: .milliseconds(10)) }
        let said = try #require((claude.heard.last?["message"] as? [String: Any])?["content"] as? [[String: Any]])
        #expect((said.first?["text"] as? String)?.contains("read them again before you use them: Water the plants.md") == true)
    }

    @Test func hearsThatItMayWorkAlone() async throws {
        let claude = try StandIn("")
        defer { claude.remove() }
        claude.mind.start()
        try await claude.until(.ready)
        #expect(claude.arguments.contains(asking(worksAlone: false)))
        claude.mind.worksAlone = true
        claude.mind.tell(Message(text: "first"))
        claude.mind.tell(Message(text: "second"))
        for _ in 0..<300 where claude.heard.count < 3 { try await Task.sleep(for: .milliseconds(10)) }
        let said = claude.told
        #expect(said.first?.contains(asking(worksAlone: true)) == true && said.first?.hasSuffix("first") == true)
        #expect(said.last == "second")
        claude.mind.stop()
        claude.mind.start()
        for _ in 0..<300 where claude.starts < 2 { try await Task.sleep(for: .milliseconds(10)) }
        try await Task.sleep(for: .milliseconds(50))
        #expect(claude.arguments.contains(asking(worksAlone: true)))
    }

    @Test func doesNotStartWithoutKnowingWhatIsForbidden() throws {
        let claude = try StandIn("", settings: #"{"permissions":{"deny":["Read(~/.ssh/**)"]"#)
        defer { claude.remove() }
        claude.mind.start()
        #expect(
            claude.thoughts == [
                .failed("Your Claude Code settings cannot be read, so it is not clear what you forbid it.")
            ])
    }

    /// A click that is over is no longer what it does. Nobody else says that it thinks then.
    @Test func theLabelOfAStepGoesWhenTheStepIsOver() async throws {
        let click = #""actions":[{"type":"click"}]"#
        let other = { (line: String) in line.replacing("toolu_1", with: "toolu_2") }
        let claude = try StandIn(
            """
            *"press it"*) cat <<'END'
            \(Self.acts(click))
            \(other(Self.acts("", name: "mcp__eyeline__look")))
            \(other(Self.result("Mail.")))
            \(Self.result("Done: 1.", in: #""toolu_0""#))
            \(Self.says("One more."))
            \(Self.result("Done: 1."))
            \(Self.acts(click))
            \(Self.result("Mail is taken.", isError: true))
            \(Self.result("Mail is taken."))
            \(Self.says("Fine."))
            \(Self.over)
            END
            ;;
            """)
        defer { claude.remove() }
        claude.mind.start()
        claude.mind.tell(Message(text: "press it"))
        try await claude.until(.done)
        // Only when all of them are over, once, and not into what it says. What a helper does is no step of the talk.
        #expect(claude.thoughts == [
            .ready, .doing("Clicking"), .doing("Looking at the screen"), .saying("One more."), .doing("Clicking"), .doing("Thinking"),
            .saying("Fine."), .done,
        ])
    }

    @Test func anActOfTheAnswerBeforeSaysNothingIntoTheNextOne() async throws {
        let other = { (line: String) in line.replacing("toolu_1", with: "toolu_2") }
        let claude = try StandIn(
            """
            *"press it"*) \(Self.begins)
            echo "$begins"; cat <<'END'
            \(Self.acts())
            \(other(Self.acts()))
            \(Self.result(Self.told))
            END
            ;;
            *"what is new"*) \(Self.begins)
            cat <<END
            \(other(Self.result("Done: 1.")))
            $begins
            \(Self.says("A letter."))
            \(Self.over)
            END
            ;;
            """)
        defer { claude.remove() }
        claude.mind.start()
        claude.mind.tell(Message(text: "press it"))
        try await claude.until(.settled)
        claude.thoughts = []
        claude.mind.tell(Message(text: "what is new"))
        try await claude.until(.done)
        #expect(claude.thoughts == [.saying("A letter."), .done])
    }

    @Test func saysWhatItDoesInPlainWords() {
        let steps = ["click", "click", "type", "key"].map { ["type": $0] }
        #expect(ClaudeMind.doing("mcp__eyeline__act", ["actions": steps]) == "Clicking, typing, pressing keys")
        let beside: [String: Any] = ["app": "Mail", "actions": [["type": "open_app"], ["type": "open_app", "app": "Chat"]]]
        #expect(ClaudeMind.doing("mcp__eyeline__act", beside) == "Opening Mail, opening Chat")
        #expect(Work.step("mcp__eyeline__act", beside) == "Opening Mail, opening Chat in Mail")
        // One click for all that comes up there, and an act that ends with a look at what comes of it.
        let area: [String: Any] = ["type": "click", "area": [0, 0, 400, 300], "times": 30, "within": 20]
        #expect(ClaudeMind.doing("mcp__eyeline__act", ["actions": [["type": "click", "name": "Start"], area]]) == "Clicking what comes up")
        let watched = { ClaudeMind.doing("mcp__eyeline__act", ["actions": [["type": $0]], "watch": 5]) }
        #expect(watched("click") == "Clicking, watching the screen" && watched("wait") == "Watching the screen")
        // Some fill in all that they leave out.
        for none in [NSNull(), 0 as NSNumber] {
            #expect(ClaudeMind.doing("mcp__eyeline__act", ["actions": [["type": "click", "area": NSNull()]], "watch": none]) == "Clicking")
        }
        // The connector takes both in other forms as well.
        let act = { (input: [String: Any]) in ClaudeMind.doing("mcp__eyeline__act", input) }
        for time in ["5", true] as [Any] {
            #expect(act(["actions": [["type": "click"]], "watch": time]) == "Clicking, watching the screen", "\(time)")
            #expect(act(["actions": [["type": "click", "watch": time]]]) == "Clicking, watching the screen", "\(time)")
        }
        for none in ["0", false, ""] as [Any] {
            #expect(act(["actions": [["type": "click", "area": ""]], "watch": none]) == "Clicking", "\(none)")
        }
        let looksOn: [String: Any] = ["type": "watch", "seconds": 5]
        #expect(act(["actions": [["type": "click"], looksOn]]) == "Clicking, watching the screen")
        #expect(act(["actions": [looksOn]]) == "Watching the screen")
        for area in [["x": 1, "y": 2, "w": 3, "h": 4], "1, 2, 3, 4"] as [Any] {
            #expect(act(["actions": [["type": "click", "area": area]]]) == "Clicking what comes up", "\(area)")
        }
        // Or else a step that clicks would pass for a mere look.
        let click: [String: Any] = ["type": "click", "app": "Mail", "watch": 5]
        for input in [click, ["actions": click], ["actions": #"[{"type":"click","app":"Mail","watch":5}]"#]] {
            #expect(act(input) == "Clicking, watching the screen", "\(input)")
        }
        #expect(ClaudeMind.doing("WebSearch", ["query": "weather"]) == "Searching the web")
        #expect(
            ClaudeMind.question(
                "Edit", ["file_path": NSHomeDirectory() + "/Documents/plan.txt", "old_string": "at one", "new_string": "at two"])
                == "Change the file ~/Documents/plan.txt. Replace:\nat one\nwith:\nat two")
        let long = ClaudeMind.question("Write", ["file_path": "/work/a.txt", "content": String(repeating: "a", count: 900)])
        #expect(long.hasPrefix("Write the file /work/a.txt:\naaa") && long.hasSuffix("\n(and 200 more characters)"))
    }
}

/// A `claude` that answers the lines it hears, by the branches of a shell `case`, in a folder of its own.
@MainActor private final class StandIn {
    let mind: ClaudeMind
    let memory: Memory
    var thoughts: [Thought] = []
    private let folder = FileManager.default.temporaryDirectory.appending(path: "claude-\(UUID().uuidString)")

    init(_ branches: String, account: String = #"{"tokenSource":"oauth"}"#, settings: String = "{}") throws {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        // After its input has ended it goes on, as Claude Code does while something runs in the background.
        let program = try standIn("claude", in: folder, script: """
        cd "${0%/*}"
        echo $$ >> starts
        printf '%s\\n' "$@" > arguments
        while read -r line; do
        printf '%s\\n' "$line" >> heard
        case "$line" in
        *'"initialize"'*) cat <<'END'
        {"type":"control_response","response":{"subtype":"success","request_id":"start","response":{"commands":[],"account":\(account)}}}
        END
        ;;
        \(branches.replacing("MEMORY", with: folder.path + "/memory"))
        esac
        done
        while :; do sleep 0.1; done
        """)
        let settingsFile = folder.appending(path: "settings.json")
        try settings.write(to: settingsFile, atomically: true, encoding: .utf8)
        memory = Memory(folder: folder.appending(path: "memory"))
        mind = ClaudeMind(
            eyeline: URL(filePath: "/usr/bin/true"), folder: folder.appending(path: "work"), memory: memory, model: "sonnet",
            claude: program, settings: settingsFile)
        // That the plan is not known is no news to most of them.
        mind.onThought = { [weak self] in if $0 != .account(nil) { self?.thoughts.append($0) } }
        _ = quiet
    }

    func until(_ thought: Thought) async throws {
        for _ in 0..<500 where !thoughts.contains(thought) { try await Task.sleep(for: .milliseconds(10)) }
        try #require(thoughts.contains(thought), "\(thoughts)")
    }

    /// Tells it this and waits until it has finished.
    func answers(_ message: Message) async throws {
        let before = thoughts.count { $0 == .done }
        mind.tell(message)
        for _ in 0..<500 where thoughts.count(where: { $0 == .done }) == before { try await Task.sleep(for: .milliseconds(10)) }
        try #require(thoughts.count { $0 == .done } > before, "\(thoughts)")
        try await Task.sleep(for: .milliseconds(30))
    }

    var heard: [[String: Any]] {
        lines("heard").compactMap { try? JSONSerialization.jsonObject(with: Data($0.utf8)) as? [String: Any] }
    }

    /// Its answers to what Claude Code wanted to do: "a allow".
    var answers: [String] {
        heard.compactMap { line in
            guard line["type"] as? String == "control_response", let response = line["response"] as? [String: Any] else { return nil }
            return "\(response["request_id"] ?? "") \((response["response"] as? [String: Any])?["behavior"] ?? "")"
        }
    }

    /// What it was allowed to do, when that is not just what it wanted.
    var given: [[String: Any]] {
        heard.compactMap { ($0["response"] as? [String: Any])?["response"] as? [String: Any] }.map { $0["updatedInput"] as? [String: Any] ?? [:] }
    }

    /// Only so that the stand-in says what it has for that. Nobody has said anything.
    func isReady() { mind.stopTask("ready") }

    /// The tasks in the background that it was told to stop.
    var stopped: [String] {
        heard.compactMap { $0["request"] as? [String: Any] }.compactMap { $0["task_id"] as? String }
    }

    /// Claude Code says that an answer is over a moment after its last word.
    func untilItCanWait() async throws {
        for _ in 0..<500 where !mind.hold() { try await Task.sleep(for: .milliseconds(10)) }
        try #require(mind.hold())
    }

    /// The words of the messages, without the pictures.
    var told: [String] {
        heard.compactMap { ($0["message"] as? [String: Any])?["content"] as? [[String: Any]] }
            .compactMap { ($0.last?["text"] as? String).map(Briefing.asSaid) }
    }

    var starts: Int { lines("starts").count }
    var processID: pid_t? { lines("starts").last.flatMap { pid_t($0) } }
    var interrupts: Int { heard.count { ($0["request"] as? [String: Any])?["subtype"] as? String == "interrupt" } }
    var spent: SpentFiles { SpentFiles(folder: folder.appending(path: "spent")) }

    var arguments: String { (try? String(contentsOf: folder.appending(path: "arguments"), encoding: .utf8)) ?? "" }

    func note(_ name: String, _ text: String) throws {
        try FileManager.default.createDirectory(at: memory.folder, withIntermediateDirectories: true)
        try text.write(to: memory.folder.appending(path: name), atomically: true, encoding: .utf8)
    }

    func argument(_ name: String) -> String? {
        let all = lines("arguments")
        return all.firstIndex(of: name).map { all[$0 + 1] }
    }

    func remove() {
        mind.stop()
        try? FileManager.default.removeItem(at: folder)
    }

    private func lines(_ file: String) -> [String] {
        let text = (try? String(contentsOf: folder.appending(path: file), encoding: .utf8)) ?? ""
        return text.split(separator: "\n").map(String.init)
    }
}
