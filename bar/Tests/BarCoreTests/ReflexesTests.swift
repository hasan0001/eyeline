import Foundation
import Testing

@testable import BarCore

private let installed = [
    "Mail", "Notes", "Music", "Finder", "Calendar", "Safari", "Slack", "Google Chrome", "Google Drive", "Figma", "zoom.us", "Terminal",
    "Visual Studio Code", "Adobe After Effects 2026", "DaVinci Resolve", "System Settings", "Photos", "Photo Booth", "ClickUp", "WhatsApp",
]

private func thing(_ label: String, _ role: String = "button", id: Int = 0, x: Double = 0, enabled: Bool = true, focused: Bool = false) -> Thing {
    Thing(id: id, role: role, label: label, x: x, y: 10, w: 80, h: 20, enabled: enabled, focused: focused)
}

private let mail = Things(app: "Mail", window: "Inbox", elements: [
    thing("Inbox", "row", id: 1, x: 100), thing("Archive", id: 2, x: 200), thing("Reply", id: 3, x: 300), thing("Delete", id: 4, x: 400),
    thing("New Message", id: 5, x: 500), thing("Clip 1", id: 6, x: 600), thing("Clip 2", id: 7, x: 700), thing("Send", id: 8, x: 800),
    thing("Stop", id: 9, x: 900), thing("Flag", id: 10, x: 1000, enabled: false), thing("Save", id: 11, x: 1100), thing("Save As", id: 12, x: 1200),
    thing("Details", id: 13, x: 1300), thing("Details", id: 14, x: 1500), thing("Pricing", "tab", id: 15, x: 1600),
    thing("Message Board | Dashboard", "tab", id: 16, x: 1700), thing("Search", "field", id: 17, x: 1800, focused: true),
])

/// What the bar would do after these words, and what becomes of the rest of them.
private func read(
    _ text: String, _ moment: Moment = .over, _ things: Things? = mail, folders: [String: [Folder]] = [:], from start: Int = 0,
    lastScroll: Int = 0, hasActed: Bool = false
) -> Reflexes.Reading {
    Reflexes(apps: Apps(installed), things: things, folders: folders, lastScroll: lastScroll, hasActed: hasActed).read(text, moment, from: start)
}

private func deeds(_ text: String, _ moment: Moment = .over, _ things: Things? = mail) -> [Deed] {
    read(text, moment, things).steps.map(\.reflex.deed)
}

private func clicks(_ text: String, _ moment: Moment = .breath) -> [Int] {
    deeds(text, moment).compactMap { if case .click(let thing) = $0 { thing.id } else { nil } }
}

struct ReflexesTests {
    @Test(arguments: [
        ("Open Notes", "Notes"), ("open up Slack.", "Slack"), ("Okay, can you please open Mail for me?", "Mail"), ("Switch to Figma", "Figma"),
        ("Go to Safari, please", "Safari"), ("Launch after effects", "Adobe After Effects 2026"), ("open resolve", "DaVinci Resolve"),
        ("Open Chrome", "Google Chrome"), ("open vs code", "Visual Studio Code"), ("Bring up Finder", "Finder"), ("Open zoom", "zoom.us"),
        ("Open the Calendar app", "Calendar"), ("open settings", "System Settings"), ("Switch 2 Slack", "Slack"), ("open figman", "Figma"),
        ("Open click up", "ClickUp"), ("Open What's App", "WhatsApp"),
        ("Open note", "Notes"),
    ])
    func opensAnApp(_ said: String, _ app: String) {
        #expect(read(said, .breath) == .init(steps: read(said).steps, rest: .nothing))
        #expect(deeds(said) == [.openApp(app)])
    }

    @Test func aTabIsClosedAndANextStepIsATab() {
        for said in ["Close this tab", "close the tab", "Okay, close that tab please", "Close tab"] {
            #expect(deeds(said, .pause) == [.key("w", ["meta"])], "\(said)")
        }
        #expect(deeds("Close the tab with the invoice") == [], "it is another one")
        #expect(deeds("Next step") == deeds("Next tab") && deeds("Next step").count == 1)
        #expect(read("Next step", hasActed: true).steps.isEmpty, "of what the AI is doing")
    }

