// macOS Vision bridge. One PNG from stdin, one array of normalized boxes to stdout.
import Foundation
import Vision
import ImageIO
import NaturalLanguage
import CoreText
struct Match: Encodable {
    let font: String
    let weight: Int
    let rgb: [UInt8]
    let px, scale, x, baseline: CGFloat
}
// Compare the visible strokes with Core Text's rasterization on this Mac.
// No bitmap or prediction leaves the recognizer process.
func match(_ image: CGImage, _ text: String, _ box: CGRect) -> Match? {
    let iw = CGFloat(image.width), ih = CGFloat(image.height)
    let crop = CGRect(x: box.minX*iw, y:(1-box.maxY)*ih, width:box.width*iw, height:box.height*ih).integral
    guard text.count <= 90, crop.width > 4, crop.height > 5, let part = image.cropping(to:crop) else { return nil }
    let w = min(512, part.width), h = min(72,part.height)
    var pixels = [UInt8](repeating:0,count:w*h*4)
    let ready = pixels.withUnsafeMutableBytes { storage -> Bool in
        guard let ctx = CGContext(data:storage.baseAddress,width:w,height:h,bitsPerComponent:8,bytesPerRow:w*4,space:CGColorSpaceCreateDeviceRGB(),bitmapInfo:CGImageAlphaInfo.premultipliedLast.rawValue) else {return false}
        ctx.setFillColor(gray:1,alpha:1)
        ctx.fill(CGRect(x:0,y:0,width:w,height:h))
        ctx.draw(part,in:CGRect(x:0,y:0,width:w,height:h))
        return true
    }
    guard ready else{return nil}
    var edge = [[UInt8]](repeating:[],count:3)
    for x in 0..<w {
        for k in 0..<3 {edge[k].append(pixels[x*4+k]);edge[k].append(pixels[((h-1)*w+x)*4+k])}
    }
    let bg = edge.map {Int($0.sorted()[$0.count/2])}
    var delta = [Int](repeating:0,count:w*h)
    for i in 0..<(w*h) {
        for c in 0..<3 {delta[i] += abs(Int(pixels[i*4+c])-bg[c])}
    }
    let peak = delta.sorted()[delta.count*98/100]
    guard peak>56 else{return nil}
    var x0=w, x1=0, y0=h, y1=0, sums=[Int](repeating:0,count:3), count=0
    for i in delta.indices where delta[i]>peak*4/10 {
        x0=min(x0,i%w);x1=max(x1,i%w);y0=min(y0,i/w);y1=max(y1,i/w)
        if delta[i]>=peak{
            for c in 0..<3 {sums[c] += Int(pixels[i*4+c])}
            count+=1
        }
    }
    guard x1>x0,y1>y0,count>0 else{return nil}
    let rgb=sums.map {UInt8($0/count)}
    let sx=CGFloat(part.width)/CGFloat(w), sy=CGFloat(part.height)/CGFloat(h)
    let tw=CGFloat(x1-x0+1), th=CGFloat(y1-y0+1)
    let chinese=text.unicodeScalars.contains {$0.value>=0x3000}
    let fonts:[(String,String,Int)] = chinese ?
      [("PingFangSC-Regular","PingFang SC",400),("PingFangSC-Medium","PingFang SC",500),("PingFangSC-Semibold","PingFang SC",600),("SongtiSC-Regular","Songti SC",400),("STHeitiSC-Light","Heiti SC",300)] :
      [("HelveticaNeue","Helvetica Neue",400),("HelveticaNeue-Medium","Helvetica Neue",500),("HelveticaNeue-Bold","Helvetica Neue",700),("ArialMT","Arial",400),("TimesNewRomanPSMT","Times New Roman",400)]
    var best:Match?, score=Double.infinity
    for (ps,family,weight) in fonts {
        let font=CTFontCreateWithName(ps as CFString,48,nil)
        let line=CTLineCreateWithAttributedString(NSAttributedString(string:text,attributes:[
          NSAttributedString.Key(kCTFontAttributeName as String):font,
          NSAttributedString.Key(kCTForegroundColorAttributeName as String):CGColor(gray:1,alpha:1)]))
        let b=CTLineGetBoundsWithOptions(line,[.useGlyphPathBounds])
        guard b.width>0,b.height>0,b.width.isFinite,b.height.isFinite else{continue}
        let scale=tw*sx*b.height/(th*sy*b.width)
        guard scale>0.35,scale<2.5 else{continue}
        var mask=[UInt8](repeating:0,count:w*h)
        let ok=mask.withUnsafeMutableBytes { storage -> Bool in
            guard let ctx=CGContext(data:storage.baseAddress,width:w,height:h,bitsPerComponent:8,bytesPerRow:w,space:CGColorSpaceCreateDeviceGray(),bitmapInfo:CGImageAlphaInfo.none.rawValue) else{return false}
            ctx.translateBy(x:CGFloat(x0),y:CGFloat(h-1-y1))
            ctx.scaleBy(x:tw/b.width,y:th/b.height)
            ctx.textPosition=CGPoint(x:-b.minX,y:-b.minY)
            CTLineDraw(line,ctx)
            return true
        }
        if !ok {continue}
        var error=0
        for i in mask.indices {error+=abs(Int(mask[i])-min(255,delta[i]*255/peak))}
        let distance=Double(error)/Double(w*h*255)+0.15*abs(log(Double(scale)))
        if distance<score {
            score=distance
            best=Match(font:family,weight:weight,rgb:rgb,px:48*th*sy/b.height,scale:100*scale,
                        x:crop.minX+sx*(CGFloat(x0)-b.minX*tw/b.width),
                        baseline:crop.minY+sy*(CGFloat(y1+1)+b.minY*th/b.height))
        }
    }
    return best
}


