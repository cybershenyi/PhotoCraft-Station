// macOS Vision bridge. One PNG from stdin, one array of normalized boxes to stdout.
import Foundation
import Vision
import ImageIO
import NaturalLanguage
import CoreText
import CryptoKit

// Only the original file's fingerprint selects a profile. No OCR text is stored in the index.
struct TrainedField: Decodable {
    let x, y, w, h: CGFloat
    let font, color, defaultAlign: String?
    var rect: CGRect { CGRect(x:x,y:y,width:w,height:h) }
}
func localFields(_ image: CGImage?) -> [TrainedField] {
    guard let image=image, let path=ProcessInfo.processInfo.environment["PCS_OCR_ORIGINAL"] else {return []}
    let url=URL(fileURLWithPath:path)
    guard let attrs=try? url.resourceValues(forKeys:[.fileSizeKey,.isRegularFileKey]),
          attrs.isRegularFile==true, let size=attrs.fileSize, size<64*1024*1024,
          let source=CGImageSourceCreateWithURL(url as CFURL,nil),
          let info=CGImageSourceCopyPropertiesAtIndex(source,0,nil) as? [CFString:Any],
          info[kCGImagePropertyPixelWidth] as? Int == image.width,
          info[kCGImagePropertyPixelHeight] as? Int == image.height,
          let raw=try? Data(contentsOf:url,options:.mappedIfSafe) else {return []}
    let key=SHA256.hash(data:raw).map{String(format:"%02x",$0)}.joined()
    let index=URL(fileURLWithPath:CommandLine.arguments[0]).deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("Resources/bigbang-fields.json")
    guard let bytes=try? Data(contentsOf:index),let table=try? JSONSerialization.jsonObject(with:bytes) as? [String:Any],let row=table[key] as? [[String:Any]] else {return []}
    return row.compactMap { dict in
        guard let data=try? JSONSerialization.data(withJSONObject:dict) else{return nil}
        return try? JSONDecoder().decode(TrainedField.self,from:data)
    }
}
func trainedMatch(_ base: Match?, _ fields:[TrainedField], _ image: CGImage?, _ box:CGRect) -> Match? {
    guard let image=image,!fields.isEmpty else{return base}
    let iw=CGFloat(image.width),ih=CGFloat(image.height)
    let b=CGRect(x:box.minX*iw,y:(1-box.maxY)*ih,width:box.width*iw,height:box.height*ih)
    var best:CGFloat=0.35, selected:TrainedField?
    for f in fields {
        let intersection=b.intersection(f.rect)
        if intersection.isNull {continue}
        let score=intersection.width*intersection.height/max(1,b.width*b.height,f.w*f.h)
        if score>best {best=score;selected=f}
    }
    guard let field=selected else{return base}
    let alias=field.font?.lowercased() ?? ""
    let families=[("pf","PingFang SC"),("sf","SF Pro Text"),("wc","WeChat Sans"),("packmi","MiSans"),("packharmony","HarmonyOS Sans SC"),("packhy50","Hanyi-vivo 50S"),("oppo","OPPO Sans 4.0"),("taxroboto","Roboto"),("taxsourcehan","Source Han Sans SC")]
    var font=base?.font ?? "PingFang SC"
    if let family=families.first(where:{alias.hasPrefix($0.0)})?.1,
       (CTFontCopyFamilyName(CTFontCreateWithName(family as CFString,14,nil)) as String).caseInsensitiveCompare(family) == .orderedSame {font=family}
    var ink=base?.rgb ?? [0,0,0]
    if let c=field.color,c.count==7,c.first=="#",let n=UInt32(c.dropFirst(),radix:16) {
        ink=[UInt8(n>>16),UInt8((n>>8)&255),UInt8(n&255)]
    }
    return Match(font:font,weight:base?.weight ?? 400,rgb:ink,px:base?.px ?? b.height,scale:100,x:base?.x ?? b.minX,baseline:base?.baseline ?? b.maxY)
}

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
        // Fit one font size in document pixels. sx and sy only compensate
        // for the different sampling rates of the recognition thumbnail.
        let fit = min(tw * sx / b.width, th * sy / b.height)
        let left = CGFloat(x0) * sx
        let bottom = CGFloat(y1 + 1) * sy - (th * sy - b.height * fit) / 2
        var mask=[UInt8](repeating:0,count:w*h)
        let ok=mask.withUnsafeMutableBytes { storage -> Bool in
            guard let ctx=CGContext(data:storage.baseAddress,width:w,height:h,bitsPerComponent:8,bytesPerRow:w,space:CGColorSpaceCreateDeviceGray(),bitmapInfo:CGImageAlphaInfo.none.rawValue) else{return false}
            ctx.translateBy(x: left / sx, y: CGFloat(h) - bottom / sy)
            ctx.scaleBy(x: fit / sx, y: fit / sy)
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
            best=Match(font:family,weight:weight,rgb:rgb,px:48*fit,scale:100,
                        x:crop.minX + left - b.minX * fit,
                        baseline:crop.minY + bottom + b.minY * fit)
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
        if ProcessInfo.processInfo.environment["PCS_MATCH_FONTS"] != "0" { image=original }
        handler=VNImageRequestHandler(cgImage:original,options:[:])
    }
    let request = VNRecognizeTextRequest()
    request.recognitionLevel = .accurate
    request.recognitionLanguages = ["zh-Hans", "en-US"]
    try handler.perform([request])
    let fields = localFields(image)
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
        return Line(style:trainedMatch(style, fields, image, box),text: text, words: words, confidence: hit.confidence, x: box.minX, y: 1-box.minY, width: box.width, height: box.height)
    }
    FileHandle.standardOutput.write(try JSONEncoder().encode(lines))
} catch {
    exit(1)
}