    @Test func waitsForTheWholeName() {
        #expect(read("Open Google", .speaking).rest == .more)
        #expect(deeds("Open Google", .pause) == [])
        #expect(deeds("Open Google Drive", .breath) == [.openApp("Google Drive")])
        #expect(read("Open Google").rest == .ai, "Chrome or Drive, who knows")
        #expect(read("Open", .breath).rest == .more)
        #expect(deeds("Open photo", .pause) == [], "Photo Booth")
    }

    @Test func doesTheFirstThingWhileTheSentenceGoesOn() {
        #expect(deeds("Open Notes", .speaking) == [], "it could go on: from Tom")
        #expect(read("Open Notes and", .speaking).rest == .more)
        let reading = read("Open Notes and write", .speaking)
        #expect(reading.steps.map(\.reflex.deed) == [.openApp("Notes")])
        #expect(reading.rest == .ai)
        let whole = read("Open Notes and write hello to Tom.")
        #expect((whole.steps.map(\.reflex.deed), whole.rest) == ([.openApp("Notes")], .ai))
    }

    @Test func doesOneThingAfterTheOther() {
        #expect(deeds("Open Notes and Mail") == [.openApp("Notes"), .openApp("Mail")])
        #expect(deeds("Open Safari, then open a new tab.") == [.openApp("Safari"), .key("t", ["meta"])])
        #expect(read("Go back and open Slack").steps.map(\.reflex.deed) == [.key("[", ["meta"]), .openApp("Slack")])
        #expect(read("Go back and open Slack", from: 2).steps.map(\.reflex.deed) == [.openApp("Slack")], "the first is done")
        #expect(read("Open Notes, please. Thank you.", from: 2) == .init(rest: .nothing))
        #expect(deeds("Open Notes and mail it to Tom") == [.openApp("Notes")])
        #expect(deeds("Open Notes and mail", .breath) == [.openApp("Notes")], "it to Tom, perhaps")
    }

    @Test(arguments: [
        ("Scroll down", 10), ("scroll up.", -10), ("Scroll down a little", 3), ("scroll up a bit", -3), ("Scroll to the top", -1000),
        ("Scroll all the way down to the bottom of the page.", 1000), ("Go to the bottom", 1000), ("scroll down the page please", 10),
        ("Can you scroll down?", 10), ("scroll town", 10), ("Scroll down some more", 10),
    ])
    func scrolls(_ said: String, _ steps: Int) {
        #expect(deeds(said, .breath) == [.scroll(steps)])
    }

    @Test func keepsGoing() {
        let more = read("Keep going", .breath, lastScroll: -10).steps.first?.reflex
        #expect((more?.deed, more?.goesOn) == (.scroll(-5), true))
        #expect(read("Keep scrolling", .breath).steps.first?.reflex.deed == .scroll(5))
        #expect(read("Keep going").rest == .ai, "nothing scrolls, so it means something else")
        #expect(read("keep in mind that Tom is away").steps == [])
    }

    @Test(arguments: [
        ("Go back", "[", ["meta"]), ("go forward please", "]", ["meta"]), ("New tab.", "t", ["meta"]), ("open a new tab", "t", ["meta"]),
        ("Next tab", "tab", ["ctrl"]), ("go to the previous tab", "tab", ["ctrl", "shift"]), ("Zoom in", "=", ["meta"]),
        ("zoom out a bit", "-", ["meta"]), ("Copy that", "c", ["meta"]), ("Undo", "z", ["meta"]), ("Select all.", "a", ["meta"]),
        ("Pause the video", "playpause", []), ("play", "playpause", []),
    ])
    func pressesTheKeys(_ said: String, _ key: String, _ held: [String]) {
        #expect(deeds(said, .pause) == [.key(key, held)])
    }

    @Test func waitsWhenASentenceCouldGoOn() {
        for said in ["Go back", "Copy", "Play", "Undo", "Zoom in", "Select all"] {
            #expect(read(said, .breath) == .init(rest: .more), "\(said)")
        }
        for said in ["Go back to the inbox", "Copy the link", "Play some music", "Undo the last two changes in Figma", "Zoom in on her face", "Select all mails from Ana"] {
            #expect(read(said) == .init(rest: .ai), "\(said)")
        }
    }

