// macOS Vision bridge. One PNG from stdin, one array of normalized boxes to stdout.
import Foundation
import Vision
import ImageIO
import NaturalLanguage
import CoreText
import CryptoKit

// Exact matches use the file fingerprint. Layout matches are labelled as guesses. No OCR text is stored in the index.
struct TrainedField: Decodable {
    let x, y, w, h: CGFloat
    let font, color, defaultAlign: String?
    let kind, system: String?
    var rect: CGRect { CGRect(x:x,y:y,width:w,height:h) }
}
let geometry = (ProcessInfo.processInfo.environment["PCS_OCR_GEOMETRY"] ?? "").split(separator:",").compactMap {Int($0)}
let ox = CGFloat(geometry.count == 4 ? geometry[0] : 0)
let oy = CGFloat(geometry.count == 4 ? geometry[1] : 0)
var sourceLabel = "本机拟合"
var inferredLayout = false
func inputBox(_ image:CGImage,_ box:CGRect)->CGRect {
    let iw=CGFloat(image.width),ih=CGFloat(image.height)
    return CGRect(x:ox+box.minX*iw,y:oy+(1-box.maxY)*ih,width:box.width*iw,height:box.height*ih)
}
// Same pixel centres as readPsdTrainingKey in Pitu. Downsampling the entire
// image with an interpolating filter changes the fingerprint at every edge.
func pixelProfile(_ image:CGImage, _ regions:[String:[TrainedField]]) -> [TrainedField] {
    let w=image.width, h=image.height, prefix="\(image.width)x\(image.height):"
    guard regions.keys.contains(where:{$0.hasPrefix(prefix)}), w>0, h>0, w<=20_000_000/h,
          let space=CGColorSpace(name:CGColorSpace.sRGB),
          let ctx=CGContext(data:nil,width:w,height:h,bitsPerComponent:8,bytesPerRow:w*4,space:space,
                            bitmapInfo:CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue),
          let pixels=ctx.data?.assumingMemoryBound(to:UInt8.self) else{return []}
    ctx.setBlendMode(.copy)
    ctx.draw(image,in:CGRect(x:0,y:0,width:w,height:h))
    var samples=[UInt8]()
    samples.reserveCapacity(96*96*4)
    for y in 0..<96 {
        let row=((2*y+1)*h/192)*w
        for x in 0..<96 {
            let offset=(row+(2*x+1)*w/192)*4
            let alpha=Int(pixels[offset+3])
            for c in 0..<3 {
                let n=Int(pixels[offset+c])
                samples.append(UInt8(clamping:alpha==0 ? 0 : (n*255+alpha/2)/alpha))
            }
            samples.append(UInt8(alpha))
        }
    }
    let key=prefix+SHA256.hash(data:Data(samples)).map{String(format:"%02x",$0)}.joined()
    return regions[key] ?? []
}

