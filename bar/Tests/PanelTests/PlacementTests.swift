import CoreGraphics
import Testing
@testable import Panel

private let size: CGFloat = 44
/// A laptop with a menu bar and a Dock of 70 points, and a larger screen to the right of it.
private let laptop = CGRect(x: 0, y: 70, width: 1512, height: 874)
private let large = CGRect(x: 1512, y: -200, width: 2560, height: 1415)

@Test func opensAtTheTopCentreOfTheScreenWithThePointer() {
    #expect(Placement.open(size, left: nil, areas: [laptop, large], pointerArea: laptop) == CGRect(x: 734, y: 892, width: 44, height: 44))
    #expect(Placement.open(size, left: nil, areas: [laptop, large], pointerArea: large) == CGRect(x: 2770, y: 1163, width: 44, height: 44))
}

@Test func opensWhereItWasLeft() {
    let left = CGPoint(x: 1700, y: 900)
    #expect(Placement.open(size, left: left, areas: [laptop, large], pointerArea: laptop).origin == left)
}

@Test func comesBackWhenItsScreenIsGone() {
    let orb = Placement.open(size, left: CGPoint(x: 2500, y: 900), areas: [laptop], pointerArea: laptop)
    #expect(orb == Placement.home(size, in: laptop))
}

@Test func comesBackWhenOnlyAPartCanBeSeen() {
    let orb = Placement.open(size, left: CGPoint(x: 1490, y: 60), areas: [laptop], pointerArea: laptop)
    #expect(orb.origin == CGPoint(x: 1468, y: 70))
}

@Test(arguments: [CGPoint(x: -500, y: 5000), CGPoint(x: 9000, y: -9000), CGPoint(x: 700, y: 300)])
func staysInsideTheScreen(origin: CGPoint) {
    #expect(laptop.contains(Placement.keep(CGRect(origin: origin, size: CGSize(width: size, height: size)), inside: laptop)))
}

@Test(arguments: [
    (CGPoint(x: 734, y: 892), true), (CGPoint(x: 0, y: 900), true), (CGPoint(x: 1468, y: 892), true),
    (CGPoint(x: 734, y: 70), false), (CGPoint(x: 0, y: 70), false), (CGPoint(x: 1468, y: 90), false),
])
func whatHangsFromItIsSeenWhole(origin: CGPoint, down: Bool) {
    let orb = CGRect(origin: origin, size: CGSize(width: size, height: size))
    #expect(Placement.hangsDown(orb, most: Look.mostHanging, in: laptop) == down)
    let pill = Placement.hang(CGSize(width: 90, height: 26), from: orb, after: orb, gap: 0, down: down, in: laptop)
    let caption = Placement.hang(CGSize(width: 432, height: 54), from: orb, after: pill, gap: 8, down: down, in: laptop)
    for thing in [pill, caption] {
        #expect(laptop.contains(thing))
        #expect(!thing.intersects(orb))
    }
    #expect(!pill.intersects(caption))
    #expect(down ? caption.maxY < pill.minY : caption.minY > pill.maxY)
}
