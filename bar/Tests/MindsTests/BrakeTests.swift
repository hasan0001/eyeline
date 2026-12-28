import Testing

@testable import Minds

/// The same as in `app/mind/src/brake.rs`.
@Suite struct BrakeTests {
    private func after(_ steps: Int) -> Brake {
        var brake = Brake()
        brake.take(steps)
        return brake
    }

    @Test func asksAfterManyStepsAndThenAgainAfterAsMany() {
        var brake = after(Brake.most - 1)
        #expect(!brake.isDue())
        brake.step()
        #expect(brake.isDue())
        #expect(brake.question() == "I have taken 40 steps on this. Shall I go on?")
        #expect(!brake.isDue())
        brake.heard()
        brake.take(Brake.most - 1)
        #expect(!brake.isDue())
        brake.step()
        #expect(brake.isDue())
    }

    @Test func whoeverSaysSomethingIsThere() {
        var brake = after(Brake.most - 1)
        brake.heard()
        brake.step()
        #expect(!brake.isDue())
        brake = after(Brake.most - 1)
        brake.answered()
        brake.step()
        #expect(!brake.isDue())
    }

    @Test func whatWasWatchedMayTakeAsLongAsItTakes() {
        var brake = after(Brake.most - 1)
        brake.letsGo()
        brake.take(3 * Brake.most)
        // A yes to one thing of it is no new order.
        brake.answered()
        brake.take(3 * Brake.most)
        #expect(!brake.isDue())
        brake.heard()
        brake.take(Brake.most)
        #expect(brake.isDue())
    }

    @Test func aLastLookIsNoReasonToAskButManyAre() {
        var brake = after(Brake.most)
        #expect(!brake.isDue(isSettled: true))
        brake.take(Brake.most)
        #expect(brake.isDue(isSettled: true))
    }

    /// They may go on speaking after the yes, and then it is told once more.
    @Test func theAIIsToldWhyItWasStoppedUntilItHasHeardThat() {
        var brake = after(Brake.most)
        #expect(brake.before == "" && brake.beforeNews == "")
        _ = brake.question()
        brake.letsGo()
        brake.step()
        #expect(brake.beforeNews == Brake.unanswered)
        brake.heard()
        #expect(brake.before == Brake.stopped && brake.beforeNews == "", "what was ready meanwhile did not tell it")
        brake.heard()
        #expect(brake.before == Brake.stopped)
        brake.step()
        #expect(brake.before == "" && brake.beforeNews == "")
    }

    @Test func anOrderThatWasStoppedDoesNotGoOnForEverWithWhatIsReady() {
        var brake = after(Brake.most)
        _ = brake.question()
        brake.letsGo()
        brake.take(Brake.most)
        #expect(brake.isDue())
        _ = brake.question()
        #expect(brake.before == Brake.stopped)
    }

    @Test func aStopIsANoButNotWhenTheyOnlyGoOnSpeaking() {
        var brake = after(Brake.most)
        _ = brake.question()
        brake.heard()
        brake.interrupted()
        #expect(brake.isAsking && brake.before == Brake.stopped, "the yes was not all of it")
        brake.interrupted()
        #expect(!brake.isAsking && brake.before == "")
        brake = after(Brake.most)
        brake.interrupted()
        #expect(!brake.isDue(), "whoever stops it is not asked as well")
    }
}

extension Brake {
    fileprivate mutating func take(_ steps: Int) { for _ in 0..<steps { step() } }
}
