import BarCore

/// What the eye does. Its lids and pupil tell it, also without colour and without motion.
enum Face: Equatable, CaseIterable {
    /// Half open: the AI is being started.
    case drowsy
    /// Closed: the microphone is off, whatever else goes on.
    case closed
    /// Looks at you: it hears you.
    case open
    /// Looks aside: it has understood something and works on it.
    case works
    /// Is a voice.
    case speaks
    case asks
    case troubled
}

/// All that the orb shows.
struct Orb: Equatable {
    var face = Face.drowsy
    /// Teal, not grey.
    var isLit = false
    /// It works without asking.
    var isAlone = false
}

extension Orb {
    @MainActor init(_ state: BarState) {
        let works = state.mode == .thinking || !state.doing.isEmpty
        face = if state.problem != nil {
            .troubled
        } else if state.mode == .asking, !state.worksAlone {
            .asks
        } else if state.mode == .waking {
            .drowsy
        } else if !state.hears {
            .closed
        } else if state.mode == .speaking {
            .speaks
        } else if state.isAside, !works, state.mode != .asking {
            // It waits for its name.
            .drowsy
        } else {
            // What it does can begin while the person still speaks.
            works || state.mode == .asking ? .works : .open
        }
        isLit = switch face {
        case .drowsy, .troubled: false
        case .closed: works || state.mode == .speaking
        default: true
        }
        isAlone = state.worksAlone
    }

    /// How loud it is in steps, so that a quiet room moves nothing.
    static func loudness(_ level: Float) -> Double {
        let steps = 4.0
        return (min(1, max(0, (Double(level) - 0.1) / 0.5)) * steps).rounded() / steps
    }
}
