import Testing

@testable import Minds

/// The same as the tests in `app/mind/src/early.rs`.
struct EarlyTests {
    private static let past = {
        var past = Past()
        past.hear(
            "Go on.\n(What act can use now in the app in front, app \"Garden\", by the number to give as element: 1 button \"Next\" | 2 button "
                + "\"Send\" | 3 link \"\(String(repeating: "a", count: 50))\" | 4 button \"Like\" | 6 link \"Calendar\", focused | 7 tab \"Second "
                + "garden\" | 8 button \"Delete album\" | 9 checkbox \"Dark page\" | 10 button \"Repost\" | 11 button \"Go live\" | 12 button "
                + "\"Löschen\" | 13 link \"Repost\" | 14 link \"Roses | Delete all\" | 15 link \"The \"rose\" delete\" | 16 button \"€3.99\" | 17 "
                + "button \"✓\" | 18 row \"Kim\" | 19 button \"Songs\". So do not call elements first; name the app too.)\n(And in Notes, which is "
                + "not in front: 20 row \"Roses in May\". With these name app \"Notes\".)")
        return past
    }()

    private func doesNoHarm(_ steps: [String: Any]...) -> Bool {
        Early.doesNoHarm(["actions": steps, "app": "Garden", "done": "Done."], Self.past)
    }

    @Test func whatOpensOrShowsSomethingDoesNoHarm() {
        #expect(doesNoHarm(["type": "click", "name": "Calendar"]))
        #expect(doesNoHarm(["type": "click", "name": "second garden", "role": "tab", "within": 3]))
        #expect(doesNoHarm(["type": "click", "element": 1]))
        #expect(doesNoHarm(["type": "click", "element": 1, "name": "Next", "role": "button"]))
        #expect(doesNoHarm(["type": "click", "element": 18], ["type": "click", "element": 19]))
        #expect(doesNoHarm(["type": "click", "element": 20, "app": "Notes"]))
        #expect(doesNoHarm(["type": "scroll", "dy": 10]))
        #expect(doesNoHarm(["type": "open_app", "app": "Notes", "front": true]))
        #expect(doesNoHarm(["type": "open", "url": "https://garden.example/list", "front": true], ["type": "wait", "ms": 300]))
    }

    @Test func everythingElseMayDoSome() {
        let steps: [[String: Any]] = [
            ["type": "click", "name": "Send"], ["type": "click", "name": "€3.99"],
            ["type": "click", "name": "Delete album"], ["type": "click", "name": "Like"], ["type": "click", "name": "✓"], ["type": "click", "element": 2],
            ["type": "click", "element": 2, "name": "Next"],
            // Its name goes on, and nobody has told of the other one.
            ["type": "click", "element": 3], ["type": "click", "element": 5], ["type": "click", "element": 5, "name": "Next"],
            ["type": "click", "element": "one", "name": "Next"],
            // The connector would press "Delete album" for it, and so it would for another kind.
            ["type": "click", "name": "Album"], ["type": "click", "name": "Calendar", "role": "button"],
            // It changes something, others see it at once, or nobody here can read it.
            ["type": "click", "element": 9], ["type": "click", "element": 10], ["type": "click", "element": 11], ["type": "click", "element": 12],
            ["type": "click", "element": 13],
            // Its name holds what stands around the others.
            ["type": "click", "element": 14], ["type": "click", "element": 15],
            ["type": "click", "x": 10, "y": 20], ["type": "click", "name": "Next", "x": 10, "y": 20], ["type": "click", "name": "Next", "button": "right"],
            ["type": "click", "name": "Next", "count": 2], ["type": "click", "name": "Next", "mode": "mouse"],
            ["type": "click", "name": "Next", "text": "hello\n"], ["type": "click"], ["type": "type", "name": "Title", "text": "Roses"],
            ["type": "key", "key": "enter"], ["type": "key", "key": "down"], ["type": "drag", "from": [1, 2], "to": [3, 4]],
            ["type": "open", "path": "/Users/me/run.command"], ["type": "open", "url": "facetime:kim"],
            ["type": "open", "url": "mailto:kim@garden.example"], ["type": "open", "url": "https://garden.example/unsubscribe?of=kim"],
            ["type": "open", "url": "https://garden.example/cart/add?rose=3"], ["name": "Next"],
        ]
        for step in steps {
            #expect(!doesNoHarm(step), "\(step)")
            #expect(!doesNoHarm(["type": "click", "name": "Calendar"], step), "one such step among others is enough: \(step)")
        }
        let next: [String: Any] = ["type": "click", "name": "Next"]
        for act in [["script": "click('Next')"], ["rest": true], ["rest": true, "actions": [next]], ["actions": [Any]()], ["actions": "click"]] as [[String: Any]] {
            #expect(!Early.doesNoHarm(act, Self.past), "\(act)")
        }
    }

    /// With the next order come other controls, and "Calendar" can be a part of another name by then.
    @Test func whatWasToldBeforeCountsNoMore() {
        var past = Self.past
        past.hear("And now the calendar.")
        #expect(!Early.doesNoHarm(["actions": [["type": "click", "name": "Calendar"]]], past))
        #expect(!Early.doesNoHarm(["actions": [["type": "click", "element": 6]]], past))
    }
}