func textKind(_ text:String) -> String {
    let t=text.precomposedStringWithCompatibilityMapping
    let han=t.range(of:#"\p{Han}"#,options:.regularExpression) != nil
    let latin=t.range(of:"[a-zA-Z]",options:.regularExpression) != nil
    let digits=t.contains(where:{$0.isNumber})
    if han{return latin || digits ? "mixed" : "han"}
    if digits && t.range(of:#"^[\d()\s/,.:%*+¥$−–—-]+$"#,options:.regularExpression) != nil{return "number"}
    return latin ? "latin" : ""
}

func localFields(_ image: CGImage?,_ observations:[VNRecognizedTextObservation]) -> [TrainedField] {
    guard let image=image else{return []}
    let index=URL(fileURLWithPath:CommandLine.arguments[0]).deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("Resources/bigbang-fields.json")
    func read(_ url:URL)->[String:[TrainedField]] {
        guard let bytes=try? Data(contentsOf:url) else{return [:]}
        return (try? JSONDecoder().decode([String:[TrainedField]].self,from:bytes)) ?? [:]
    }
    var table=read(index)
    if let path=ProcessInfo.processInfo.environment["PCS_OCR_FIELDS"] {
        table.merge(read(URL(fileURLWithPath:path))) { builtIn, imported in imported + builtIn }
    }
    let regions=read(index.deletingLastPathComponent().appendingPathComponent("bigbang-regions.json"))
    let width=geometry.count==4 ? geometry[2] : image.width
    let height=geometry.count==4 ? geometry[3] : image.height
    var hints=[TrainedField]()
    if width==image.width && height==image.height {hints=pixelProfile(image,regions)}
    if !hints.isEmpty {sourceLabel="像素样本命中"}
    if let path=ProcessInfo.processInfo.environment["PCS_OCR_ORIGINAL"] {
        let url=URL(fileURLWithPath:path)
        if let attrs=try? url.resourceValues(forKeys:[.fileSizeKey,.isRegularFileKey]),
           attrs.isRegularFile==true, let size=attrs.fileSize,size<64*1024*1024,
           let source=CGImageSourceCreateWithURL(url as CFURL,nil),
           let info=CGImageSourceCopyPropertiesAtIndex(source,0,nil) as? [CFString:Any],
           info[kCGImagePropertyPixelWidth] as? Int == (geometry.count==4 ? geometry[2]:image.width),
           info[kCGImagePropertyPixelHeight] as? Int == (geometry.count==4 ? geometry[3]:image.height),
           let raw=try? Data(contentsOf:url,options:.mappedIfSafe) {
            let key=SHA256.hash(data:raw).map{String(format:"%02x",$0)}.joined()
            if hints.isEmpty && height>0 && width<=20_000_000/height &&
                regions.keys.contains(where:{$0.hasPrefix("\(width)x\(height):")}),
               let full=CGImageSourceCreateImageAtIndex(source,0,nil) {
                hints=pixelProfile(full,regions)
            }
            if let row=table[key]{sourceLabel="训练样本命中";return row+hints}
        }
    }
    if !hints.isEmpty {sourceLabel="像素样本命中";return hints}
    // Different file encoding or revised content: require multiple distinct
    // field locations and a clear lead. Never import a template's text.
    let boxes=observations.prefix(80).map{inputBox(image,$0.boundingBox)}
    guard boxes.count>=6 else{return []}
    var scores=[(Int,String)]()
    for (key,row) in table {
        var hits=Set<Int>()
        for b in boxes {
            for (i,f) in row.enumerated() where abs(f.rect.midY-b.midY)<0.42*b.height &&
                min(abs(f.x-b.minX),abs(f.rect.maxX-b.maxX))<0.6*b.height &&
                f.w>b.width*0.65 && f.w<b.width*1.55 && f.h>b.height*0.55 && f.h<b.height*1.55 {
                hits.insert(i);break
            }
        }
        scores.append((hits.count,key))
    }
    scores.sort { $0.0 == $1.0 ? $0.1 < $1.1 : $0.0 > $1.0 }
    guard let top=scores.first,top.0>=5,top.0*2>=boxes.count,let first=table[top.1] else{return []}
    inferredLayout=true
    sourceLabel="版式推测 · 请核对"
    let peers = scores.dropFirst().prefix { $0.0 >= top.0 - 1 }.compactMap { table[$0.1] }
    if peers.isEmpty { return first }
    // Close templates need not agree on the whole page. Accept only fields
    // whose geometry, font face and alignment agree across every contender.
    return first.filter { field in
        guard let font = field.font, !font.isEmpty else {return false}
        return peers.allSatisfy { row in
            let nearby = row.filter { other in
                let area = field.rect.intersection(other.rect)
                return !area.isNull && area.width * area.height >= 0.75 * max(field.w * field.h,other.w * other.h)
            }
            return !nearby.isEmpty && nearby.allSatisfy {
                $0.font == font && $0.defaultAlign == field.defaultAlign
            }
        }
    }
}
func trainedMatch(_ base: Match?, _ fields:[TrainedField], _ image: CGImage?, _ box:CGRect,_ text:String) -> Match? {
    guard let image=image,!fields.isEmpty else{return base}
    let b=inputBox(image,box)
    let kind=textKind(text)
    // Layout guesses require stronger overlap than fingerprint matches.
    var best:CGFloat = 0.35
    var selected:TrainedField?
    for f in fields {
        let intersection=b.intersection(f.rect)
        if intersection.isNull {continue}
        let area=intersection.width*intersection.height
        if let trained=f.kind {
            guard kind==trained,area/max(1,b.width*b.height+f.w*f.h-area)>=0.5 else{continue}
        }
        let score=area/max(1,b.width*b.height,f.w*f.h)
        if inferredLayout {
            // Vision adds more vertical padding around large centered titles.
            let height = geometry.count == 4 ? geometry[3] : image.height
            let centeredTitle = f.defaultAlign == "center" && b.height > CGFloat(height)*0.034
                && abs(b.midX-f.rect.midX) < b.height*0.15
            guard score > (centeredTitle ? 0.50 : 0.60) else {continue}
        }
        if score>best {best=score;selected=f}
    }
    guard let field=selected else{return base}
    var fallback = base
    fallback?.align = field.defaultAlign
    let alias=field.font?.lowercased() ?? ""
    let families=[("sfdisplay","SF Pro Display"),("sf","SF Pro Text"),("pf","PingFang SC"),("modpfdisplay","mod的苹方+display"),("modpftext","mod的苹方+text"),("modpf","PingFang SC"),("wc","WeChat Sans Std"),("packmi","MiSans"),("packharmony","HarmonyOS Sans SC"),("packhy50","Hanyi-vivo 50S"),("packvivo","vivo Sans SC VF"),("packhonor","HONOR Sans VF CN"),("helv","Helvetica"),("hntext","Helvetica Neue"),("tbbd","Alibaba Sans 102 v1 TaoBao"),("oppo","OPPO Sans 4.0"),("taxroboto","Roboto"),("taxsourcehan","Source Han Sans SC"),("taxinter","Inter"),("binancenova","Binance Nova"),("alibill","AlibabaSans102 V2 Num_Alipay"),("campdin","DIN Alternate")]
    let weight:Int
    if alias.contains("semi")||alias.hasSuffix("600"){weight=600}
    else if alias=="tbbd"||alias.contains("bold")||alias.hasSuffix("700"){weight=700}
    else if alias=="alibill"||alias.contains("medium")||alias.hasSuffix("500"){weight=500}
    else if alias.contains("light"){weight=300}
    else if alias.hasSuffix("350"){weight=350}
    else {weight=400}
    guard let preferred=families.first(where:{alias.hasPrefix($0.0)})?.1 else{return fallback}
    let alternatives=["Hanyi-vivo 50S":["Hanyi-vivo"],"WeChat Sans Std":["WeChat Sans"],"vivo Sans SC VF":["vivo Sans"],"HONOR Sans VF CN":["HONOR Sans"],"AlibabaSans102 V2 Num_Alipay":["AlibabaSans102 V2 Num_Alipay Md"]]
    let family=([preferred]+(alternatives[preferred] ?? [])).first(where:{available.contains($0)}) ?? preferred
    guard available.contains(family) else{
        var result=fallback;result?.source="缺少 "+family+" · 本机拟合";return result
    }
    let traits=[kCTFontWeightTrait:weight>=700 ? 0.4 : weight>=600 ? 0.3 : weight>=500 ? 0.23 : weight<400 ? -0.4 : 0.0]
    let descriptor=CTFontDescriptorCreateWithAttributes([kCTFontFamilyNameAttribute:family,kCTFontTraitsAttribute:traits] as CFDictionary)
    let selectedFont:CTFont
    if alias.hasPrefix("packhy50") && postScriptNames.contains("Hanyi-vivo-50S") {
        selectedFont=CTFontCreateWithName("Hanyi-vivo-50S" as CFString,48,nil)
    } else {
        selectedFont=CTFontCreateWithFontDescriptor(descriptor,48,nil)
    }
    guard var result=match(image,text,box,preferred:(CTFontCopyPostScriptName(selectedFont) as String,family,weight)) else{return fallback}
    result.align = field.defaultAlign
    result.source=field.kind == nil ? sourceLabel : "像素样本命中"
    var ink=result.rgb
    if sourceLabel=="训练样本命中",let c=field.color,c.count==7,c.first=="#",let n=UInt32(c.dropFirst(),radix:16) {
        ink=[UInt8(n>>16),UInt8((n>>8)&255),UInt8(n&255)]
    }
    result.rgb=ink
    return result
}

let postScriptNames=Set(CTFontManagerCopyAvailablePostScriptNames() as? [String] ?? [])
let available=Set(CTFontManagerCopyAvailableFontFamilyNames() as? [String] ?? [])
struct Match: Encodable {
    var wide_date = false
    let font: String
    let weight: Int
    var rgb: [UInt8]
    var align: String? = nil
    var fitError=Double(1)
    var source="本机拟合"
    let px, scale, x, baseline: CGFloat
}
// Compare the visible strokes with Core Text's rasterization on this Mac.
// No bitmap or prediction leaves the recognizer process.
func fieldParts(_ text: String) -> (String,String)? {
    guard let colon = text.firstIndex(where: { $0 == "：" || $0 == ":" }) else {return nil}
    let title = text[..<colon].filter { !$0.isWhitespace }
    let value = text[text.index(after:colon)...].trimmingCharacters(in:.whitespaces)
    // A date or weekday prefix can contain letters even when the first colon belongs to a time.
    if text.range(of:#"(?:^|\s|上午|下午|晚上|凌晨|中午|早上|日|[一二三四五六天])(?:[01]?\d|2[0-3])[:：][0-5]\d"#,options:.regularExpression).map({ $0.contains(colon) }) == true { return nil }
    guard (1...18).contains(title.count), !value.isEmpty, !value.hasPrefix("//"),
          title.contains(where: { $0.isLetter }),
          title.allSatisfy({ $0.isLetter || $0.isNumber || "（）()·_-#ⓘ❶❷❸❹❺❻❼❽❾❿".contains($0) }),
          !["http","https","mailto","tel","ftp","file","data"].contains(title.lowercased()),
          !(title.count == 1 && title.first?.isASCII == true && value.hasPrefix("\\")) else {return nil}
    return (String(text[...colon]),value)
}

func match(_ image: CGImage, _ text: String, _ box: CGRect, preferred:(String,String,Int)?=nil, clock:Bool=false, mixed:Bool=false, gaps: ((CGFloat)->Void)? = nil) -> Match? {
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
    // Ignore detached horizontal rules before estimating type size and baseline.
    if h >= 10 && part.width >= 2 * part.height {
        let density = (0..<h).map { y in (0..<w).filter { delta[y*w+$0] > peak/4 }.count }
        if let rule = (h*2/3..<h).last(where:{density[$0]*10 >= w*7}),
           let gap = (h/2..<rule).last(where:{density[$0] <= w/200}),
           rule-gap <= h/4, density[..<gap].filter({$0>w/25}).count >= h/3 {
            for i in gap*w..<delta.count { delta[i]=0 }
        }
    }
    var x0=w, x1=0, y0=h, y1=0, sums=[Int](repeating:0,count:3), count=0
    for i in delta.indices where delta[i]>peak*4/10 {
        x0=min(x0,i%w);x1=max(x1,i%w);y0=min(y0,i/w);y1=max(y1,i/w)
        if delta[i]>=peak{
            for c in 0..<3 {sums[c] += Int(pixels[i*4+c])}
            count+=1
        }
    }
    guard x1>x0,y1>y0,count>0 else{return nil}
    // Vision can omit all whitespace after a field label. Locate the two
    // dots in the ink projection, even for labels with distributed spacing.
    if let gaps, let field = fieldParts(text) {
        let unit = CGFloat(y1-y0+1)*CGFloat(part.height)/CGFloat(h)
        let col = CGFloat(part.width)/CGFloat(w)
        func units(_ str:String) -> CGFloat {
            str.reduce(CGFloat(0)) { $0 + ($1.isWhitespace ? 0.30 : ($1.isASCII ? 0.56 : 1)) }
        }
        let n = units(String(field.0.dropLast()))
        let target = CGFloat(x0) + CGFloat(x1-x0+1) * units(field.0)/(units(field.0)+units(field.1))
        var valley: (CGFloat,Int)?
        var start = x0
        var best: (CGFloat, Int)?
        let threshold = max(28,peak * 27 / 100)
        // Ignore thin selection outlines and rules running across the box.
        let margin = (y1-y0)/10
        let ink = (0..<w).map { x in
            (y0+margin...y1-margin).contains { delta[$0*w+x] > threshold }
        }
        for x in x0...x1 where ink[x] {
            defer { start = x+1 }
            let width = CGFloat(x-start)*col/unit
            let middle = (x+start)/2
            let offset = abs(CGFloat(middle)-target)*col/unit
            if width>0.07 && offset<0.67 && start>x0 {
                let loss = offset - min(width,0.8)*0.55
                if valley == nil || loss<valley!.0 { valley=(loss,middle) }
            }
            guard width>0.05, offset < 0.85, CGFloat(x1-x)*col > unit*0.13 else {continue}
            let distance = CGFloat(start-x0)*col/unit
            guard distance > n*0.65, distance < n*1.95+0.7 else {continue}
            var a = start
            while a>x0 && ink[a-1] {a-=1}
            guard a<start, CGFloat(start-a)*col < unit*0.32 else {continue}
            var bands = [Int]()
            var on = false
            for y in y0...y1 {
                let dark = (a..<start).contains { delta[y*w+$0] > threshold }
                if dark && !on { bands.append(y) }
                on = dark
            }
            guard bands.count==2, bands[1]-bands[0] > (y1-y0)/5 else {continue}
            let error = abs(distance - n*1.14) + offset
            if best == nil || error < best!.0 { best = (error,(start+x)/2) }
        }
        if let split = best ?? valley {
            gaps(CGFloat(split.1)/CGFloat(w))
        } else if let x = (x0...x1).filter({ abs(CGFloat($0)-target)*col < 0.55*unit }).min(by: { a,b in
            func loss(_ x:Int) -> CGFloat {
                let sum = (y0+margin...y1-margin).reduce(0){ $0 + delta[$1*w+x] }
                return CGFloat(sum)/CGFloat(peak*(y1-y0+1)) + 0.16*abs(CGFloat(x)-target)*col/unit
            }
            return loss(a) < loss(b)
        }), x>x0, x<x1 {
            gaps(CGFloat(x)/CGFloat(w))
        }
    } else if let gaps, text.contains(where: { $0.isWhitespace }) {
        var start = x0, longest = 0, center = 0
        let unit = CGFloat(y1-y0+1)*CGFloat(part.height)/CGFloat(h)
        for x in x0...x1 {
            if (y0...y1).contains(where: { delta[$0*w+x] > peak/4 }) {
                if x-start > longest && CGFloat(min(start-x0,x1-x))*CGFloat(part.width)/CGFloat(w) > 1.5*unit {
                    longest=x-start; center=(start+x)/2
                }
                start=x+1
            }
        }
        if CGFloat(longest)*CGFloat(part.width)/CGFloat(w) > 0.76*unit {
            gaps(CGFloat(center)/CGFloat(w))
        }
    }
    let rgb=sums.map {UInt8($0/count)}
    let sx=CGFloat(part.width)/CGFloat(w), sy=CGFloat(part.height)/CGFloat(h)
    let tw=CGFloat(x1-x0+1), th=CGFloat(y1-y0+1)
    let chinese=text.unicodeScalars.contains {$0.value>=0x3000}
    var fonts:[(String,String,Int)] = chinese ?
      [("PingFangSC-Regular","PingFang SC",400),("PingFangSC-Medium","PingFang SC",500),("PingFangSC-Semibold","PingFang SC",600),("SongtiSC-Regular","Songti SC",400),("STHeitiSC-Light","Heiti SC",300)] :
      [("HelveticaNeue","Helvetica Neue",400),("HelveticaNeue-Medium","Helvetica Neue",500),("HelveticaNeue-Bold","Helvetica Neue",700),("ArialMT","Arial",400),("TimesNewRomanPSMT","Times New Roman",400)]
    if let preferred {fonts=[preferred]}
    else{
        for family in (chinese ? ["MiSans","HarmonyOS Sans SC","Source Han Sans SC","Hiragino Sans GB","Microsoft YaHei"] : ["SF Pro Display","SF Pro Text","Roboto","Inter","DIN Alternate","WeChat Sans","AlibabaSans102 V2 Num_Alipay"]) where available.contains(family) {
            let face=CTFontCreateWithName(family as CFString,48,nil)
            fonts.append((CTFontCopyPostScriptName(face) as String,family,400))
        }
    }
    // Compare the two separator strokes against numeral height, independent of device scale.
    let date = text.range(of:#"^\d{4}-\d{2}-\d{2}\s+\d{2}:\d{2}(:\d{2})?$"#,options:.regularExpression) != nil
    var wideDate=false
    if date {
        var spans=[Int]()
        var start=x0
        for x in x0...(x1+1) {
            if x>x1 || !(y0...y1).contains(where:{delta[$0*w+x]>peak/2}) {
                if x>start {spans.append(x-start)}
                start=x+1
            }
        }
        if spans.count == text.filter({!$0.isWhitespace}).count {
            let widths=[spans[4],spans[7]].map{CGFloat($0)*sx/(th*sy)}
            wideDate=widths.allSatisfy{$0>0.56 && $0<0.83} && available.contains("SF Pro Display") && available.contains("PingFang SC")
            if wideDate {fonts.append(("SFProDisplay-Regular","SF Pro Display",400))}
        }
        if preferred == nil && available.contains("MiSans") {
            fonts.append(("MiSans-Regular","MiSans",400))
        }
    }
    if clock && available.contains("SF Pro Text") {
        fonts = [("SFProText-Regular","SF Pro Text",400),("SFProText-Medium","SF Pro Text",500),
                 ("SFProText-Semibold","SF Pro Text",600),("SFProText-Bold","SF Pro Text",700)]
    } else if preferred == nil && !chinese && available.contains("SF Pro Text") {
        fonts += [("SFProText-Medium","SF Pro Text",500),("SFProText-Semibold","SF Pro Text",600),("SFProText-Bold","SF Pro Text",700)]
    }
    var best:Match?, score=Double.infinity
    for (ps,family,weight) in fonts {
        let font=CTFontCreateWithName(ps as CFString,48,nil)
        let attributed=NSMutableAttributedString(string:text,attributes:[
          NSAttributedString.Key(kCTFontAttributeName as String):font,
          NSAttributedString.Key(kCTForegroundColorAttributeName as String):CGColor(gray:1,alpha:1)])
        if mixed {
            let suffix = weight >= 700 ? "Bold" : weight >= 600 ? "Semibold" : weight >= 500 ? "Medium" : weight <= 300 ? "Light" : "Regular"
            let latin = CTFontCreateWithName(("SFProText-"+suffix) as CFString,48,nil)
            for idx in text.indices where text[idx].isASCII {
                let range = idx..<text.index(after:idx)
                attributed.addAttribute(NSAttributedString.Key(kCTFontAttributeName as String),value:latin,range:NSRange(range,in:text))
            }
        }
        let pair = wideDate && family=="SF Pro Display"
        if pair {
            let separator=CTFontCreateWithName("PingFangSC-Regular" as CFString,48,nil)
            for index in [4,7] {attributed.addAttribute(NSAttributedString.Key(kCTFontAttributeName as String),value:separator,range:NSRange(location:index,length:1))}
        }
        let line=CTLineCreateWithAttributedString(attributed)
        let b=CTLineGetBoundsWithOptions(line,[.useGlyphPathBounds])
        guard b.width>0,b.height>0,b.width.isFinite,b.height.isFinite else{continue}
        let scale=tw*sx*b.height/(th*sy*b.width)
        guard scale>0.35,scale<2.5 else{continue}
        // Fit one font size in document pixels. sx and sy only compensate
        // for the different sampling rates of the recognition thumbnail.
        // Vision often collapses spaces in dates. Fit their measured ink width
        // without changing the baseline or expanding ordinary words.
        let numeric = text.filter { $0.isNumber }.count >= 3 && text.contains(where: {":：年月/-.".contains($0)})
        let stretch: CGFloat = !mixed && !date && numeric && scale >= 0.8 && scale <= 1.25 ? scale : 1
        let fitWidth = tw * sx / (b.width * stretch)
        let fitHeight = th * sy / b.height
        let fit = mixed && abs(scale-1)<0.12 ? fitWidth*0.85+fitHeight*0.15 : min(fitWidth,fitHeight)
        let left = CGFloat(x0) * sx
        let bottom = CGFloat(y1 + 1) * sy - (th * sy - b.height * fit) / 2
        var mask=[UInt8](repeating:0,count:w*h)
        let ok=mask.withUnsafeMutableBytes { storage -> Bool in
            guard let ctx=CGContext(data:storage.baseAddress,width:w,height:h,bitsPerComponent:8,bytesPerRow:w,space:CGColorSpaceCreateDeviceGray(),bitmapInfo:CGImageAlphaInfo.none.rawValue) else{return false}
            ctx.translateBy(x: left / sx, y: CGFloat(h) - bottom / sy)
            ctx.scaleBy(x: fit * stretch / sx, y: fit / sy)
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
            best=Match(wide_date:pair,font:family,weight:weight,rgb:rgb,px:48*fit,scale:100*stretch,
                        x:crop.minX + left - b.minX * fit * stretch,
                        baseline:crop.minY + bottom + b.minY * fit)
        }
    }
    best?.fitError=score
    if score>0.19{best?.source="拟合误差较大 · 请核对"}
    return best
}


struct Line: Encodable {
    var style: Match?
    let text: String
    let words: [String]
    let confidence: Float
    let x, y, width, height: CGFloat
    var separateField = false
}
// Split a status time before fitting its typeface. Vision sometimes appends
// the location arrow as a sixth character, including it in the line bounds.
func statusTime(_ image: CGImage, _ raw: String, _ box: CGRect) -> (String, CGRect)? {
    let width = CGFloat(geometry.count == 4 ? geometry[2] : image.width)
    let height = CGFloat(geometry.count == 4 ? geometry[3] : image.height)
    let iw = CGFloat(image.width), ih = CGFloat(image.height)
    let text = raw.replacingOccurrences(of:"：",with:":").replacingOccurrences(of:" ",with:"")
    guard height > width, ox + iw*box.minX < width*0.32, oy + ih*(1-box.minY) < height*0.085,
          let prefix = text.range(of:#"^(?:[01]?\d|2[0-3]):[0-5]\d"#,options:.regularExpression),
          text[prefix.upperBound...].count <= 1 else { return nil }
    let time = String(text[prefix])
    let crop = CGRect(x:iw*box.minX,y:ih*(1-box.maxY),width:iw*box.width,height:ih*box.height).integral
    guard crop.width < 1024, crop.height < 300, let part=image.cropping(to:crop) else{return nil}
    let w=part.width,h=part.height
    guard w>10,h>5 else{return nil}
    var gray=[UInt8](repeating:0,count:w*h)
    let ok=gray.withUnsafeMutableBytes { buf -> Bool in
        guard let c=CGContext(data:buf.baseAddress,width:w,height:h,bitsPerComponent:8,bytesPerRow:w,space:CGColorSpaceCreateDeviceGray(),bitmapInfo:CGImageAlphaInfo.none.rawValue) else{return false}
        c.draw(part,in:CGRect(x:0,y:0,width:w,height:h))
        return true
    }
    guard ok else{return nil}
    let bg=Int(gray.prefix(w).sorted()[w/2])
    var spans=[Range<Int>]()
    var start=0
    for x in 0...w {
        if x==w || !(0..<h).contains(where:{ abs(Int(gray[$0*w+x])-bg)>80 }) {
            if x-start >= max(1,h/25) {spans.append(start..<x)}
            start=x+1
        }
    }
    let n=time.count
    if spans.count==n+1 {
        let end=spans[n-1].upperBound, gap=spans[n].lowerBound-end
        if gap>0 {
            var trimmed=box
            trimmed.size.width=(crop.minX+CGFloat(end+min(2,gap/2)))/iw-box.minX
            return (time,trimmed)
        }
    }
    return time == text ? (time,box) : nil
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
    let fields = localFields(image,request.results ?? [])
    var lines = (request.results ?? []).enumerated().flatMap { index, observation -> [Line] in
        guard let hit = observation.topCandidates(1).first else { return [] }
        let box = observation.boundingBox
        if let image, let (time, tight) = statusTime(image,hit.string,box) {
            var fit=match(image,time,tight,clock:true)
            fit?.align="center"
            var clock=Line(style:fit,text:time,words:[time],confidence:hit.confidence,x:tight.minX,y:1-tight.minY,width:tight.width,height:tight.height)
            clock.separateField=true
            return [clock]
        }
        // For ambiguous short strings only, require strong visual evidence
        // before replacing Vision's first candidate. Never infer new digits.
        var chosen = hit
        if let image, index < 100, hit.confidence < 0.7, (2...18).contains(hit.string.count),
           let initial = match(image,hit.string,box), initial.fitError > 0.08 {
            var lowest = initial.fitError
            for other in observation.topCandidates(3).dropFirst()
                where other.confidence >= hit.confidence-0.12 && other.string.count == hit.string.count
                && other.string.filter({$0.isNumber}) == hit.string.filter({$0.isNumber}) {
                if let alt = match(image,other.string,box), alt.fitError < lowest,
                   alt.fitError+0.018 < initial.fitError*0.85 {
                    lowest=alt.fitError
                    chosen=other
                }
            }
        }
        let tokenizer = NLTokenizer(unit: .word)
        let text = chosen.string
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
        var gap: CGFloat?
        let style=index<200 ? image.flatMap {match($0,text,box) { gap=$0 }} : nil
        func line(_ str:String, _ b:CGRect, _ fit:Match?, _ tokens:[String]) -> Line {
            return Line(style:trainedMatch(fit,fields,image,b,str),text:str,words:tokens,confidence:chosen.confidence,x:b.minX,y:1-b.minY,width:b.width,height:b.height)
        }
        let timestamp=text.range(of:#"\d{4}[-年/.]\d{1,2}[-月/.]\d{1,2}日?\s+\d{1,2}[:：]\d{2}"#,options:.regularExpression) != nil
        if let gap, let image, let (a,b) = fieldParts(text) {
            let (l,r)=box.divided(atDistance:box.width*gap,from:.minXEdge)
            var left=line(a,l,match(image,a,l),[a])
            var right=line(b,r,match(image,b,r),[b])
            left.separateField=true
            right.separateField=true
            return [left,right]
        }
        if let gap,let image,!timestamp {
            func units(_ chars: Substring) -> CGFloat {
                chars.reduce(CGFloat(0)) { $0 + ($1.isWhitespace ? 0.3 : ($1.isASCII ? 0.56 : 1)) }
            }
            var best = CGFloat(0.105), cut:String.Index?
            let all=units(text[...])
            for i in text.indices where text[i].isWhitespace {
                let error=abs(units(text[..<i])/max(1,all)-gap)
                if error<best {best=error; cut=i}
            }
            if let i=cut {
                let a=text[..<i].trimmingCharacters(in:.whitespaces), b=text[i...].trimmingCharacters(in:.whitespaces)
                let (l,r)=box.divided(atDistance:box.width*gap,from:.minXEdge)
                if !(a.hasSuffix("日") && (b.hasPrefix("星期") || b.hasPrefix("周"))), a.count>=2, b.count>=2, let first=match(image,a,l), let second=match(image,b,r) {
                    return [line(a,l,first,[a]),line(b,r,second,[b])]
                }
            }
        }
        return [line(text,box,style,words)]
    }
    // Pool body evidence across lines. Keep the original fit for headlines and status icons.
    if let image {
        let body=lines.indices.filter{ i in
            let l=lines[i]
            return !l.separateField && l.y>0.08 && l.y<0.94 && l.text.count>=2 && l.style != nil
        }
        let han=body.filter{ lines[$0].confidence>0.45 && textKind(lines[$0].text)=="han" }
        let sizes=han.map{lines[$0].height}.sorted()
        if sizes.count>=3 {
            let median=sizes[sizes.count/2]
            let votes=Dictionary(grouping:han.filter{abs(lines[$0].height-median)<median*0.28},by:{lines[$0].style!.font})
            let ranked=votes.sorted{$0.value.count>$1.value.count}
            let best=ranked.first
            let signal=lines.contains{$0.y<0.08 && $0.text.uppercased().replacingOccurrences(of:" ",with:"").contains("5A")}
            let harmony=["HarmonyOS Sans SC","鸿蒙黑体"].first{available.contains($0)}
            let family=signal && harmony != nil ? harmony : (best.map{$0.value.count>=3 && $0.value.count*3>=han.count && $0.value.count>(ranked.dropFirst().first?.value.count ?? 0)} == true ? best?.key : nil)
            if let family, available.contains(family){
                let desc=CTFontDescriptorCreateWithAttributes([kCTFontFamilyNameAttribute:family] as CFDictionary)
                let face=CTFontCreateWithFontDescriptor(desc,48,nil)
                let ps=CTFontCopyPostScriptName(face) as String
                for i in body {
                    let l=lines[i]
                    guard let prior=l.style, l.text.contains(where:{!$0.isASCII}), prior.font != family, !prior.source.contains("样本命中"),
                          l.height>=median*0.64,l.height<=median*(textKind(l.text)=="mixed" || textKind(l.text)=="han" ? 1.75 : 1.28),
                          !l.text.contains("¥"), !l.text.contains("￥") else{continue}
                    let box=CGRect(x:l.x,y:1-l.y,width:l.width,height:l.height)
                    if var fit=match(image,l.text,box,preferred:(ps,family,400)), fit.fitError <= prior.fitError+0.01 {
                        fit.source="正文统一拟合"
                        lines[i].style=fit
                    }
                }
            }
        }
    }
    // The Han majority must not determine the metrics of adjacent Latin body rows.
    if let image, available.contains("SF Pro Text"), available.contains("PingFang SC") {
        let width=geometry.count==4 ? geometry[2] : image.width
        let height=geometry.count==4 ? geometry[3] : image.height
        let phone=["640x1136","750x1334","828x1792","1125x2436","1242x2208","1242x2688","1080x2340","1170x2532","1179x2556","1284x2778","1290x2796","1206x2622","1320x2868","1260x2736","1280x2781"].contains(String(min(width,height))+"x"+String(max(width,height)))
        let status=lines.contains{$0.y<0.09 && $0.text.range(of:#"^[0-9]{1,2}[:：][0-9]{2}"#,options:.regularExpression) != nil}
        let system=fields.filter{$0.font?.lowercased().hasPrefix("sf")==true}.count
        let iosHints = fields.filter { $0.system == "iOS" }.count
        if (phone && (status || system>0 || iosHints>0)) || system>=2 {
            let face=CTFontCreateWithName("SFProText-Regular" as CFString,48,nil)
            let ps=CTFontCopyPostScriptName(face) as String
            for i in lines.indices {
                let l=lines[i]
                guard let old=l.style, l.y>0.08, l.height<0.034, !old.wide_date,
                      !old.source.contains("样本命中") else {continue}
                if l.text.contains(where:{$0.isASCII && $0.isNumber}) && l.text.contains(where:{$0.unicodeScalars.first?.properties.isIdeographic == true}) {
                    let bounds=CGRect(x:l.x,y:1-l.y,width:l.width,height:l.height)
                    let suffix = old.weight >= 600 ? "Semibold" : old.weight >= 500 ? "Medium" : old.weight <= 300 ? "Light" : "Regular"
                    if var adjusted=match(image,l.text,bounds,preferred:("PingFangSC-"+suffix,"PingFang SC",old.weight),mixed:true) {
                        adjusted.align=old.align
                        adjusted.source="iOS 混排"
                        lines[i].style=adjusted
                    }
                    continue
                }
                guard !l.separateField, old.weight==400 else {continue}
                let box=CGRect(x:l.x,y:1-l.y,width:l.width,height:l.height)
                if textKind(l.text)=="han" && l.text.count>=2 && l.height<0.028 &&
                    ["Hiragino Sans GB","HarmonyOS Sans SC","MiSans","Microsoft YaHei","Source Han Sans SC"].contains(old.font) {
                    if var fit=match(image,l.text,box,preferred:("PingFangSC-Regular","PingFang SC",400)) {
                        fit.align=old.align
                        fit.source="iOS 正文"
                        lines[i].style=fit
                    }
                    continue
                }
                guard l.text.allSatisfy({$0.isASCII}),
                      l.text.contains(where:{$0.isNumber}), !old.font.hasPrefix("WeChat"), !old.font.contains("Num_Alipay") else{continue}
                if var fit=match(image,l.text,box,preferred:(ps,"SF Pro Text",400)){
                    fit.align=old.align
                    fit.source="iOS 正文"
                    lines[i].style=fit
                }
            }
        }
    }
    FileHandle.standardOutput.write(try JSONEncoder().encode(lines))
} catch {
    exit(1)
}