    @Test func leavesUndoToTheAIAfterSomethingWasDone() {
        #expect(read("Undo that", hasActed: true) == .init(rest: .ai))
    }

    @Test(arguments: [
        ("Click Archive", 2), ("click on the archive button", 2), ("Press new message", 5), ("Click in box", 1), ("ClickInbox", 1),
        ("ClickNewMessage", 5), ("Tap on Inbox please", 1), ("hid archive", 2), ("Click 'Archive'.", 2),
        ("Can you click on Inbox for me?", 1), ("Open inbox", 0),
    ])
    func clicksWhatHasThisName(_ said: String, _ id: Int) {
        #expect(clicks(said) == (id == 0 ? [] : [id]))
    }

    @Test func leavesTwoOfTheSameToTheAI() {
        #expect(read("Click details") == .init(rest: .ai))
        #expect(read("Click clip", .breath).steps == [])
        #expect(read("Click clip").rest == .ai)
        #expect(read("Click clip two").rest == .ai, "Clip 1 is one slip away")
        var things = mail
        things.elements.append(thing("Archives", id: 30, x: 3000))
        #expect(read("Click archive", .over, things) == .init(rest: .ai), "one of them was misheard, perhaps")
        // The text on a button is no second thing.
        things = Things(app: "Mail", elements: [thing("Archive", id: 1, x: 100), thing("Archive", "text", id: 2, x: 110)])
        #expect(read("Click archive", .over, things).steps.map(\.reflex.deed) == [.click(things.elements[0])])
    }

