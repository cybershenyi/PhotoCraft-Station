// Private helpers for local proof sheets and native file drags. No global input monitors.
import AppKit
import QuartzCore
import AVFoundation
import Foundation

struct Style: Decodable {
    var design: Int?
    var label: String
    var size: Double
    var tilt: Double
    var strength: Double
    var black: Bool
    var ink: [UInt8]?
    var pattern: Int
    var spacing: Double
}

func render() throws {
    let style = try JSONDecoder().decode(Style.self, from: FileHandle.standardInput.readDataToEndOfFile())
    let args = CommandLine.arguments
    guard args.count == 3, let width = Int(args[1]), let height = Int(args[2]),
          (1...8192).contains(width), (1...8192).contains(height),
          let buf = NSBitmapImageRep(bitmapDataPlanes:nil, pixelsWide: width, pixelsHigh:height,
                                     bitsPerSample:8, samplesPerPixel:4, hasAlpha:true, isPlanar:false,
                                     colorSpaceName:.deviceRGB, bytesPerRow:0,bitsPerPixel:0),
          let context = NSGraphicsContext(bitmapImageRep:buf) else {exit(2)}
    let w=Double(width), h=Double(height), axis=min(w,h)
    let font = NSFont.systemFont(ofSize:max(3,axis * style.size / 100),weight:.semibold)
    var color = style.black ? NSColor.black : NSColor.white
    if let rgb = style.ink, rgb.count == 3 {
        color = NSColor(srgbRed: CGFloat(rgb[0])/255, green: CGFloat(rgb[1])/255, blue: CGFloat(rgb[2])/255, alpha: 1)
    }
    let ink = color.withAlphaComponent(style.strength/100)
    let label = NSAttributedString(string:String(style.label.prefix(90)),attributes:[
        .font:font,.foregroundColor:ink])
    let text = label.size()
    let u = font.pointSize
    let design = style.design ?? 0
    let rect = CGSize(width:text.width + (design == 0 ? 0 : (design == 2 ? 2.6 : 1.5)*u),
                      height:text.height + (design == 0 ? 0 : (design == 7 ? 1.55 : 0.85)*u))
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = context
    let cg = context.cgContext
    cg.clear(CGRect(x:0,y:0,width:w,height:h))
    let fit = min(1,0.92*w/max(1,rect.width),0.9*h/max(1,rect.height))
    func stamp(_ x:Double,_ y:Double,_ angle:Double) {
        cg.saveGState()
        cg.translateBy(x:x,y:y)
        cg.rotate(by:angle * .pi/180)
        cg.scaleBy(x:fit,y:fit)

        cg.setStrokeColor(ink.cgColor)
        cg.setFillColor(ink.cgColor)
        cg.setLineWidth(0.06*u)
        cg.setLineCap(.round)
        let x = rect.width/2 - 0.1*u, y = rect.height/2 - 0.1*u
        let box = CGRect(x:-x,y:-y,width:2*x,height:2*y)
        func line(_ a:Double,_ b:Double,_ c:Double,_ d:Double) {
            cg.move(to:CGPoint(x:a,y:b))
            cg.addLine(to:CGPoint(x:c,y:d))
            cg.strokePath()
        }
        switch design {
        case 1:
            for sign in [-1.0,1.0] { line(-x,y*sign,x,y*sign) }
        case 2:
            cg.addArc(center:CGPoint(x:-x+0.6*u,y:0),radius:0.47*u,startAngle:0.9,endAngle:5.38,clockwise:false)
            cg.addQuadCurve(to:CGPoint(x:-x+0.89*u,y:0.37*u),control:CGPoint(x:-x+0.3*u,y:0))
            cg.fillPath()
            line(-x+1.15*u,0.1*u,-x+1.15*u,0.5*u)
            line(-x+0.95*u,0.3*u,-x+1.35*u,0.3*u)
        case 3:
            for offset in [0.0,0.19] {
                for n in 0...80 {
                    let t=Double(n)/80
                    let p=CGPoint(x:(2*t-1)*x,y:-y+u*(0.08+offset+0.07*sin(10*Double.pi*t)))
                    if n==0 {cg.move(to:p)} else {cg.addLine(to:p)}
                }
                cg.strokePath()
            }
        case 4:
            cg.setLineDash(phase:0,lengths:[0.18*u,0.11*u])
            cg.addPath(CGPath(roundedRect:box,cornerWidth:0.22*u,cornerHeight:0.22*u,transform:nil))
            cg.strokePath()
            line(x-0.4*u,-y,x-0.4*u,y)
        case 5:
            for a in [-1.0,1.0] {for b in [-1.0,1.0] {
                line(a*x,b*y,a*(x-0.45*u),b*y)
                line(a*x,b*y,a*x,b*(y-0.45*u))
            }}
        case 6:
            cg.strokeEllipse(in:box)
            cg.fillEllipse(in:CGRect(x:-0.14*u,y:y-0.14*u,width:0.28*u,height:0.28*u))
        case 7:
            cg.stroke(box)
            line(-x,-0.28*u,x,-0.28*u)
            let note=NSAttributedString(string:"仅供教学模拟",attributes:[.font:NSFont.systemFont(ofSize:u*0.46),.foregroundColor:ink])
            note.draw(at:NSPoint(x:-note.size().width/2,y:-0.86*u))
        default: break
        }
        label.draw(at:NSPoint(x:-text.width/2+(design==2 ? 0.53*u : 0),y:-text.height/2+(design==7 ? 0.44*u : 0)))
        cg.restoreGState()
    }
    switch style.pattern {
    case 1: stamp(w/2,h/2,style.tilt)
    case 2: stamp(w-rect.width*fit/2-axis*0.035,rect.height*fit/2+axis*0.035,0)
    default:
        let xStep=max(5,rect.width*fit+axis*style.spacing/100)
        let yStep=max(6,rect.height*fit*1.6+axis*style.spacing/100)
        let angle=style.tilt * .pi/180
        let sw=w*abs(cos(angle))+h*abs(sin(angle))
        let sh=h*abs(cos(angle))+w*abs(sin(angle))
        cg.translateBy(x:w/2,y:h/2)
        cg.rotate(by:angle)
        let m=Int(ceil(sw / xStep / 2))+1, n=Int(ceil(sh / yStep / 2))+1
        for row in -n...n {
            let shift = row % 2 == 0 ? 0.0 : 0.5
            for col in -m...m { stamp(xStep*(Double(col)+shift),yStep*Double(row),0) }
        }
    }
    NSGraphicsContext.restoreGraphicsState()
    guard let out=buf.representation(using:.png,properties:[:]) else { exit(1) }
    FileHandle.standardOutput.write(out)
}

