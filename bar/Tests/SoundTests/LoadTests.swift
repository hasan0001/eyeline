import Foundation
import Testing
@testable import Sound

@Suite struct LoadTests {
    @Test func countsOnlyThePartsOfMacOSThatWorkForSound() {
        let list = """
              1:02.50 /usr/sbin/coreaudiod
              0:00.25 /System/Library/PrivateFrameworks/CoreSpeech.framework/corespeechd
            1:00:01.00 /usr/libexec/coreaudio helper
             99:00.00 /Applications/Safari.app/Contents/MacOS/Safari
            """
        #expect(Load.seconds(ofSoundIn: list) == 62.5 + 0.25 + 3_601)
    }

    /// Half a second of work in one second is 50 percent.
    @Test func measuresTheWorkOfThisProgram() async throws {
        let before = Load.now(), end = Date.now + 0.3
        var x = 0.0
        while .now < end { x += 1 }
        let load = Load.now().since(before, seconds: 0.3)
        #expect(x > 0 && load.bar > 50)
    }
}