    @Test func aTabIsOftenHeardAsATime() {
        #expect(deeds("Next time.", .over) == [.key("tab", ["ctrl"])])
        #expect(deeds("Open a new time.", .over) == [.key("t", ["meta"])])
        #expect(deeds("Go to the next time", .pause) == [.key("tab", ["ctrl"])])
        for said in ["Next time", "New time"] { #expect(deeds(said, .pause) == [], "\(said)") }
        for said in ["Next time we should call him.", "Open a new time slot.", "Previous times were better."] {
            #expect(deeds(said, .over) == [], "\(said)")
        }
        let tabs = Things(app: "Mail", elements: [Thing(id: 1, role: "tab", label: "Message Board"), Thing(id: 2, role: "tab", label: "Inbox")])
        #expect(read("Go to the inbox time.", .over, tabs).steps.map(\.reflex.deed) == [.click(tabs.elements[1])])
        #expect(read("Go to the meeting time.", .over, tabs).steps.isEmpty)
    }

    @Test func waitsForALongerName() {
        #expect(clicks("Click save") == [])
        #expect(clicks("Click save", .over) == [11])
        #expect(clicks("Click save as") == [12])
    }

    @Test func asksWhatIsOnTheScreenOnlyForAClick() {
        #expect(read("Click", .speaking, nil).rest == .needsThings)
        // It takes long to say, and where it goes is only needed at its end.
        #expect(read("Type hello", .speaking, nil).rest == .more && read("Type hello", .pause, nil).rest == .needsThings)
        for said in ["Scroll down", "Open Notes", "What does Tom want", "Go back", "I think we should click"] {
            #expect(read(said, .pause, nil).rest != .needsThings, "\(said)")
        }
    }

    @Test func switchesTheTab() {
        #expect(clicks("Go to the pricing tab") == [15])
        #expect(clicks("Switch to pricing") == [15])
        #expect(clicks("Go to my dashboard tab") == [16])
        #expect(read("Go to the tab").steps == [])
        #expect(read("Go to the first tab") == .init(rest: .ai))
    }

    @Test func aPlaceOnTheScreenCanHaveTheNameOfAnApp() {
        let page = Things(app: "Safari", elements: [thing("Photos", "link", id: 1)])
        #expect(read("Go to photos", .over, page) == .init(rest: .ai))
        #expect(read("Go to photos", .breath, nil).rest == .needsThings)
        #expect(deeds("Switch to Photos", .breath, page) == [.openApp("Photos")])
    }

    @Test func opensAFolder() {
        #expect(read("Open my invoices folder", .breath).rest == .needsFolder("invoices"))
        #expect(read("Go to my", .speaking).rest == .more)
        let found = ["karla ads": [Folder(path: "/Work/Karla/Karla Ads")]]
        #expect(read("Go to my Karla Ads folder.", .breath, folders: found).steps.map(\.reflex.deed) == [.openFolder("/Work/Karla/Karla Ads")])
        let two = ["ads": [Folder(path: "/Work/Karla/Ads"), Folder(path: "/Old/Ads")]]
        #expect(read("Open the ads folder", folders: two).steps.first?.reflex.says == "I opened the Ads folder in Karla.")
        #expect(read("Open the ads folder", folders: ["ads": []]) == .init(rest: .ai))
        #expect(read("Open my downloads", .breath).rest == .needsFolder("downloads"))
        #expect(read("Open the folder") == .init(rest: .ai))
    }

    @Test(arguments: [("Type hello world.", "hello world"), ("type Is it ready?", "Is it ready?"), ("Type we can meet and talk", "we can meet and talk"),
        ("Type the Wi-Fi is very very slow.", "the Wi-Fi is very very slow")])
    func typesIntoTheFieldInFront(_ said: String, _ text: String) {
        #expect(deeds(said) == [.type(text)])
        #expect(read(said, .pause).steps == [], "nobody knows yet how long the text is")
    }

    @Test func typesOnlyWhereItIsSafe() {
        func deeds(_ said: String, _ field: Thing) -> [Deed] { read(said, .over, Things(app: "Safari", elements: [field])).steps.map(\.reflex.deed) }
        #expect(deeds("Type hello", thing("Password", "field", focused: true)) == [])
        #expect(deeds("Type 4242", thing("Card number", "field", focused: true)) == [])
        #expect(deeds("Type hello", thing("Name", "field")) == [], "nobody knows where")
        #expect(deeds("Type hello and press enter", thing("Name", "field", focused: true)) == [])
        #expect(deeds("Type hello in the search box", thing("Name", "field", focused: true)) == [])
        // The engine calls the tab that is chosen in a browser focused too.
        let tab = thing("Inbox", "tab", focused: true), name = thing("Name", "field", id: 2, focused: true)
        #expect(read("Type hello", .over, Things(app: "Safari", elements: [tab, name])).steps.map(\.reflex.deed) == [.type("hello")])
        #expect(deeds("Type hello", tab) == [])
    }

    @Test(arguments: [
        // A question, a story, something else.
        "How do I open Mail?", "What app should I use?", "I was talking about Notes", "I don't want Finder", "Don't scroll down", "don't click archive",
        "I couldn't click archive", "Never open Slack", "She said open Notes", "Show me the screenshots in Finder", "Put this in Notes",
        "Do you think I should open Slack?", "Notes", "Slack is slow today", "We scroll down too much", "Scrolling is hard",
        "What happens when I click archive", "The next tab is broken", "I want to go back to Berlin",
        // Something that follows changes it.
        "Open Notes or Mail", "Open mail from Ana", "Open the mail from Ana", "Switch to Finder if Notes is open", "Open Notes unless it is open",
        "Click archive but not yet", "Open Slack, no, Mail", "Go back and forth", "Scroll down to the pricing table", "Click here", "Click it",
        "don't click here", "Open the folder", "Open the second one", "Click the first link", "Open Notes when Tom writes",
        // The AI asks first.
        "Click send", "Click send for me", "Press delete", "Click stop", "Press enter", "Press return", "Hit enter", "Click reply and send it",
        "Close the window", "Quit Slack", "Delete this", "Send it", "Post it", "Buy it", "Submit", "Confirm", "Type 'open Finder' and press enter",
        // Switched off.
        "Click flag",
    ])
    func leavesTheRestAlone(_ said: String) {
        for moment in [Moment.speaking, .breath, .pause, .over] {
            #expect(read(said, moment).steps == [], "\(said) \(moment)")
        }
        #expect(read(said).rest == .ai, "\(said)")
    }

    /// What the recogniser brings one after the other while somebody speaks.
    @Test(arguments: [
        "Don't open Notes and don't scroll down", "What does it do when I click archive and open Slack", "Tell Tom to open Notes and scroll down",
        "Open the mail from Ana and click archive", "I said click archive", "If you can open Slack and Notes that would be nice, but not now",
    ])
    func triggersNothingOnTheWay(_ said: String) {
        let all = said.split(separator: " ")
        for count in 1...all.count {
            let sofar = all.prefix(count).joined(separator: " ")
            #expect(read(sofar, .speaking).steps == [], "\(sofar)")
        }
    }

    /// An order in so many words is the yes, once the sentence is over and there is something to send.
    @Test func sendsWhenThatIsTheOrder() {
        let send = thing("Send", id: 8, x: 800), draft = Thing(id: 9, role: "textarea", label: "Message", value: "Hello Tom", focused: true)
        let chat = Things(app: "Chat", elements: [thing("Archive", x: 300), draft, send])
        for said in ["Click send", "Click on send.", "Press the send button please", "Send it", "Okay, send it now", "Send the message.", "Send"] {
            #expect(read(said, .over, chat).steps.map(\.reflex.deed) == [.click(send)], "\(said)")
            for moment in [Moment.speaking, .breath, .pause] {
                let early = read(said, moment, chat)
                #expect(early.steps == [] && early.rest != .ai, "\(said) \(moment)")
            }
        }
        for said in ["Send it to Tom", "Don't send it", "Send it later", "Click send and archive", "Can I send it?", "I will send it", "Send money"] {
            #expect(read(said, .over, chat).steps == [], "\(said)")
        }
        // Nothing is written there, nobody knows what is written there, or there are two.
        var empty = draft, unknown = draft
        (empty.value, unknown.value) = ("\n", nil)
        for field in [empty, unknown] {
            #expect(read("Send it", .over, Things(app: "Chat", elements: [field, send])).steps == [])
        }
        #expect(read("Send it", .over, Things(app: "Chat", elements: [draft, send, thing("Send", id: 12, x: 100)])).steps == [])
        #expect(read("Send it", .over, Things(app: "Chat", elements: [draft, thing("Send money")])).steps == [])
    }

    @Test func typesAndThenSends() {
        let field = Thing(id: 9, role: "textarea", label: "Message", focused: true)
        let chat = Things(app: "Chat", elements: [field, thing("Send", id: 8, x: 800)])
        for (said, text) in [("Type I am late and send it.", "I am late"), ("Type salt and pepper and then send it please", "salt and pepper")] {
            #expect(read(said, .over, chat).steps.first?.reflex.deed == .type(text), "\(said)")
            #expect(read(said, .pause, chat).steps == [], "\(said)")
        }
        #expect(read("Type I am late and send it to Tom", .over, chat).steps == [])
        #expect(read("Type and send it", .over, chat).steps == [])
    }

    @Test func clicksWhatEndsNothingForGood() {
        for label in ["Reply", "Done", "Cancel", "Continue", "Close", "Apply"] {
            let only = thing(label), things = Things(app: "Safari", elements: [only])
            #expect(read("Click \(label)", .over, things).steps.map(\.reflex.deed) == [.click(only)], "\(label)")
            #expect(read("Click \(label)", .breath, things).steps == [], "\(label)")
        }
    }

    @Test func theWayForwardInABrowserIsFree() {
        let forward = thing("Forward")
        #expect(read("Click forward", .over, Things(app: "Safari", elements: [forward])).steps.map(\.reflex.deed) == [.click(forward)])
    }

    @Test func neverTouchesWhatSendsOrDeletes() {
        for label in ["Send", "Delete", "Pay now", "Place order", "Post", "Publish", "Submit form", "Remove", "Quit", "Sign", "Confirm", "Log out",
            "Don't Save", "Empty Bin", "Send money", "Buy now", "Submit", "OK", "Allow", "Install", "SendNow", "Yes, delete",
            "Block contact", "Unfriend", "Unfollow", "Ban user", "Leave group", "Leave call", "Forward message", "Forward e-mail"]
        {
            let things = Things(app: "Safari", elements: [thing(label)])
            #expect(read("Click \(label)", .over, things).steps == [], "\(label)")
            #expect(read("Press the \(label) button", .over, things).steps == [], "\(label)")
        }
    }
}

struct AppsTests {
    @Test func findsTheAppsOfThisMac() {
        let apps = Apps.installed()
        #expect(apps.contains("Finder") && apps.contains("Mail") && apps.contains("Safari") && apps.contains("Terminal"))
        #expect(!apps.contains { $0.hasSuffix(".app") })
    }