final class FilePreview: NSImageView, NSDraggingSource {
    var showHint = false { didSet { if oldValue != showHint { needsDisplay=true } } }
    var hint = ""
    var onPress: (() -> Void)?
    override func resetCursorRects() {
        super.resetCursorRects()
        addCursorRect(bounds, cursor: .openHand)
    }
    private func drawHighlight() {
        guard showHint || tracking, bounds.width > 6, bounds.height > 6 else { return }
        let accent = NSColor.controlAccentColor
        let edge = NSBezierPath(rect: bounds.insetBy(dx: 1.5, dy: 1.5))
        accent.withAlphaComponent(tracking ? 0.20 : 0.055).setFill()
        edge.fill()
        NSColor.white.withAlphaComponent(0.85).setStroke()
        edge.lineWidth = 3
        edge.stroke()
        accent.setStroke()
        edge.lineWidth = tracking ? 3 : 2
        edge.stroke()
    }
    private func drawHint() {
        guard showHint, !tracking, bounds.height >= 32 else { return }
        let text = NSAttributedString(string:hint, attributes:[
            .font:NSFont.systemFont(ofSize:12,weight:.medium), .foregroundColor:NSColor.white])
        let size = text.size()
        let width = ceil(size.width)+38
        guard bounds.width >= width+4 else { return }
        let rect = NSRect(x:floor(bounds.midX-width/2),y:isFlipped ? bounds.height-34 : 8,width:width,height:26)
        NSColor.black.withAlphaComponent(0.74).setFill()
        NSBezierPath(roundedRect:rect,xRadius:13,yRadius:13).fill()
        NSColor.white.setFill()
        for i in 0..<6 {
            NSBezierPath(ovalIn:NSRect(x:rect.minX+10+CGFloat(i%2)*4,
                y:rect.midY-5+CGFloat(i/2)*4,width:2,height:2)).fill()
        }
        text.draw(at:NSPoint(x:rect.minX+25,y:floor(rect.midY-size.height/2)))
    }
    var file:URL?
    var paths = (try? JSONDecoder().decode([String].self,from:Data((ProcessInfo.processInfo.environment["PCS_FILES"] ?? "[]").utf8))) ?? []
    var files:[URL] {
        if paths.isEmpty {return file.map{[$0]} ?? []}
        return paths.filter{ FileManager.default.fileExists(atPath:$0) }.map{URL(fileURLWithPath:$0)}
    }
    // Cache at most two small back cards. Dragging still uses the complete file list.
    func refreshBacks(){backs=makeBacks();needsDisplay=true}
    private lazy var backs:[NSImage] = makeBacks()
    private func makeBacks()->[NSImage]{ files.dropLast().suffix(2).compactMap { url in
        guard let src = CGImageSourceCreateWithURL(url as CFURL,nil),
              let cg = CGImageSourceCreateThumbnailAtIndex(src,0,[
                kCGImageSourceCreateThumbnailFromImageAlways:true,
                kCGImageSourceThumbnailMaxPixelSize:640,
                kCGImageSourceCreateThumbnailWithTransform:true] as CFDictionary) else { return nil }
        return NSImage(cgImage:cg,size:.zero)
    }
    }
    override func draw(_ dirtyRect:NSRect) {
        // Extend the clip below the image so only the top corners are rounded.
        let clip = bounds.union(bounds.offsetBy(dx: 0, dy: isFlipped ? 8 : -8))
        NSBezierPath(roundedRect:clip, xRadius:8, yRadius:8).addClip()
        defer { drawHighlight(); drawHint() }
        guard let image, !backs.isEmpty else { super.draw(dirtyRect); return }
        let offset:CGFloat = backs.count == 1 ? 14 : 10
        let margin = offset * CGFloat(backs.count)
        let room = bounds.insetBy(dx:margin/2+4,dy:margin/2+4)
        let front = AVMakeRect(aspectRatio:image.size,insideRect:room)
        for (i,card) in (backs+[image]).enumerated() {
            let shift = margin/2 - CGFloat(i)*offset
            let rect = front.offsetBy(dx:shift,dy:isFlipped ? -shift : shift)
            NSGraphicsContext.saveGraphicsState()
            let shadow=NSShadow()
            shadow.shadowBlurRadius=4
            shadow.shadowOffset=NSSize(width:0,height:-1)
            shadow.shadowColor=NSColor.black.withAlphaComponent(0.38)
            shadow.set()
            NSColor.windowBackgroundColor.setFill()
            NSBezierPath(roundedRect:rect.insetBy(dx:-2,dy:-2),xRadius:4,yRadius:4).fill()
            NSGraphicsContext.restoreGraphicsState()
            let fit=AVMakeRect(aspectRatio:card.size,insideRect:rect)
            card.draw(in:fit,from:.zero,operation:.sourceOver,fraction:1,respectFlipped:true,hints:nil)

        }
    }
    var tracking=false { didSet { if tracking != oldValue { needsDisplay = true } } }
    override func acceptsFirstMouse(for event:NSEvent?)->Bool{true}
    override var needsPanelToBecomeKey:Bool{false}
    override func shouldDelayWindowOrdering(for event:NSEvent)->Bool{true}
    override func mouseDown(with event:NSEvent){
        NSApp.preventWindowOrdering()
        tracking=true
        NSCursor.closedHand.set()
        onPress?()
        needsDisplay=true
    }
    override func mouseUp(with event:NSEvent){
        if tracking,!files.isEmpty {NSWorkspace.shared.activateFileViewerSelecting(files);NSApp.terminate(nil)}
        tracking=false
        needsDisplay=true
    }
    override func mouseDragged(with event:NSEvent){
        guard tracking,!files.isEmpty,let image else{return}
        tracking=false
        NSApp.preventWindowOrdering()
        let items=files.reversed().enumerated().map { index,url in
            let item=NSDraggingItem(pasteboardWriter:url as NSURL)
            let shift=CGFloat(min(3,index))*4
            item.setDraggingFrame(AVMakeRect(aspectRatio:image.size,insideRect:bounds).offsetBy(dx:shift,dy:shift),contents:index==0 ? image : NSWorkspace.shared.icon(forFile:url.path))
            return item
        }
        let session=beginDraggingSession(with:items,event:event,source:self)
        session.draggingFormation = .stack
        let marker=NSPasteboard.PasteboardType("local.photocraft.station.export-receipt")
        session.draggingPasteboard.addTypes([marker],owner:nil)
        session.draggingPasteboard.setString(String(getppid()),forType:marker)
    }
    func draggingSession(_ session:NSDraggingSession,sourceOperationMaskFor context:NSDraggingContext)->NSDragOperation{.copy}
    func draggingSession(_ session:NSDraggingSession,endedAt screenPoint:NSPoint,operation:NSDragOperation){
        if !operation.isEmpty {NSApp.terminate(nil)}
    }
}
// Both the animation and the receipt must leave shortcut routing in the editor.
final class ReceiptPanel: NSPanel {
    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }
}

