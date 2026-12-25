import Testing
@testable import Sound

private let names = Names(["Eyeline", "Claude", "Codex", "Antigravity", "After Effects", "DaVinci Resolve", "Premiere Pro", "ClickUp"])

@Test(arguments: [
    ("Open after effects, and premier pro.", "Open After Effects, and Premiere Pro."),
    ("Check click up for the new task.", "Check ClickUp for the new task."),
    ("In da Vinci resolve, go to Fusion.", "In DaVinci Resolve, go to Fusion."),
    ("In DaVinci Resolve, go on.", "In DaVinci Resolve, go on."),
    ("Is anti-gravity better than codex?", "Is Antigravity better than Codex?"),
    ("Does the eye line work?", "Does the Eyeline work?"),
])
func writesNamesTheirWay(heard: String, written: String) {
    #expect(names.correct(heard) == written)
}

@Test(arguments: [
    "The clouds are after the effect.", "Click. Up there it is.", "Claude's answer was good.", "Resolve this problem.", "",
])
func leavesOtherWordsAlone(text: String) {
    #expect(names.correct(text) == text)
}
