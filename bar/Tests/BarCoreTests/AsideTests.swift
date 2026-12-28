import Testing

@testable import BarCore

@MainActor struct AsideTests {
    @Test(arguments: [
        "Hey Eyeline, I'm chatting with a neighbour. Keep doing your work, don't interrupt me.", "Don't listen to what I'm saying right now.",
        "I'm not talking to you.", "Hey island, don't mind what I say now because I'm not talking to you.",
        "Eyeline, I am on a call.", "I'm talking to a friend, keep working.", "Eyeline, don't talk to me.", "Stop listening.",
        "I'm chatting with a neighbour, just do your work. Don't interrupt me, and there is no need to stop for us.", "Ignore me for a minute.", "This is not for you.",
        "Only listen when I say your name.",
    ])
    func turnsAway(_ text: String) { #expect(Aside.begins(text)) }

    @Test(arguments: [
        "Tell Tom that I'm on a call.", "Write that I'm talking to my client tomorrow.", "Turn on do not disturb.", "Open the call with Sam.",
        "I'm talking to you.", "Don't click on that.", "Reply to Robin and say don't disturb me today.", "Play the song Don't Stop Me Now.",
        "I'm talking to my client tomorrow, so open the calendar.", "Don't answer that email.", "Listen to the recording.",
    ])
    func isAnOrder(_ text: String) { #expect(!Aside.begins(text)) }

    @Test func knowsWhatSoundsAsIfItWasSaidToIt() {
        for text in [
            "Open the calendar.", "Okay, now scroll down a bit.", "Could you answer Sam?", "Please send it.", "I want you to rename these files.", "I would like you to sort them.",
            "What does this page say?", "Is that the right one?", "Hey Eyeline, how are you?", "Show me the numbers.", "Stop!", "Well, then close it.",
        ] { #expect(Aside.isMeant(text), "\(text)") }
        for text in [
            "He never came back.", "What did you eat yesterday?", "You know what, I like it.", "And then she said no.", "Do you want some tea?", "Yeah, me too.",
            "How are the kids?", "You look tired.", "Are you open tomorrow?", "The film was really long.", "I need to eat something soon.",
        ] { #expect(!Aside.isMeant(text), "\(text)") }
    }

    @Test func comesBackWithItsName() {
        for text in ["Eyeline.", "Hey Eyeline!", "Eyeline, I'm back.", "Hey Eyeline, you there?", "You can listen again.", "I'm talking to you."] {
            #expect(Aside.ends(text), "\(text)")
        }
        for text in ["I'm back.", "Eyeline, scroll down.", "So where were we?", "Listen, he was wrong."] { #expect(!Aside.ends(text), "\(text)") }
    }

    @Test func knowsWhetherThereIsMoreToDo() {
        #expect(Aside.hasOrder("Eyeline, start working on the slides, I'm chatting with a neighbour."))
        #expect(!Aside.hasOrder("Hey Eyeline, I'm chatting with a neighbour. Keep doing your work, don't interrupt me."))
    }

    @Test func worksOnInSilenceUntilItIsCalled() async {
        let bar = await Bar()
        await bar.hear(.said("Make the thumbnails."))
        bar.think(.saying("On it. "), .doing("Clicking"))
        await bar.hear(.words("Eyeline I'm chatting"), .said("Eyeline, I'm chatting with a neighbour, keep doing your work."))
        #expect(bar.state.isAside && bar.mind.interrupts == 0 && bar.mind.told.count == 1, "its work goes on")
        let said = bar.voice.said.count

        // They talk, and it takes nothing of it.
        await bar.hear(.words("so what did he say"), .said("So what did he say?"), .words("stop it"), .said("Stop it!"))
        #expect(bar.mind.told.count == 1 && bar.mind.interrupts == 0 && bar.state.heard != "Stop it!")
        bar.think(.saying("The thumbnails are ready. "), .done)
        #expect(bar.voice.said.count == said && bar.state.reply.contains("ready"), "it is only shown")

        await bar.hear(.said("Hey Eyeline."))
        #expect(!bar.state.isAside && bar.mind.told.count == 1)
        #expect(bar.voice.said.suffix(2) == ["I'm here.", "The thumbnails are ready."], "\(bar.voice.said)")
    }

    @Test func answersWhatIsSaidToItsNameMeanwhile() async {
        let bar = await Bar()
        bar.talk.setAside(true)
        await bar.hear(.said("Eyeline, what time is it in Berlin?"))
        #expect(bar.mind.told.count == 1 && bar.state.isAside)
        bar.think(.saying("Five past twelve. "), .done)
        #expect(bar.voice.said == ["Five past twelve."])
        await bar.hear(.said("He is always late."))
        #expect(bar.mind.told.count == 1)

        // It asks back: the answer needs no name.
        await bar.hear(.said("Eyeline, open the folder."))
        bar.think(.saying("Which one? "), .done)
        await bar.hear(.said("The one with the invoices."))
        #expect(bar.mind.told.count == 3)
    }

    @Test func anOrderInTheSentenceThatEndsItIsNotLost() async {
        let bar = await Bar()
        bar.talk.setAside(true)
        await bar.hear(.said("Eyeline, I'm back, what is on my calendar today?"))
        try? await Task.sleep(for: .milliseconds(30))
        #expect(!bar.state.isAside && bar.mind.told.count == 1)
        bar.think(.saying("Nothing. "), .done)
        #expect(bar.voice.said == ["Nothing."])
    }

    /// An instant command to its name has no answer of the AI. What comes later is not for them.
    @Test func anInstantCommandToItsNameMakesNothingElseLoud() async {
        let bar = await Bar()
        bar.talk.setAside(true)
        await bar.hear(.said("Eyeline, scroll down."))
        try? await Task.sleep(for: .milliseconds(60))
        #expect(bar.mind.told.isEmpty && bar.hands.did.count == 1)
        bar.think(.saying("The export is ready. "), .done)
        #expect(bar.voice.said.isEmpty)
    }

    @Test func aResultThatWaitedForTheEndOfTheirSentenceIsNotSpokenEither() async {
        let bar = await Bar()
        await bar.hear(.words("Eyeline I'm chatting"))
        bar.think(.saying("The export is ready. "), .done)
        await bar.hear(.said("Eyeline, I'm chatting with a neighbour, keep doing your work."))
        #expect(bar.voice.said.isEmpty)
        await bar.hear(.said("Eyeline?"))
        #expect(bar.voice.said == ["I'm here.", "The export is ready."])
    }

    /// What they had heard already is not told again.
    @Test func tellsOnlyWhatTheyMissed() async {
        let bar = await Bar()
        await bar.hear(.said("Make the thumbnails."))
        bar.think(.saying("I am on it. "))
        await bar.hear(.said("Eyeline, I'm chatting with a neighbour, keep doing your work."))
        bar.think(.saying("They are ready. "), .done)
        await bar.hear(.said("Eyeline, I'm back."))
        #expect(bar.voice.said == ["I am on it.", "I'm here.", "They are ready."])
    }

    @Test func alsoWhenOnlyTheAIUnderstoodIt() async {
        let bar = await Bar()
        await bar.hear(.said("Give me a moment with these guys here."))
        bar.think(.saying("(aside)"), .done)
        #expect(bar.state.isAside && bar.voice.said.isEmpty && bar.state.reply.isEmpty)
    }

    @Test func canStartWithTheMicrophoneOff() async {
        let bar = await Bar()
        bar.talk.toggleMicrophone()
        bar.talk.begin(isMuted: true)
        try? await Task.sleep(for: .milliseconds(20))
        #expect(!bar.ears.isOpen && !bar.state.hears && bar.state.mode == .muted)
        bar.talk.toggleMicrophone()
        try? await Task.sleep(for: .milliseconds(20))
        #expect(bar.ears.isOpen && bar.state.mode == .listening)
    }

    @Test func aTypedMessageNeedsNoName() async {
        let bar = await Bar()
        bar.talk.setAside(true)
        bar.talk.send("What is this?")
        try? await Task.sleep(for: .milliseconds(20))
        #expect(bar.mind.told.count == 1)
        bar.think(.saying("A map. "), .done)
        #expect(bar.voice.said.isEmpty && bar.state.reply.contains("A map."))
    }
}

/// Another app has the microphone too: Discord, Zoom, or one that takes dictation.
@MainActor struct CallTests {
    @Test func nothingOfACallIsAnOrder() async {
        let bar = await Bar()
        bar.talk.setOthersListen(true)
        #expect(bar.state.isAside && bar.state.isInCall)
        await bar.hear(.words("open the door"), .said("Open the door for me, will you?"), .words("scroll down"), .said("Scroll down a bit."), .said("Stop!"))
        #expect(bar.mind.told.isEmpty && bar.hands.did.isEmpty && bar.mind.interrupts == 0)
        await bar.hear(.said("Eyeline, what time is it in Berlin?"))
        #expect(bar.mind.told.count == 1)
        bar.think(.saying("Five past twelve. "), .done)
        #expect(bar.voice.said == ["Five past twelve."] && bar.state.isInCall)

        bar.talk.setOthersListen(false)
        #expect(!bar.state.isAside && !bar.state.isInCall)
        await bar.hear(.said("What is on my calendar?"))
        #expect(bar.mind.told.count == 2)
    }

    @Test func itsNameAloneIsForTheNextSentenceAndTheCallGoesOn() async {
        let bar = await Bar()
        bar.talk.setOthersListen(true)
        await bar.hear(.said("Hey Eyeline."))
        #expect(bar.voice.said == ["I'm here."] && bar.state.isInCall && bar.mind.told.isEmpty)
        await bar.hear(.said("What is on my calendar?"))
        #expect(bar.mind.told.count == 1 && bar.state.isInCall)
    }

    @Test func whatWasReadyMeanwhileIsSaidAfterTheCall() async {
        let bar = await Bar()
        await bar.hear(.said("Make the thumbnails."))
        bar.talk.setOthersListen(true)
        #expect(bar.mind.interrupts == 0, "its work goes on")
        bar.think(.saying("The thumbnails are ready. "), .done)
        #expect(bar.voice.said.isEmpty)
        bar.talk.setOthersListen(false)
        #expect(bar.voice.said == ["The thumbnails are ready."])
    }

    @Test func whoeverTurnsItBackInACallIsHeardUntilTheNextOne() async {
        let bar = await Bar()
        bar.talk.setOthersListen(true)
        await bar.hear(.said("Eyeline, I'm back."))
        #expect(!bar.state.isAside)
        await bar.hear(.said("What is on my calendar?"))
        #expect(bar.mind.told.count == 1)
        bar.talk.setOthersListen(false)
        #expect(!bar.state.isAside)
        bar.talk.setOthersListen(true)
        #expect(bar.state.isInCall)
    }

    /// They had said so themselves, so the end of a call does not end it.
    @Test func theEndOfACallEndsOnlyWhatItBegan() async {
        let bar = await Bar()
        bar.talk.setAside(true)
        bar.talk.setOthersListen(true)
        bar.talk.setOthersListen(false)
        #expect(bar.state.isAside)
    }

    @Test func aMicrophoneSwitchedOnInACallIsNotForTheCall() async {
        let bar = await Bar()
        bar.talk.toggleMicrophone()
        bar.talk.setOthersListen(true)
        bar.talk.toggleMicrophone()
        try? await Task.sleep(for: .milliseconds(20))
        #expect(bar.state.hears && bar.state.isInCall)
        await bar.hear(.said("So what did he say?"))
        #expect(bar.mind.told.isEmpty)
    }
}