final class Receipt:NSObject,NSWindowDelegate{
    var panel:NSPanel?
    func windowWillClose(_ notification:Notification){NSApp.terminate(nil)}
    private let cardBackground = NSView()
    private let footer = NSView()
    private let close = NSButton(title:"×",target:nil,action:nil)
    private struct Update: Decodable {
        let paths: [String]
        let detail: String
        let motion: Motion?
    }
    private var detail = ProcessInfo.processInfo.environment["PCS_DETAIL"] ?? ""
    private var hovering = false
    private var expanded=false
    private var baseRect=NSRect.zero
    private let image=FilePreview()
    private let label=NSTextField(labelWithString:"")
    private let preview=NSButton(title:"放大",target:nil,action:nil)
    private let finder=NSButton(title:"访达",target:nil,action:nil)
    private let zh=ProcessInfo.processInfo.environment["PCS_ZH"] != "0"
    private func metadata(_ file:URL, width:CGFloat) -> NSTextField {
        let size=Int64((try? file.resourceValues(forKeys:[.fileSizeKey]).fileSize) ?? 0)
        // Read the exported file, never the resized preview or the source document.
        let source = CGImageSourceCreateWithURL(file as CFURL,nil)
        let props = source.flatMap { CGImageSourceCopyPropertiesAtIndex($0,0,nil) as? [CFString:Any] } ?? [:]
        func number(_ key:CFString) -> Double? {
            guard let n = (props[key] as? NSNumber)?.doubleValue, n.isFinite, n > 0 else { return nil }
            return n
        }
        let missing = zh ? "未记录" : "Not recorded"
        var rows = [String]()
        if let x = number(kCGImagePropertyPixelWidth), let y = number(kCGImagePropertyPixelHeight) {
            rows.append("\(Int(x)) × \(Int(y)) px")
        }
        func density(_ n: Double) -> String {
            // PNG stores integer pixels per metre, so 300 ppi may read back as 299.9994.
            abs(n.rounded()-n) < 0.013 ? String(format:"%.0f",n) : String(format:"%.2f",n)
        }
        let x = number(kCGImagePropertyDPIWidth).map(density)
        let y = number(kCGImagePropertyDPIHeight).map(density)
        let resolution: String
        switch (x, y) {
        case (nil, nil): resolution = missing
        case let (horizontal?, vertical?) where horizontal == vertical: resolution = horizontal + " ppi"
        default: resolution = "\(x ?? "—") × \(y ?? "—") ppi"
        }
        rows.append((zh ? "分辨率  " : "Resolution  ") + resolution)
        var parts = detail.components(separatedBy:" · ").filter { !$0.isEmpty }
        var format = parts.isEmpty ? file.pathExtension.uppercased() : parts.removeFirst()
        if format == "PNG" { format = "PNG 无损" }
        if format.hasPrefix("JPEG "), let quality = Int(format.dropFirst(5)) {
            parts.insert("画质 \(quality)%", at:0)
            format = "JPEG"
        }
        if !zh { format = format.replacingOccurrences(of:"PNG 无损",with:"Lossless PNG")
            .replacingOccurrences(of:"WebP 无损",with:"Lossless WebP") }
        let fileSize = ByteCountFormatter.string(fromByteCount:size,countStyle:.file)
        rows.append(fileSize + "  ·  " + format)
        if let quality = parts.first, quality.hasPrefix("画质 ") {
            rows.append(zh ? quality : quality.replacingOccurrences(of:"画质 ",with:"Quality "))
            parts.removeFirst()
        }
        var color = [String]()
        if let model = props[kCGImagePropertyColorModel] as? String { color.append(model) }
        if let depth = number(kCGImagePropertyDepth) { color.append("\(Int(depth)) bit") }
        if !color.isEmpty { rows.append(color.joined(separator:" · ")) }
        if let profile = props[kCGImagePropertyProfileName] as? String, !profile.isEmpty {
            parts.removeAll { $0 == "sRGB" }
            rows.append(profile)
        }
        rows += parts.map { zh ? $0 : $0.replacingOccurrences(of:"无个人元数据",with:"No personal metadata")
                .replacingOccurrences(of:"液化已存入 .pcraft",with:"Liquify saved to .pcraft")
                .replacingOccurrences(of:"已导出 ([0-9]+) 个文件",with:"$1 files exported",options:.regularExpression) }
        let font = NSFont.systemFont(ofSize:9.5)
        var lines = [String]()
        for row in rows {
            if let last = lines.last {
                let combined = last + " · " + row
                if (combined as NSString).size(withAttributes:[.font:font]).width <= width-24 {
                    lines[lines.count-1] = combined
                    continue
                }
            }
            lines.append(row)
        }
        let bytes=NSTextField(wrappingLabelWithString:lines.joined(separator:"\n"))
        bytes.font = font
        bytes.alignment = .center
        bytes.textColor = .labelColor
        bytes.maximumNumberOfLines = 0
        bytes.toolTip = "\(size) bytes\n" + rows.joined(separator:"\n")
        bytes.preferredMaxLayoutWidth=width-16
        let available = NSSize(width: width-16, height: .greatestFiniteMagnitude)
        let measured = bytes.cell?.cellSize(forBounds: NSRect(origin: .zero, size: available)) ?? bytes.fittingSize
        bytes.frame=NSRect(x:8,y:35,width:width-16,height:max(14,ceil(measured.height)+1))
        return bytes
    }
    @objc private func dismiss() { panel?.close() }
    private func updateHover(_ point:NSPoint?) {
        let overImage = point.map { image.frame.contains($0) } ?? false
        let overFooter = point.map { footer.frame.contains($0) } ?? false
        hovering = overImage || overFooter
        if hovering { restoreReceipt() }
        image.showHint = overImage && !image.tracking
        // Keep file information visible even when the pointer stays on the canvas.
        close.isHidden = !hovering && !expanded
    }
    @objc func mouseEntered(with event:NSEvent) { updateHover(event.locationInWindow) }
    @objc func mouseMoved(with event:NSEvent) { updateHover(event.locationInWindow) }
    @objc func mouseExited(with event:NSEvent) { updateHover(nil) }
    private func layout(){
        guard let w=panel,let file=image.file else{return}
        let room = w.contentView!.bounds
        let aspect = image.image!.size
        // Reflow metadata at the visible image width, including when a new
        // export changes orientation or the preview is enlarged.
        var width = room.width
        var bytes = metadata(file, width:width)
        for _ in 0..<3 {
            let available = max(1, room.height - bytes.frame.height - 61)
            let fitted = round(available * aspect.width / max(1, aspect.height))
            let next = min(width, max(164, fitted))
            if next == width { break }
            width = next
            bytes = metadata(file, width:width)
        }
        let height = bytes.frame.height + 61
        let photoHeight = max(1, min(room.height - height, round(width * aspect.height / max(1, aspect.width))))
        let fit = NSRect(x:floor((room.width-width)/2), y:room.maxY-photoHeight, width:width, height:photoHeight)
        label.frame=NSRect(x:8,y:bytes.frame.maxY+2,width:width-16,height:19)
        image.frame=fit
        footer.frame=NSRect(x:fit.minX,y:fit.minY-height,width:width,height:height)
        cardBackground.frame = fit.union(footer.frame)
        w.invalidateShadow()
        close.frame=NSRect(x:fit.maxX-25,y:fit.maxY-25,width:21,height:21)
        w.invalidateCursorRects(for:image)
        let files=image.files
        let zh=ProcessInfo.processInfo.environment["PCS_ZH"] != "0"
        let batch=files.count>1
        let title=zh ? "共 \(files.count) 张 · 拖动全部" : "Drag all \(files.count) files"
        label.stringValue=batch ? title : file.lastPathComponent
        label.toolTip=files.map{$0.path}.joined(separator:"\n")
        image.hint=batch ? (zh ? "拖出全部" : "Drag all") : (zh ? "按住拖出" : "Drag file")
        image.setAccessibilityLabel(label.stringValue + " " + image.hint)
        preview.title=expanded ? (zh ? "缩小":"Shrink") : (zh ? "放大":"Enlarge")
        footer.viewWithTag(90)?.removeFromSuperview()
        bytes.tag=90
        footer.addSubview(bytes)
        updateHover(w.mouseLocationOutsideOfEventStream)
        finder.isEnabled=true
        finder.title=zh ? "访达" : "Finder"
        finder.toolTip=batch ? (zh ? "在访达中显示全部文件" : "Show all files in Finder")
                             : (zh ? "在访达中显示当前文件" : "Show current file in Finder")
        let buttonWidth = min(104, floor((width-24)/2))
        for (offset,button) in [preview,finder].enumerated() {
            button.frame=NSRect(x:floor(width/2)-buttonWidth-3+CGFloat(offset)*(buttonWidth+6),y:4,width:buttonWidth,height:27)
        }
    }
    @objc func revealCurrent(){
        let files = image.files
        guard !files.isEmpty else {
            finder.title=zh ? "已移走" : "Missing"
            finder.isEnabled=false
            return
        }
        NSWorkspace.shared.activateFileViewerSelecting(files)
    }
    @objc func toggle(){
        guard let window=panel, let screen=window.screen else{return}
        expanded.toggle()
        if expanded {baseRect=window.frame}
        let f=screen.visibleFrame
        let size=NSSize(width:min(720,f.width*0.7),height:min(740,f.height*0.8))
        let big=NSRect(x:max(f.minX,baseRect.maxX-size.width),y:max(f.minY,baseRect.maxY-size.height),width:size.width,height:size.height)
        window.setFrame(expanded ? big:baseRect,display:true)
        layout()
    }
    private func anchor()->NSRect?{
        // WindowServer bounds use a top-left origin in logical points.
        guard let windows=CGWindowListCopyWindowInfo([.optionOnScreenOnly,.excludeDesktopElements],kCGNullWindowID) as? [[String:Any]],
              let top=NSScreen.screens.first?.frame.maxY else{return nil}
        return windows.compactMap{ row -> NSRect? in
            guard (row[kCGWindowOwnerPID as String] as? NSNumber)?.int32Value==getppid(),
                  (row[kCGWindowLayer as String] as? Int)==0,
                  let d=row[kCGWindowBounds as String] as? [String:Any],
                  let b=CGRect(dictionaryRepresentation:d as CFDictionary), b.width>=320, b.height>=220 else{return nil}
            return NSRect(x:b.minX,y:top-b.maxY,width:b.width,height:b.height)
        }.max{$0.width*$0.height<$1.width*$1.height}
    }
    private func place(_ panel:NSPanel, in editor:CGRect, on screen:NSScreen) {
        let room = editor.intersection(screen.visibleFrame)
        guard !room.isEmpty else {return}
        if expanded { expanded=false; panel.setFrame(baseRect,display:false) }
        guard let size = image.image?.size, let file = image.file else { return }
        let ratio = size.width / max(size.height, 1)
        let maxHeight = min(410, max(160, screen.visibleFrame.height * 0.48))
        let photoHeight = min(maxHeight, max(148, 300 / sqrt(ratio)))
        let w = min(room.width - 16, 400, max(164, round(photoHeight * ratio)))
        guard w > 16 else { return }
        let h = min(room.height - 16, round(min(photoHeight, w / ratio)) + 61 + metadata(file, width:w).frame.height)
        guard h > 0 else { return }
        panel.setFrame(CGRect(x:room.maxX-w-8,y:max(room.minY+8,room.maxY-h-70),width:w,height:h),display:false)
        layout()
    }
    private struct Motion: Decodable {
        let page: [CGFloat]?
        let archive: Bool
        let slot: [CGFloat]?

