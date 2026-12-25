// A window with one of everything that can be clicked or typed into. It prints one JSON line for every event it
// really receives, and answers questions sent to its standard input. check.py builds it, runs two of them, and
// closes them.
//
// Usage: TestWindow X Y WIDTH HEIGHT (the top left corner on the main screen, in points)

import AppKit
import ApplicationServices

func say(_ fields: [String: Any]) {
    let line = try! JSONSerialization.data(withJSONObject: fields, options: .sortedKeys)
    FileHandle.standardOutput.write(line + Data("\n".utf8))
}

/// Screen points count from the bottom here and from the top everywhere else.
func fromTop(_ point: NSPoint) -> [Double] { [point.x, NSScreen.screens[0].frame.height - point.y] }

func held(_ event: NSEvent) -> [String] {
    let flags: [(NSEvent.ModifierFlags, String)] = [(.control, "ctrl"), (.shift, "shift"), (.option, "alt"), (.command, "meta")]
    return flags.filter { event.modifierFlags.contains($0.0) }.map { $0.1 }
}

/// Draws itself and says nothing about it, like the canvas of a design app. Tells where it was really clicked.
final class Canvas: NSView {
    override func draw(_: NSRect) {
        NSColor(srgbRed: 0.1, green: 0.5, blue: 0.5, alpha: 1).setFill()
        bounds.fill()
    }
    func tell(_ what: String, _ event: NSEvent) {
        let at = fromTop(window!.convertPoint(toScreen: event.locationInWindow))
        say(["event": "canvas", "what": what, "at": at, "clicks": event.clickCount, "number": event.eventNumber, "modifiers": held(event)])
    }
    override func mouseDown(with event: NSEvent) { tell("down", event) }
    override func mouseDragged(with event: NSEvent) { tell("drag", event) }
    override func mouseUp(with event: NSEvent) { tell("up", event) }
    override func rightMouseDown(with event: NSEvent) { tell("right down", event) }
    override func rightMouseUp(with event: NSEvent) { tell("right up", event) }
}

/// Begins at its top, as every text and list does.
final class Page: NSView {
    override var isFlipped: Bool { true }
}

final class TestWindow: NSObject, NSApplicationDelegate, NSTableViewDataSource, NSTableViewDelegate {
    let name = Bundle.main.infoDictionary?["CFBundleName"] as? String ?? "Eyeline Test Window"
    let window = NSWindow(
        contentRect: NSRect(x: 0, y: 0, width: 600, height: 560), styleMask: [.titled], backing: .buffered, defer: false)
    let field = NSTextField(frame: NSRect(x: 20, y: 510, width: 260, height: 28))
    let second = NSTextField(frame: NSRect(x: 20, y: 470, width: 260, height: 28))
    let password = NSSecureTextField(frame: NSRect(x: 20, y: 430, width: 260, height: 28))
    let area = NSScrollView(frame: NSRect(x: 20, y: 250, width: 260, height: 160))
    let list = NSScrollView(frame: NSRect(x: 20, y: 60, width: 260, height: 170))
    let table = NSTableView()
    let tick = NSButton(checkboxWithTitle: "Tick", target: nil, action: nil)
    let choice = NSPopUpButton(frame: NSRect(x: 300, y: 468, width: 160, height: 28), pullsDown: false)
    let slider = NSSlider(value: 0, minValue: 0, maxValue: 100, target: nil, action: nil)
    let canvas = Canvas(frame: NSRect(x: 300, y: 250, width: 280, height: 160))
    let button = NSButton(frame: NSRect(x: 300, y: 60, width: 130, height: 50))
    let greyed = NSButton(frame: NSRect(x: 440, y: 60, width: 130, height: 50))
    /// Another window of this app, for the owner to be in.
    var twin: NSWindow?
    var parts: [(String, NSView)] {
        [("field", field), ("second", second), ("password", password), ("area", area), ("list", list), ("tick", tick),
         ("choice", choice), ("slider", slider), ("canvas", canvas), ("button", button), ("greyed", greyed)]
    }