    @Test func aShortNameThatMeansTwoMeansNeither() {
        let apps = Apps(["Google Drive", "Microsoft Drive"])
        #expect(apps.match(["drive"]) == .none)
        #expect(apps.match(["google", "drive"]) == .app("Google Drive", words: 2, goesOn: false))
    }
}

struct FoldersTests {
    @Test func takesTheOneWithTheNameThatWasUsedLast() {
        let old = Date(timeIntervalSince1970: 1), new = Date(timeIntervalSince1970: 2)
        let all = [
            Folder(path: "/Users/me/Work/Karla Ads", used: new), Folder(path: "/Users/me/Work/2025/Karla", used: old),
            Folder(path: "/Users/me/Karla", used: new), Folder(path: "/Users/me/Library/Caches/Karla", used: new),
        ]
        #expect(Folders.ranked(all, for: "carla").map(\.path) == ["/Users/me/Karla", "/Users/me/Work/2025/Karla"])
        #expect(Folders.ranked(all, for: "carla ads").map(\.path) == ["/Users/me/Work/Karla Ads"])
        #expect(Folders.ranked(all, for: "invoices").isEmpty)
        let deep = [Folder(path: "/Users/me/Code/web/src/app/ads"), Folder(path: "/Users/me/Work/ads"), Folder(path: "/Volumes/Temp/ads")]
        #expect(Folders.ranked(deep, for: "ads").map(\.path) == ["/Users/me/Work/ads", "/Users/me/Code/web/src/app/ads"])
    }