        func rect(_ values: [CGFloat]?, in bounds: CGRect) -> CGRect? {
            guard let v = values, v.count == 4, v.allSatisfy({ $0.isFinite }),
                  v[2] > 0, v[3] > 0 else { return nil }
            return CGRect(x: bounds.minX + bounds.width * v[0], y: bounds.maxY - bounds.height * (v[1] + v[3]),
                          width: bounds.width * v[2], height: bounds.height * v[3])
        }
    }
    private var idle = 0
    private var fadeTimer: Timer?
    private func restoreReceipt() {
        idle = 0
        fadeTimer?.invalidate()
        fadeTimer = nil
        if let panel, panel.alphaValue != 1 { panel.alphaValue = 1 }
    }
    private func fadeReceipt() {
        guard let panel, fadeTimer == nil else { return }
        let start = CACurrentMediaTime()
        let duration = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion ? 0.24 : 1.15
        let timer = Timer(timeInterval: 1.0/60.0, repeats: true) { [weak self, weak panel] timer in
            guard let self, let panel, self.fadeTimer === timer else { timer.invalidate(); return }
            if self.hovering || self.expanded || self.image.tracking || NSEvent.pressedMouseButtons != 0 {
                self.restoreReceipt()
                return
            }
            let t = min(1, (CACurrentMediaTime() - start) / duration)
            panel.alphaValue = 1 - t*t*(3 - 2*t)
            if t >= 1 {
                timer.invalidate()
                self.fadeTimer = nil
                panel.close()
            }
        }
        fadeTimer = timer
        RunLoop.main.add(timer, forMode: .common)
    }
    private var generation = 0
    private var activeOverlay: ReceiptPanel?

