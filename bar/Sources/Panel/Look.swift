import SwiftUI

/// The colours and sizes of the orb and of what hangs from it. The accent is the teal of Eyeline's icon.
struct Look {
    var ink: Color
    var quiet: Color
    var surface: Color
    /// How much of the pill is `surface`. The rest shows what is behind it, sharp and without glass: live glass costs the
    /// window server work each time that anything behind it changes.
    var cover: Double
    var edge: Color
    var accent: Color
    let onAccent = Color.white

    init(dark: Bool, contrast: Bool, opaque: Bool) {
        ink = dark ? Color(hex: 0xF1F6F7) : Color(hex: 0x0F1F25)
        quiet = contrast ? ink : dark ? Color(hex: 0xBCCACF) : Color(hex: 0x33474F)
        surface = dark ? Color(hex: 0x121E23) : Color(hex: 0xFBFDFD)
        cover = contrast || opaque ? 1 : 0.86
        edge = ink.opacity(contrast ? 0.8 : 0.14)
        accent = dark ? Color(hex: 0x11818D) : Color(hex: 0x0B6B74)
    }

    /// Captions and the field for typing are dark in every setting, as subtitles are.
    static func bubble(contrast: Bool, opaque: Bool) -> Look {
        var look = Look(dark: true, contrast: contrast, opaque: opaque)
        look.surface = Color(hex: 0x0A1215)
        return look
    }

    static let orb: CGFloat = 44
    /// Around the orb inside its window, for its shadow and its second ring.
    static let orbMargin: CGFloat = 8
    /// Around everything else inside its window, for the shadow.
    static let margin: CGFloat = 12
    static let pill: CGFloat = 26
    static let mostPill: CGFloat = 200
    static let card: CGFloat = 320
    static let field: CGFloat = 280
    /// The widest line of a caption.
    static let caption: CGFloat = 400
    /// Between two things that hang from the orb. The pill touches it.
    static let gap: CGFloat = 8
    /// The most that can hang from it: the pill, a question of full length and a caption.
    static let mostHanging: CGFloat = 560
}

extension Color {
    init(hex: UInt32) { self.init(cgColor: CGColor.hex(hex)) }
}

extension CGColor {
    static func hex(_ hex: UInt32, _ alpha: CGFloat = 1) -> CGColor {
        CGColor(srgbRed: CGFloat(hex >> 16) / 255, green: CGFloat(hex >> 8 & 0xFF) / 255, blue: CGFloat(hex & 0xFF) / 255, alpha: alpha)
    }
}
