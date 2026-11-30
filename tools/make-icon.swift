// Renders the Pawse app icon: an orange squircle with the pawprint.fill SF Symbol
// used by the app itself. Writes a 1024x1024 PNG.
//
//   swiftc -O tools/make-icon.swift -o /tmp/make-icon && /tmp/make-icon /tmp/icon.png
//
// See tools/build-icon.sh for the full iconset -> icns pipeline.

import AppKit
import Foundation

let px = 1024
guard let rep = NSBitmapImageRep(
    bitmapDataPlanes: nil,
    pixelsWide: px,
    pixelsHigh: px,
    bitsPerSample: 8,
    samplesPerPixel: 4,
    hasAlpha: true,
    isPlanar: false,
    colorSpaceName: .deviceRGB,
    bytesPerRow: 0,
    bitsPerPixel: 0
) else {
    FileHandle.standardError.write(Data("could not allocate bitmap\n".utf8))
    exit(1)
}
rep.size = NSSize(width: px, height: px)

let out = CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : "icon-1024.png"

NSGraphicsContext.saveGraphicsState()
NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
let ctx = NSGraphicsContext.current!.cgContext
let s = CGFloat(px)

// macOS app-icon grid: the artwork is an 824x824 rounded square centered in a 1024 canvas.
let inset: CGFloat = 100
let art = NSRect(x: inset, y: inset, width: s - 2 * inset, height: s - 2 * inset)
let squircle = NSBezierPath(roundedRect: art, xRadius: art.width * 0.225, yRadius: art.width * 0.225)

NSColor.clear.setFill()
NSRect(x: 0, y: 0, width: s, height: s).fill()

// Soft contact shadow under the squircle.
ctx.saveGState()
let shadow = NSShadow()
shadow.shadowColor = NSColor.black.withAlphaComponent(0.30)
shadow.shadowBlurRadius = 30
shadow.shadowOffset = NSSize(width: 0, height: -12)
shadow.set()
NSColor.white.setFill()
squircle.fill()
ctx.restoreGState()

// Warm orange body, top-lit.
NSGradient(
    starting: NSColor(srgbRed: 1.00, green: 0.760, blue: 0.320, alpha: 1),
    ending: NSColor(srgbRed: 0.925, green: 0.455, blue: 0.020, alpha: 1)
)!.draw(in: squircle, angle: -90)

// Gloss across the upper half.
ctx.saveGState()
squircle.addClip()
NSGradient(
    starting: NSColor.white.withAlphaComponent(0.28),
    ending: NSColor.white.withAlphaComponent(0.0)
)!.draw(in: NSRect(x: art.minX, y: art.midY, width: art.width, height: art.height / 2), angle: -90)
ctx.restoreGState()

// The paw itself.
let config = NSImage.SymbolConfiguration(pointSize: art.width * 0.60, weight: .medium)
    .applying(NSImage.SymbolConfiguration(paletteColors: [NSColor.white.withAlphaComponent(0.97)]))
guard let paw = NSImage(systemSymbolName: "pawprint.fill", accessibilityDescription: nil)?
    .withSymbolConfiguration(config)
else {
    FileHandle.standardError.write(Data("pawprint.fill symbol unavailable\n".utf8))
    exit(1)
}

let size = paw.size
let target = NSRect(
    x: (s - size.width) / 2,
    y: (s - size.height) / 2,
    width: size.width,
    height: size.height
)
ctx.saveGState()
let pawShadow = NSShadow()
pawShadow.shadowColor = NSColor(srgbRed: 0.55, green: 0.24, blue: 0.0, alpha: 0.35)
pawShadow.shadowBlurRadius = 18
pawShadow.shadowOffset = NSSize(width: 0, height: -8)
pawShadow.set()
paw.draw(in: target, from: .zero, operation: .sourceOver, fraction: 1.0, respectFlipped: false, hints: nil)
ctx.restoreGState()

NSGraphicsContext.restoreGraphicsState()

guard let png = rep.representation(using: .png, properties: [:]) else {
    FileHandle.standardError.write(Data("could not encode PNG\n".utf8))
    exit(1)
}
do {
    try png.write(to: URL(fileURLWithPath: out))
} catch {
    FileHandle.standardError.write(Data("could not write \(out): \(error)\n".utf8))
    exit(1)
}
print("wrote \(out) (\(px)x\(px))")