    // Both thumbnails share a clock and a source, including when the receipt is reused.
    private func present(_ thumb: CGImage, motion: Motion?, landing: NSPanel?, bounds: CGRect, screen: NSScreen) {
        generation += 1
        let current = generation
        activeOverlay?.orderOut(nil)
        activeOverlay = nil
        restoreReceipt()
        let finish = {
            if let window = landing {
                guard self.generation == current else { return }
                window.orderFrontRegardless()
                self.updateHover(window.mouseLocationOutsideOfEventStream)
            } else { NSApp.terminate(nil) }
        }
        guard let motion, !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion else { finish(); return }
        let aspect = CGSize(width: thumb.width, height: thumb.height)
        let source = motion.rect(motion.page, in: bounds) ?? bounds.insetBy(dx: bounds.width * 0.25, dy: bounds.height * 0.22)
        let start = AVMakeRect(aspectRatio: aspect, insideRect: source)
        let paired = motion.archive && landing != nil
        let duration = paired ? 1.02 : 0.92
        var targets: [(CGRect, Bool)] = []
        if motion.archive {
            let visible = bounds.intersection(screen.visibleFrame)
            let fallback = CGRect(x:visible.minX+8,y:visible.minY+36,width:46,height:46)
            let slot = motion.rect(motion.slot,in:bounds).flatMap { r in
                visible.contains(r) && r.midX < bounds.midX && r.midY < bounds.midY ? r : nil
            } ?? fallback
            targets.append((AVMakeRect(aspectRatio: aspect, insideRect: slot), true))
        }
        if let window = landing {
            let fit = AVMakeRect(aspectRatio: aspect, insideRect: image.bounds)
            targets.append((window.convertToScreen(image.convert(fit, to: nil)), false))
        }
        let frame = targets.reduce(start) { $0.union($1.0) }.insetBy(dx: -128, dy: -160).intersection(bounds).intersection(screen.frame).integral
        guard !frame.isEmpty, !targets.isEmpty else { finish(); return }
        let overlay = ReceiptPanel(contentRect: frame, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        overlay.isOpaque = false
        overlay.backgroundColor = .clear
        overlay.ignoresMouseEvents = true
        overlay.hasShadow = false
        overlay.level = .floating
        let view = NSView(frame: CGRect(origin: .zero, size: frame.size))
        overlay.contentView = view
        overlay.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        overlay.hidesOnDeactivate = false
        activeOverlay = overlay
        let stage = CALayer()
        view.layer = stage
        view.wantsLayer = true
        let origin = CGPoint(x:start.midX-frame.minX, y:start.midY-frame.minY)
        let rise = min(52, max(18, start.height * 0.075))
        let cards = targets.map { end, archive -> (CALayer, CGPoint, CGFloat, CGFloat) in
            let card = CALayer()
            card.contents = thumb
            card.contentsGravity = .resizeAspect
            card.bounds = CGRect(origin:.zero, size:start.size)
            card.shadowOpacity = 0.46
            card.shadowRadius = 18
            card.shadowOffset = CGSize(width:0, height:-10)
            card.shadowPath = CGPath(rect:card.bounds,transform:nil)
            card.position = origin
            stage.addSublayer(card)
            let goal = CGPoint(x:end.midX-frame.minX, y:end.midY-frame.minY)
            return (card, goal, end.width/start.width, paired ? (archive ? -1 : 1) : 0)
        }
        // Commit the source frame before starting the clock, including on cold launches.
        landing?.orderOut(nil)
        overlay.orderFrontRegardless()
        overlay.displayIfNeeded()
        CATransaction.flush()
        // Submit both paths together. The compositor interpolates between the
        // source, lifted pose and landing even if the app's main thread is busy.
        let peak = Float(max(60, screen.maximumFramesPerSecond))
        let easeUp = CAMediaTimingFunction(controlPoints: 0.18, 0.78, 0.38, 1)
        let easeAway = CAMediaTimingFunction(controlPoints: 0.32, 0, 0.25, 1)
        func track(_ key: String, _ values: [Any]) -> CAKeyframeAnimation {
            let animation = CAKeyframeAnimation(keyPath: key)
            animation.values = values
            animation.duration = duration
            animation.keyTimes = [0, 0.27, 1]
            animation.timingFunctions = [easeUp, easeAway]
            return animation
        }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        CATransaction.setCompletionBlock {
            guard self.generation == current else { return }
            finish()
            overlay.orderOut(nil)
            self.activeOverlay = nil
        }
        for (card, goal, finalScale, side) in cards {
            let lifted = CGPoint(x: origin.x + side * min(26, start.width * 0.055), y: origin.y + rise)
            let flight = CAAnimationGroup()
            flight.duration = duration
            flight.animations = [
                track("position", [NSValue(point: origin), NSValue(point: lifted), NSValue(point: goal)]),
                track("transform.scale", [1.0, 1.075, finalScale]),
                track("transform.rotation.z", [0.0, side * 0.035, 0.0])
            ]
            if #available(macOS 12, *) {
                flight.preferredFrameRateRange = CAFrameRateRange(minimum: 60, maximum: peak, preferred: peak)
            }
            card.position = goal
            card.setAffineTransform(CGAffineTransform(scaleX: finalScale, y: finalScale))
            card.add(flight, forKey: "receipt.flight")
        }
        CATransaction.commit()
    }

