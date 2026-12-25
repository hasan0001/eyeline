import AppKit
import BarCore
import Metal
import QuartzCore
import SwiftUI
import Testing
@testable import Panel

/// Draws views without a window on the screen, glass included: Core Animation's own renderer draws them into a texture.
@MainActor enum Offscreen {
    private final class SharpWindow: NSPanel {
        override var backingScaleFactor: CGFloat { 2 }
    }

    static func window(_ view: NSView, _ size: CGSize, _ appearance: NSAppearance.Name = .aqua) -> NSWindow {
        _ = NSApplication.shared
        let window = SharpWindow(contentRect: CGRect(origin: .zero, size: size), styleMask: [.borderless, .nonactivatingPanel],
                                 backing: .buffered, defer: false)
        window.appearance = NSAppearance(named: appearance)
        window.isOpaque = false
        window.backgroundColor = .clear
        window.contentView = view
        view.frame = CGRect(origin: .zero, size: size)
        view.layoutSubtreeIfNeeded()
        return window
    }

    static func image(_ view: some View, _ size: CGSize, _ appearance: NSAppearance.Name = .aqua,
                      wait: Duration = .milliseconds(120)) async throws -> CGImage {
        try await image(NSHostingView(rootView: view), size, appearance, wait: wait)
    }

    static func image(_ view: NSView, _ size: CGSize, _ appearance: NSAppearance.Name = .aqua,
                      wait: Duration = .milliseconds(120)) async throws -> CGImage {
        let window = window(view, size, appearance)
        try await Task.sleep(for: wait)
        view.layoutSubtreeIfNeeded()
        defer { window.close() }
        return try image(of: #require(view.layer), size)
    }

    private static func image(of layer: CALayer, _ size: CGSize) throws -> CGImage {
        let width = Int(size.width * 2), height = Int(size.height * 2)
        let device = try #require(MTLCreateSystemDefaultDevice())
        let format = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .bgra8Unorm, width: width, height: height, mipmapped: false)
        format.usage = [.renderTarget, .shaderRead]
        format.storageMode = .shared
        let texture = try #require(device.makeTexture(descriptor: format))
        let queue = try #require(device.makeCommandQueue())
        let sRGB = try #require(CGColorSpace(name: CGColorSpace.sRGB))
        let renderer = CARenderer(mtlTexture: texture, options: [kCARendererMetalCommandQueue: queue, kCARendererColorSpace: sRGB])

        let root = CALayer(), scaled = CALayer()
        root.frame = CGRect(x: 0, y: 0, width: width, height: height)
        scaled.anchorPoint = .zero
        scaled.bounds = CGRect(origin: .zero, size: size)
        scaled.setAffineTransform(CGAffineTransform(scaleX: 2, y: 2))
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        layer.frame = CGRect(origin: .zero, size: size)
        scaled.addSublayer(layer)
        root.addSublayer(scaled)
        CATransaction.commit()
        CATransaction.flush()

        renderer.layer = root
        renderer.bounds = root.bounds
        RunLoop.main.run(until: .now + 0.02)
        for _ in 0..<2 {
            renderer.beginFrame(atTime: CACurrentMediaTime(), timeStamp: nil)
            renderer.addUpdate(renderer.bounds)
            renderer.render()
            renderer.endFrame()
            RunLoop.main.run(until: .now + 0.02)
        }
        let last = try #require(queue.makeCommandBuffer())
        last.commit()
        last.waitUntilCompleted()

        var pixels = [UInt8](repeating: 0, count: width * height * 4)
        texture.getBytes(&pixels, bytesPerRow: width * 4, from: MTLRegionMake2D(0, 0, width, height), mipmapLevel: 0)
        let info = CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue
        let upsideDown = try #require(CGContext(data: &pixels, width: width, height: height, bitsPerComponent: 8,
                                                bytesPerRow: width * 4, space: sRGB, bitmapInfo: info)?.makeImage())
        let context = try #require(CGContext(data: nil, width: width, height: height, bitsPerComponent: 8,
                                             bytesPerRow: width * 4, space: sRGB, bitmapInfo: info))
        context.concatenate(CGAffineTransform(a: 1, b: 0, c: 0, d: -1, tx: 0, ty: CGFloat(height)))
        context.draw(upsideDown, in: CGRect(x: 0, y: 0, width: width, height: height))
        return try #require(context.makeImage())
    }

    /// How many pictures a second Core Animation asks for once `change` is over, on a screen that can show 144 of them.
    static func pictures(of view: NSView, in seconds: Double = 2, after change: () async throws -> Void) async throws -> Double {
        let size = view.frame.size
        let format = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .bgra8Unorm, width: Int(size.width), height: Int(size.height), mipmapped: false)
        format.usage = [.renderTarget, .shaderRead]
        let renderer = CARenderer(mtlTexture: try #require(MTLCreateSystemDefaultDevice()?.makeTexture(descriptor: format)))
        // Layers that nobody draws yet do not keep their animations.
        (renderer.layer, renderer.bounds) = (view.layer, CGRect(origin: .zero, size: size))
        CATransaction.flush()
        try await change()
        CATransaction.flush()
        var (now, count) = (CACurrentMediaTime(), 0.0)
        let end = now + seconds
        while now < end {
            renderer.beginFrame(atTime: now, timeStamp: nil)
            renderer.addUpdate(renderer.bounds)
            renderer.render()
            let next = renderer.nextFrameTime()
            renderer.endFrame()
            guard next < end else { break }
            count += 1
            now = max(next, now + 1 / 144)
        }
        return count / seconds
    }
}