    func applicationDidFinishLaunching(_: Notification) {
        func menu(_ title: String, _ item: String, _ action: Selector, _ key: String) -> NSMenuItem {
            let (entry, menu) = (NSMenuItem(title: title, action: nil, keyEquivalent: ""), NSMenu(title: title))
            menu.addItem(withTitle: item, action: action, keyEquivalent: key)
            entry.submenu = menu
            return entry
        }
        let bar = NSMenu()
        bar.addItem(menu("App", "About", #selector(about), ""))
        let file = menu("File", "New", #selector(new), "n")
        file.submenu!.items[0].target = self
        bar.addItem(file)
        // Select All and the like reach a text field through the menu.
        bar.addItem(menu("Edit", "Select All", #selector(NSText.selectAll(_:)), "a"))
        NSApp.mainMenu = bar

        area.hasVerticalScroller = true
        area.borderType = .lineBorder
        area.documentView = Page(frame: NSRect(x: 0, y: 0, width: 240, height: 2000))
        table.addTableColumn(NSTableColumn(identifier: .init("name")))
        table.tableColumns[0].width = 230
        (table.headerView, table.dataSource, table.delegate) = (nil, self, self)
        (table.target, table.doubleAction) = (self, #selector(opened))
        list.documentView = table
        table.menu = NSMenu()
        table.menu!.addItem(withTitle: "Rename", action: #selector(renamed), keyEquivalent: "").target = self
        choice.addItems(withTitles: ["Red", "Green", "Blue"])
        tick.frame = NSRect(x: 300, y: 512, width: 120, height: 24)
        slider.frame = NSRect(x: 300, y: 430, width: 200, height: 28)
        (button.title, greyed.title, greyed.isEnabled) = ("Press me", "Not now", false)
        for (control, action) in [
            (button, #selector(pressed)), (greyed, #selector(pressed)), (tick, #selector(ticked)), (choice, #selector(chosen)),
            (slider, #selector(slid)), (field, #selector(entered)),
        ] as [(NSControl, Selector)] { (control.target, control.action) = (self, action) }
        (field.cell as! NSTextFieldCell).sendsActionOnEndEditing = false
        window.title = name
        for (label, part) in parts {
            if let told = ["field": "First", "second": "Second", "password": "Password"][label] {
                part.setAccessibilityLabel(told)
            }
            window.contentView!.addSubview(part)
        }
        let given = CommandLine.arguments.dropFirst().compactMap(Double.init)
        window.setContentSize(NSSize(width: given[2], height: given[3]))
        place(given[0], given[1])
        window.orderFrontRegardless()

        let watched: NSEvent.EventTypeMask = [.leftMouseDown, .rightMouseDown, .leftMouseUp, .rightMouseUp, .scrollWheel, .keyDown]
        NSEvent.addLocalMonitorForEvents(matching: watched) { event in
            self.report(event)
            return event
        }
        for (note, event) in [
            (NSApplication.didBecomeActiveNotification, "came forward"), (NSApplication.didResignActiveNotification, "went back"),
        ] {
            NotificationCenter.default.addObserver(forName: note, object: nil, queue: nil) { _ in say(["event": event]) }
        }
        Thread.detachNewThread {
            while let line = readLine() { DispatchQueue.main.async { self.answer(line) } }
            // The script is gone.
            exit(0)
        }
        // Never outlive a script that hangs.
        DispatchQueue.main.asyncAfter(deadline: .now() + 180) { exit(1) }
    }

    func place(_ x: Double, _ y: Double) {
        window.setFrameTopLeftPoint(NSPoint(x: x, y: NSScreen.screens[0].frame.height - y))
    }

    @objc func about() {}
    @objc func new() { say(["event": "new"]) }
    @objc func pressed() { say(["event": "button"]) }
    @objc func ticked() { say(["event": "tick", "on": tick.state == .on]) }
    @objc func chosen() { say(["event": "choice", "title": choice.titleOfSelectedItem ?? ""]) }
    @objc func slid() { say(["event": "slider", "value": slider.doubleValue]) }
    @objc func entered() { say(["event": "entered", "text": field.stringValue]) }
    @objc func renamed() { say(["event": "rename"]) }
    @objc func opened() { say(["event": "opened", "row": table.clickedRow]) }
    func numberOfRows(in _: NSTableView) -> Int { 8 }
    func tableView(_: NSTableView, viewFor _: NSTableColumn?, row: Int) -> NSView? { NSTextField(labelWithString: "Row \(row)") }
    func tableViewSelectionDidChange(_: Notification) { say(["event": "row", "row": table.selectedRow]) }

    func report(_ event: NSEvent) {
        var fields: [String: Any] = ["modifiers": held(event)]
        switch event.type {
        case .keyDown: (fields["event"], fields["characters"]) = ("key", event.characters ?? "")
        case .scrollWheel: (fields["event"], fields["dy"]) = ("wheel", event.scrollingDeltaY)
        case .leftMouseUp, .rightMouseUp: (fields["event"], fields["clicks"]) = ("release", event.clickCount)
        default: (fields["event"], fields["clicks"]) = ("press", event.clickCount)
        }
        if event.type != .keyDown {
            fields["at"] = [event.locationInWindow.x, event.locationInWindow.y]
            fields["window"] = event.windowNumber == window.windowNumber ? "this" : String(event.windowNumber)
        }
        say(fields)
    }

    /// What has the keyboard in a window of this app. A field that is typed into leaves that to its editor.
    func focus(_ window: NSWindow?) -> String {
        guard let window, let has = window.firstResponder else { return "" }
        let view = (has as? NSText)?.delegate as? NSView ?? has as? NSView
        if view != nil, view === twin?.contentView?.subviews.first { return "twin" }
        return parts.first { $0.1 === view || ($0.1 as? NSScrollView)?.documentView === view }?.0 ?? ""
    }

    func text(_ field: NSTextField) -> String { field.currentEditor()?.string ?? field.stringValue }

    func answer(_ line: String) {
        let words = line.split(separator: " ").map(String.init)
        switch words.first {
        case "state":
            var places = Dictionary(uniqueKeysWithValues: parts.map { part in
                let rect = window.convertToScreen(part.1.convert(part.1.bounds, to: nil))
                return (part.0, fromTop(NSPoint(x: rect.midX, y: rect.midY)))
            })
            let row = window.convertToScreen(table.convert(table.rect(ofRow: 2), to: nil))
            places["row"] = fromTop(NSPoint(x: row.midX, y: row.midY))
            let session = CGSessionCopyCurrentDictionary() as? [String: Any]
            say([
                "reply": "state", "front": NSWorkspace.shared.frontmostApplication?.localizedName ?? "", "pid": ProcessInfo.processInfo.processIdentifier, "in_front": NSApp.isActive,
                "key": window.isKeyWindow, "twin_key": twin?.isKeyWindow ?? false, "places": places,
                "text": text(field), "second": text(second), "scrolled": area.documentVisibleRect.minY,
                "focus": focus(window), "twin_focus": focus(twin), "slider": slider.doubleValue,
                "locked": session?["CGSSessionScreenIsLocked"] as? Bool ?? false, "trusted": AXIsProcessTrusted(),
            ])
        case "at":
            let point = NSPoint(x: Double(words[1])!, y: NSScreen.screens[0].frame.height - Double(words[2])!)
            let top = NSWindow.windowNumber(at: point, belowWindowWithWindowNumber: 0)
            say(["reply": "at", "mine": top == window.windowNumber || top == twin?.windowNumber])
        case "menus":
            // Where an open menu hangs, as others are told.
            func roles(_ found: [Any]?) -> [String] {
                (found ?? []).map { ($0 as? NSAccessibilityProtocol)?.accessibilityRole()?.rawValue ?? "nothing" }
            }
            say([
                "reply": "menus", "of the list": roles(table.accessibilityShownMenu().map { [$0] }),
                "in the list": Array(Set(roles(table.accessibilityChildren()))), "in the app": roles(NSApp.accessibilityChildren()),
                "with the focus": roles(NSApp.accessibilityFocusedUIElement.map { [$0] }),
            ])
        case "clear":
            for field in [field, second] {
                field.currentEditor()?.string = ""
                field.stringValue = ""
            }
            say(["reply": "clear"])
        case "yield":
            NSApp.yieldActivation(toApplicationWithBundleIdentifier: words[1])
            say(["reply": "yield"])
        case "activate":
            NSApp.activate()
            window.makeKeyAndOrderFront(nil)
            window.makeFirstResponder(field)
            say(["reply": "activate"])
        case "twin":
            twin = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 260, height: 80), styleMask: [.titled], backing: .buffered, defer: false)
            twin!.isReleasedWhenClosed = false
            twin!.title = "Eyeline Twin"
            let own = NSTextField(frame: NSRect(x: 20, y: 26, width: 220, height: 28))
            twin!.contentView!.addSubview(own)
            // Over the scroll area, which the checks with two windows do not use.
            twin!.setFrameOrigin(NSPoint(x: window.frame.minX + 20, y: window.frame.minY + 280))
            NSApp.activate()
            twin!.makeKeyAndOrderFront(nil)
            twin!.makeFirstResponder(own)
            say(["reply": "twin"])
        case "untwin":
            twin?.close()
            twin = nil
            say(["reply": "untwin"])
        case "focus":
            // Give the control at a place of another app the keyboard of that app, as the engine does.
            let app = AXUIElementCreateApplication(Int32(words[1])!)
            var found: AXUIElement?
            let hit = AXUIElementCopyElementAtPosition(app, Float(words[2])!, Float(words[3])!, &found)
            let set = found.map { AXUIElementSetAttributeValue($0, kAXFocusedAttribute as CFString, kCFBooleanTrue).rawValue }
            say(["reply": "focus", "hit": hit.rawValue, "set": set ?? -1])
        default: say(["reply": "unknown command"])
        }
    }
}

let app = NSApplication.shared
let delegate = TestWindow()
app.delegate = delegate
app.setActivationPolicy(.regular)
app.run()