    func show(_ path:String){
        let file=URL(fileURLWithPath:path)
        let app=NSApplication.shared
        // Keep keyboard shortcuts in the editor throughout the receipt animation.
        app.setActivationPolicy(.prohibited)
        let owner=anchor()
        guard let screen=NSScreen.screens.max(by:{ a,b in
            func area(_ s:NSScreen)->CGFloat{
                let r=s.frame.intersection(owner ?? NSRect(origin:NSEvent.mouseLocation,size:CGSize(width:1,height:1)))
                return r.width*r.height
            }
            return area(a)<area(b)
        }),let src=CGImageSourceCreateWithURL(file as CFURL,nil),
              let thumb=CGImageSourceCreateThumbnailAtIndex(src,0,[kCGImageSourceCreateThumbnailFromImageIfAbsent:true,kCGImageSourceThumbnailMaxPixelSize:1500,kCGImageSourceCreateThumbnailWithTransform:true] as CFDictionary) else{return}
        // Without a host window, keep a static receipt near the pointer. Never
        // substitute the display corners for the editor's destination points.
        let bounds=owner ?? CGRect(x:NSEvent.mouseLocation.x-220,y:NSEvent.mouseLocation.y-240,width:440,height:480)
        let hasEditor = owner != nil
        let motion = ProcessInfo.processInfo.environment["PCS_MOTION"].flatMap {
            try? JSONDecoder().decode(Motion.self, from: Data($0.utf8))
        }
        if CommandLine.arguments[1] == "--archive" {
            guard hasEditor, motion?.archive == true, !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion else { return }
            DispatchQueue.main.async { self.present(thumb, motion: motion, landing: nil, bounds: bounds, screen: screen) }
            app.run()
            return
        }
        let rect = NSRect(origin:bounds.origin, size:NSSize(width:300, height:400))
        let window=ReceiptPanel(contentRect:rect,styleMask:[.borderless,.nonactivatingPanel],backing:.buffered,defer:false)
        panel=window
        window.isReleasedWhenClosed=false
        window.isOpaque=false
        window.backgroundColor = .clear
        window.hasShadow=true
        window.acceptsMouseMovedEvents=true
        window.hidesOnDeactivate=false
        window.becomesKeyOnlyIfNeeded=true
        window.title = zh ? "交付记录" : "Export"
        window.isFloatingPanel=true
        window.delegate=self
        image.file=file
        image.refreshBacks()
        image.image=NSImage(cgImage:thumb,size:.zero)
        image.imageScaling = .scaleProportionallyUpOrDown
        label.font = .systemFont(ofSize:10.5,weight:.medium)
        label.lineBreakMode = .byTruncatingMiddle
        label.alignment = .center
        preview.target=self
        preview.action=#selector(toggle)
        finder.target=self
        finder.action=#selector(revealCurrent)
        cardBackground.wantsLayer = true
        cardBackground.layer?.cornerRadius = 8
        cardBackground.layer?.backgroundColor = NSColor.windowBackgroundColor.cgColor
        close.isBordered=false
        close.wantsLayer=true
        close.layer?.cornerRadius=10.5
        close.layer?.backgroundColor=NSColor.black.withAlphaComponent(0.65).cgColor
        close.attributedTitle=NSAttributedString(string:"×",attributes:[.foregroundColor:NSColor.white,.font:NSFont.systemFont(ofSize:16)])
        close.setAccessibilityLabel(zh ? "关闭" : "Close")
        close.target=self
        close.action=#selector(dismiss)
        for v in [label,preview,finder] as [NSView]{footer.addSubview(v)}
        for v in [cardBackground,image,footer,close] as [NSView]{window.contentView?.addSubview(v)}
        image.onPress={ [weak self] in self?.updateHover(nil) }
        let area=NSTrackingArea(rect:.zero,options:[.activeAlways,.inVisibleRect,.mouseEnteredAndExited,.mouseMoved,.enabledDuringMouseDrag],owner:self,userInfo:nil)
        window.contentView?.addTrackingArea(area)
        DispatchQueue.global(qos:.utility).async {
            while let line=readLine(){
                let data = Data(line.utf8)
                let update = try? JSONDecoder().decode(Update.self,from:data)
                if let paths = update?.paths ?? (try? JSONDecoder().decode([String].self,from:data)), let last=paths.last,
                   let source=CGImageSourceCreateWithURL(URL(fileURLWithPath:last) as CFURL,nil),
                   let thumb=CGImageSourceCreateThumbnailAtIndex(source,0,[kCGImageSourceCreateThumbnailFromImageAlways:true,kCGImageSourceThumbnailMaxPixelSize:1500,kCGImageSourceCreateThumbnailWithTransform:true] as CFDictionary){
                    DispatchQueue.main.async {
                        self.detail = update?.detail ?? ""
                        self.image.paths=paths
                        self.image.file=URL(fileURLWithPath:last)
                        self.image.image=NSImage(cgImage:thumb,size:.zero)
                        self.image.refreshBacks()
                        let liveEditor = self.anchor()
                        let owner = liveEditor ?? bounds
                        let display = NSScreen.screens.first(where: { $0.frame.contains(CGPoint(x: owner.midX, y: owner.midY)) }) ?? screen
                        self.place(window,in:owner,on:display)
                        self.present(thumb, motion: liveEditor == nil ? nil : update?.motion, landing: window, bounds: owner, screen: display)
                    }
                    continue
                }
                let c=line.split(separator:" ").compactMap{Double($0)}
                guard c.count==3 else{continue}
                DispatchQueue.main.async {
                    window.appearance=NSAppearance(named:c[1]<128 ? .darkAqua : .aqua)
                    let background = NSColor(srgbRed:c[0]/255,green:c[1]/255,blue:c[2]/255,alpha:1).cgColor
                    self.cardBackground.layer?.backgroundColor = background
                }
            }
        }
        DispatchQueue.main.async {
            let host = self.anchor() ?? owner
            let area = host ?? bounds
            self.place(window,in:area,on:screen)
            self.present(thumb,motion:host == nil ? nil : motion,landing:window,bounds:area,screen:screen)
        }
        Timer.scheduledTimer(withTimeInterval:1,repeats:true){ timer in
            if self.expanded || self.hovering || self.image.tracking || NSEvent.pressedMouseButtons != 0 {
                self.idle=0
            } else {
                self.idle += 1
            }
            if self.idle>=5 { self.fadeReceipt() }
        }
        app.run()
    }
}
if CommandLine.arguments.count==3 && ["--drag","--archive"].contains(CommandLine.arguments[1]){
    let receipt=Receipt()
    withExtendedLifetime(receipt){receipt.show(CommandLine.arguments[2])}
} else {
    do {try render()} catch {exit(1)}
}
