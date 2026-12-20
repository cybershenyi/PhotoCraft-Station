// Private helpers for local proof sheets and native file drags. No global input monitors.
import AppKit
import Foundation

struct Style: Decodable {
    var design: Int?
    var label: String
    var size: Double
    var tilt: Double
    var strength: Double
    var black: Bool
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
    let label = NSAttributedString(string:String(style.label.prefix(90)),attributes:[
        .font:font,.foregroundColor:(style.black ? NSColor.black : NSColor.white).withAlphaComponent(style.strength/100)])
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
        let ink = (style.black ? NSColor.black : NSColor.white).withAlphaComponent(style.strength/100)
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
    var file:URL?
    var tracking=false
    override func acceptsFirstMouse(for event:NSEvent?)->Bool{true}
    override func mouseDown(with event:NSEvent){tracking=true}
    override func mouseUp(with event:NSEvent){
        if tracking,let file {NSWorkspace.shared.activateFileViewerSelecting([file]);NSApp.terminate(nil)}
        tracking=false
    }
    override func mouseDragged(with event:NSEvent){
        guard tracking,let file,let image else{return}
        tracking=false
        let item=NSDraggingItem(pasteboardWriter:file as NSURL)
        item.setDraggingFrame(bounds,contents:image)
        beginDraggingSession(with:[item],event:event,source:self)
    }
    func draggingSession(_ session:NSDraggingSession,sourceOperationMaskFor context:NSDraggingContext)->NSDragOperation{.copy}
    func draggingSession(_ session:NSDraggingSession,endedAt screenPoint:NSPoint,operation:NSDragOperation){
        if !operation.isEmpty {NSApp.terminate(nil)}
    }
}
final class Receipt:NSObject,NSWindowDelegate{
    var panel:NSPanel?
    func windowWillClose(_ notification:Notification){NSApp.terminate(nil)}
    func show(_ path:String){
        let file=URL(fileURLWithPath:path)
        let app=NSApplication.shared
        app.setActivationPolicy(.accessory)
        guard let screen=NSScreen.screens.first(where:{$0.frame.contains(NSEvent.mouseLocation)}) ?? NSScreen.main,
              let src=CGImageSourceCreateWithURL(file as CFURL,nil),
              let thumb=CGImageSourceCreateThumbnailAtIndex(src,0,[kCGImageSourceCreateThumbnailFromImageAlways:true,kCGImageSourceThumbnailMaxPixelSize:400,kCGImageSourceCreateThumbnailWithTransform:true] as CFDictionary) else{return}
        let f=screen.visibleFrame
        let rect=NSRect(x:f.maxX-217,y:f.maxY-248,width:197,height:145)
        let window=NSPanel(contentRect:rect,styleMask:[.titled,.closable,.nonactivatingPanel],backing:.buffered,defer:false)
        panel=window
        window.isReleasedWhenClosed=false
        window.hidesOnDeactivate=false
        window.title="拖走成品 · 点击定位"
        window.isFloatingPanel=true
        window.delegate=self
        let image=FilePreview(frame:NSRect(x:6,y:24,width:185,height:115))
        image.file=file
        image.image=NSImage(cgImage:thumb,size:.zero)
        image.imageScaling = .scaleProportionallyUpOrDown
        window.contentView?.addSubview(image)
        let label=NSTextField(labelWithString:file.lastPathComponent)
        label.frame=NSRect(x:8,y:3,width:181,height:19)
        label.lineBreakMode = .byTruncatingMiddle
        label.alignment = .center
        window.contentView?.addSubview(label)
        window.orderFrontRegardless()
        var idle=0
        Timer.scheduledTimer(withTimeInterval:1,repeats:true){ timer in
            if window.frame.contains(NSEvent.mouseLocation) || image.tracking || NSEvent.pressedMouseButtons != 0 {
                idle=0
            } else {
                idle += 1
            }
            if idle>=12 {timer.invalidate(); NSApp.terminate(nil)}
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