struct Line: Encodable {
    let style: Match?
    let text: String
    let words: [String]
    let confidence: Float
    let x, y, width, height: CGFloat
}
do {
    let handler: VNImageRequestHandler
    var image: CGImage?
    if CommandLine.arguments.count == 2 {
        let options = [kCGImageSourceCreateThumbnailFromImageAlways:true,
                       kCGImageSourceCreateThumbnailWithTransform:true,
                       kCGImageSourceThumbnailMaxPixelSize:1800] as CFDictionary
        let url = URL(fileURLWithPath:CommandLine.arguments[1])
        guard let src = CGImageSourceCreateWithURL(url as CFURL, nil),
              let thumb = CGImageSourceCreateThumbnailAtIndex(src,0,options) else { exit(2) }
        handler = VNImageRequestHandler(cgImage:thumb, options:[:])
    } else {
        let data=FileHandle.standardInput.readDataToEndOfFile() as CFData
        guard let src=CGImageSourceCreateWithData(data,nil),let original=CGImageSourceCreateImageAtIndex(src,0,nil) else{exit(2)}
        image=original
        handler=VNImageRequestHandler(cgImage:original,options:[:])
    }
    let request = VNRecognizeTextRequest()
    request.recognitionLevel = .accurate
    request.recognitionLanguages = ["zh-Hans", "en-US"]
    try handler.perform([request])
    let lines = (request.results ?? []).enumerated().compactMap { index, observation -> Line? in
        guard let hit = observation.topCandidates(1).first else { return nil }
        let box = observation.boundingBox
        let tokenizer = NLTokenizer(unit: .word)
        let text = hit.string
        tokenizer.string = text
        var words:[String] = []
        var offset = text.startIndex
        tokenizer.enumerateTokens(in: text.startIndex..<text.endIndex) { range, _ in
            if offset < range.lowerBound { words.append(String(text[offset..<range.lowerBound])) }
            words.append(String(text[range]))
            offset = range.upperBound
            return true
        }
        if offset < text.endIndex { words.append(String(text[offset...])) }
        let style=index<100 ? image.flatMap {match($0,text,box)} : nil
        return Line(style:style,text: text, words: words, confidence: hit.confidence, x: box.minX, y: 1-box.minY, width: box.width, height: box.height)
    }
    FileHandle.standardOutput.write(try JSONEncoder().encode(lines))
} catch {
    exit(1)
}