    @Test func knowsTheUsualOnes() async {
        #expect(await Folders.find("downloads").map(\.name) == ["Downloads"])
    }
}

struct EndingTests {
    @Test(arguments: [
        "Open Notes", "Click on archive", "Go back", "Undo", "What does Tom want?", "how many mails are there", "Can you open the first mail",
        // What people say before an order lacks nothing either.
        "All right, now I need you to open the calendar.", "I want you to solve the crossword", "No, open the other one.",
        "I'd like to create a new album", "Two of them are left. Click on them.", "Got it. I need to go to the garden page.",
    ])
    func isWhole(_ said: String) { #expect(Ending(of: said) == .whole) }

    @Test(arguments: [
        "Open Notes and", "Then go to", "Send it to Tom and then", "Move it by five", "Call 0 4", "My name is K A", "Because", "Open the",
        "Look for a flight,", "Go to the page with", "I was thinking...", "Can you", "Okay, could you", "Eyeline, would you", "I need", "Okay, I want you",
    ])
    func isHanging(_ said: String) { #expect(Ending(of: said) == .hanging) }

    @Test(arguments: [
        "The blue one", "And you", "Write hello", "I like it", "Thanks", "Tell Tom that I am late", "What", "Delete this mail", "Okay, send it", "No",
        "All right", "I need you to delete both albums", "I want you to write to Kim", "Delete the album. Click on the other one.", "That was the garden. I think",
        // They think about what it says.
        "Create a note that says milk", "I want you to create an event called dinner", "Translate good morning",
    ])
    func isOpen(_ said: String) { #expect(Ending(of: said) == .open) }

    @Test func whatSendsDeletesOrIsTypedNeedsCare() {
        #expect(["Okay, the blue one", "I like the second garden more", "Name it as you like"].allSatisfy(Ending.needsNoCare))
        #expect(!["The blue one, and delete the others", "I would send it", "And then type hello", "A list that says milk"].contains(where: Ending.needsNoCare))
    }
}
