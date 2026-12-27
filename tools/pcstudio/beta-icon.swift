// Create a separate iconset from the production artwork at packaging time.
import AppKit
let args = CommandLine.arguments
let source = NSImage(contentsOfFile: args[1])!
let folder = URL(fileURLWithPath: args[2])
try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
for size in [16, 32, 128, 256, 512] {
    for scale in [1, 2] {
        let n = size * scale
        let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: n, pixelsHigh: n,
            bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
            colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
        NSGraphicsContext.saveGraphicsState()
        let ctx = NSGraphicsContext(bitmapImageRep: bitmap)!
        NSGraphicsContext.current = ctx
        ctx.imageInterpolation = .high
        let w = CGFloat(n)
        source.draw(in: NSRect(x: 0, y: 0, width: w, height: w))
        let h = round(w * (n <= 32 ? 0.35 : 0.24))
        let width = min(w,round(h * 2.48))
        let box = NSRect(x: w-width, y: round(w * 0.045), width: width, height: h)
        NSColor(srgbRed: 1, green: 0.73, blue: 0.12, alpha: 1).setFill()
        NSBezierPath(roundedRect: box, xRadius: h*0.25, yRadius: h*0.25).fill()
        let text = NSAttributedString(string: "BETA", attributes: [
            .font: NSFont.systemFont(ofSize: h*0.78, weight: .heavy),
            .foregroundColor: NSColor.black])
        let sz = text.size()
        text.draw(at: NSPoint(x: box.midX-sz.width/2, y: box.midY-sz.height/2))
        NSGraphicsContext.restoreGraphicsState()
        let name = "icon_\(size)x\(size)" + (scale == 2 ? "@2x" : "") + ".png"
        try bitmap.representation(using: .png, properties: [:])!.write(to: folder.appendingPathComponent(name))
    }
}
