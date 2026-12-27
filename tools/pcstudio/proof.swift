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
        defer { drawHint() }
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
    var tracking=false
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
    private let footer = NSView()
    private let close = NSButton(title:"×",target:nil,action:nil)
    private struct Update: Decodable {
        let paths: [String]
        let detail: String
    }
    private var detail = ProcessInfo.processInfo.environment["PCS_DETAIL"] ?? ""
    private var hovering = false
    private var expanded=false
    private var baseRect=NSRect.zero
    private let image=FilePreview()
    private let label=NSTextField(labelWithString:"")
    private let rename=NSButton(title:"改名",target:nil,action:nil)
    private let preview=NSButton(title:"放大",target:nil,action:nil)
    private let finder=NSButton(title:"访达",target:nil,action:nil)
    private var editing=false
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
        let bytes=NSTextField(wrappingLabelWithString:rows.joined(separator:"\n"))
        bytes.font = .systemFont(ofSize:11)
        bytes.alignment = .center
        bytes.textColor = .secondaryLabelColor
        bytes.maximumNumberOfLines = 0
        bytes.toolTip = "\(size) bytes\n" + bytes.stringValue
        bytes.preferredMaxLayoutWidth=width-16
        bytes.frame=NSRect(x:8,y:35,width:width-16,height:max(18,ceil(bytes.fittingSize.height)+2))
        return bytes
    }
    @objc private func dismiss() { panel?.close() }
    private func updateHover(_ point:NSPoint?) {
        let overImage = point.map { image.frame.contains($0) } ?? false
        let overFooter = point.map { footer.frame.contains($0) } ?? false
        hovering = overImage || (overFooter && (hovering || expanded))
        image.showHint = overImage && !image.tracking
        footer.isHidden = !hovering && !expanded
        close.isHidden = footer.isHidden
    }
    @objc func mouseEntered(with event:NSEvent) { updateHover(event.locationInWindow) }
    @objc func mouseMoved(with event:NSEvent) { updateHover(event.locationInWindow) }
    @objc func mouseExited(with event:NSEvent) { updateHover(nil) }
    private func layout(){
        guard let w=panel,let file=image.file else{return}
        let width=w.contentView!.bounds.width
        let bytes=metadata(file,width:width)
        let height = bytes.frame.height+61
        label.frame=NSRect(x:8,y:bytes.frame.maxY+2,width:width-16,height:19)
        let room=NSRect(x:0,y:height,width:width,height:max(1,w.contentView!.bounds.height-height))
        var fit=AVMakeRect(aspectRatio:image.image!.size,insideRect:room)
        fit.origin.y=room.maxY-fit.height
        image.frame=fit
        footer.frame=NSRect(x:0,y:fit.minY-height,width:width,height:height)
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
        rename.title=batch ? (zh ? "全部显示" : "Reveal All") : (zh ? "改名":"Rename")
        preview.title=expanded ? (zh ? "缩小":"Shrink") : (zh ? "放大":"Enlarge")
        footer.viewWithTag(90)?.removeFromSuperview()
        bytes.tag=90
        footer.addSubview(bytes)
        updateHover(w.mouseLocationOutsideOfEventStream)
        finder.isEnabled=true
        finder.title=zh ? "访达" : "Finder"
        finder.toolTip=zh ? "在访达中显示当前文件" : "Show current file in Finder"
        let buttonWidth = min(104, floor((width-20)/3))
        for (offset,button) in [rename,preview,finder].enumerated() {
            button.frame=NSRect(x:(width-buttonWidth)/2+CGFloat(offset-1)*(buttonWidth+3),y:4,width:buttonWidth,height:27)
        }
    }
    @objc func revealCurrent(){
        guard let file=image.file, FileManager.default.fileExists(atPath:file.path) else {
            finder.title=zh ? "已移走" : "Missing"
            finder.isEnabled=false
            return
        }
        NSWorkspace.shared.activateFileViewerSelecting([file])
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
    @objc func changeName(){
        if image.files.count>1 {NSWorkspace.shared.activateFileViewerSelecting(image.files);return}
        exit(42)
    }
    private func anchor()->NSRect?{
        // WindowServer bounds use a top-left origin in logical points.
        guard let windows=CGWindowListCopyWindowInfo([.optionOnScreenOnly,.excludeDesktopElements],kCGNullWindowID) as? [[String:Any]],
              let top=NSScreen.screens.first?.frame.maxY else{return nil}
        return windows.compactMap{ row -> NSRect? in
            guard (row[kCGWindowOwnerPID as String] as? Int32)==getppid(),
                  (row[kCGWindowLayer as String] as? Int)==0,
                  let d=row[kCGWindowBounds as String] as? [String:Any],
                  let b=CGRect(dictionaryRepresentation:d as CFDictionary) else{return nil}
            return NSRect(x:b.minX,y:top-b.maxY,width:b.width,height:b.height)
        }.max{$0.width*$0.height<$1.width*$1.height}
    }
    // Animate only the decoded thumbnail on the compositor. Moving an NSPanel
    // from the main thread every frame stalls when the window server is busy.
    private func flyThumbnail(_ thumb: CGImage, from start: CGPoint, to end: CGRect, on screen: NSScreen, landing: NSPanel) {
        let origin = CGPoint(x: start.x + end.width / 2, y: start.y + end.height / 2)
        let goal = CGPoint(x: end.midX, y: end.midY)
        let lift = min(64, max(0, screen.visibleFrame.maxY - max(origin.y, goal.y) - end.height / 2))
        let frame = CGRect(origin: start, size: end.size).union(end).insetBy(dx: -16, dy: -lift - 16).integral
        let overlay = ReceiptPanel(contentRect: frame, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        overlay.isOpaque = false
        overlay.backgroundColor = .clear
        overlay.ignoresMouseEvents = true
        overlay.hasShadow = false
        overlay.hidesOnDeactivate = false
        overlay.level = .floating
        let view = NSView(frame: CGRect(origin: .zero, size: frame.size))
        overlay.contentView = view
        view.wantsLayer = true
        let card = CALayer()
        card.contents = thumb
        card.contentsGravity = .resizeAspect
        card.contentsScale = screen.backingScaleFactor
        card.bounds = CGRect(origin: .zero, size: end.size)
        card.shadowOpacity = 0.22
        card.shadowRadius = 8
        card.shadowOffset = CGSize(width: 0, height: -3)
        card.shadowPath = CGPath(rect: card.bounds, transform: nil)
        let from = CGPoint(x: origin.x - frame.minX, y: origin.y - frame.minY)
        let to = CGPoint(x: goal.x - frame.minX, y: goal.y - frame.minY)
        card.position = to
        let path = CGMutablePath()
        path.move(to: from)
        path.addCurve(to: to, control1: CGPoint(x: from.x, y: from.y + lift),
                      control2: CGPoint(x: to.x - (to.x - from.x) * 0.35, y: to.y + lift))
        let flight = CAKeyframeAnimation(keyPath: "position")
        flight.path = path
        flight.duration = 0.60
        flight.timingFunction = CAMediaTimingFunction(controlPoints: 0.18, 0.43, 0.32, 1)
        if #available(macOS 12.0, *) {
            let hz = Float(max(1, screen.maximumFramesPerSecond))
            flight.preferredFrameRateRange = CAFrameRateRange(minimum: min(60, hz), maximum: hz, preferred: hz)
        }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        CATransaction.setCompletionBlock {
            landing.orderFrontRegardless()
            overlay.orderOut(nil)
        }
        view.layer?.addSublayer(card)
        card.add(flight, forKey: "receiptFlight")
        overlay.orderFrontRegardless()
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
              let thumb=CGImageSourceCreateThumbnailAtIndex(src,0,[kCGImageSourceCreateThumbnailFromImageAlways:true,kCGImageSourceThumbnailMaxPixelSize:1500,kCGImageSourceCreateThumbnailWithTransform:true] as CFDictionary) else{return}
        let f=screen.visibleFrame
        let bounds=owner ?? f
        let ratio = CGFloat(thumb.width) / CGFloat(max(thumb.height, 1))
        let maxHeight = min(410, max(160, f.height * 0.48))
        let photoHeight = min(maxHeight, max(148, 300 / sqrt(ratio)))
        let width = min(400, max(zh ? 244 : 292, photoHeight * ratio))
        let height = min(f.height-40, min(photoHeight, width / ratio) + 61 + metadata(file,width:width).frame.height)
        let rect = NSRect(origin: bounds.origin, size: NSSize(width: width, height: height))
        let window=ReceiptPanel(contentRect:rect,styleMask:[.borderless,.nonactivatingPanel],backing:.buffered,defer:false)
        panel=window
        window.isReleasedWhenClosed=false
        window.isOpaque=false
        window.backgroundColor = .clear
        window.hasShadow=false
        window.acceptsMouseMovedEvents=true
        window.hidesOnDeactivate=false
        window.becomesKeyOnlyIfNeeded=true
        window.title = zh ? "交付记录" : "Export"
        window.isFloatingPanel=true
        window.delegate=self
        image.file=file
        image.image=NSImage(cgImage:thumb,size:.zero)
        image.imageScaling = .scaleProportionallyUpOrDown
        label.lineBreakMode = .byTruncatingMiddle
        label.alignment = .center
        rename.target=self
        rename.action=#selector(changeName)
        preview.target=self
        preview.action=#selector(toggle)
        finder.target=self
        finder.action=#selector(revealCurrent)
        footer.wantsLayer=true
        footer.layer?.backgroundColor=NSColor.windowBackgroundColor.cgColor
        footer.layer?.cornerRadius=9
        close.isBordered=false
        close.wantsLayer=true
        close.layer?.cornerRadius=10.5
        close.layer?.backgroundColor=NSColor.black.withAlphaComponent(0.65).cgColor
        close.attributedTitle=NSAttributedString(string:"×",attributes:[.foregroundColor:NSColor.white,.font:NSFont.systemFont(ofSize:16)])
        close.setAccessibilityLabel(zh ? "关闭" : "Close")
        close.target=self
        close.action=#selector(dismiss)
        for v in [label,rename,preview,finder] as [NSView]{footer.addSubview(v)}
        for v in [image,footer,close] as [NSView]{window.contentView?.addSubview(v)}
        image.onPress={ [weak self] in self?.updateHover(nil) }
        let area=NSTrackingArea(rect:.zero,options:[.activeAlways,.inVisibleRect,.mouseEnteredAndExited,.mouseMoved,.enabledDuringMouseDrag],owner:self,userInfo:nil)
        window.contentView?.addTrackingArea(area)
        layout()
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
                        self.layout()
                    }
                    continue
                }
                let c=line.split(separator:" ").compactMap{Double($0)}
                guard c.count==3 else{continue}
                DispatchQueue.main.async {
                    window.appearance=NSAppearance(named:c[1]<128 ? .darkAqua : .aqua)
                    self.footer.layer?.backgroundColor=NSColor(srgbRed:c[0]/255,green:c[1]/255,blue:c[2]/255,alpha:1).cgColor
                }
            }
        }
        let size = window.frame.size
        func fit(_ x: CGFloat, _ y: CGFloat) -> NSPoint {
            NSPoint(x:max(f.minX,min(f.maxX-size.width,x)),
                    y:max(f.minY,min(f.maxY-size.height,y)))
        }
        let target = fit(min(f.maxX,bounds.maxX)-size.width-8,
                         min(f.maxY,bounds.maxY)-size.height-70)
        let xy = (ProcessInfo.processInfo.environment["PCS_CANVAS_CENTER"] ?? "")
            .split(separator:" ").compactMap { Double($0) }
        let center = xy.count == 2 ? CGPoint(x:xy[0],y:xy[1]) : CGPoint(x:0.38,y:0.55)
        let start = fit(bounds.minX+bounds.width*center.x-size.width/2,
                        bounds.maxY-bounds.height*center.y-size.height/2)
        let fly = !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        window.setFrameOrigin(target)
        if fly {
            let end = window.convertToScreen(image.convert(AVMakeRect(aspectRatio: CGSize(width: thumb.width, height: thumb.height), insideRect: image.bounds), to: nil))
            let offset = CGPoint(x: start.x + size.width / 2 - end.width / 2, y: start.y + size.height / 2 - end.height / 2)
            flyThumbnail(thumb, from: offset, to: end, on: screen, landing: window)
        } else {
            window.orderFrontRegardless()
        }
        var idle=0
        Timer.scheduledTimer(withTimeInterval:1,repeats:true){ timer in
            if self.editing || self.expanded || self.hovering || self.image.tracking || NSEvent.pressedMouseButtons != 0 {
                idle=0
            } else {
                idle += 1
            }
            if idle>=5 {timer.invalidate(); NSApp.terminate(nil)}
        }
        app.run()
    }
}
if CommandLine.arguments.count==3 && CommandLine.arguments[1]=="--drag"{
    let receipt=Receipt()
    withExtendedLifetime(receipt){receipt.show(CommandLine.arguments[2])}
} else {
    do {try render()} catch {exit(1)}
}
