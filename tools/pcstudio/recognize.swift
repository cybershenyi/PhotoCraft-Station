// macOS Vision bridge. One PNG from stdin, one array of normalized boxes to stdout.
import Foundation
import Vision
struct Line: Encodable {
    let text: String
    let confidence: Float
    let x, y, height: CGFloat
}
do {
    let input = FileHandle.standardInput.readDataToEndOfFile()
    let request = VNRecognizeTextRequest()
    request.recognitionLevel = .accurate
    request.recognitionLanguages = ["zh-Hans", "en-US"]
    try VNImageRequestHandler(data: input, options: [:]).perform([request])
    let lines = (request.results ?? []).compactMap { observation -> Line? in
        guard let hit = observation.topCandidates(1).first else { return nil }
        let box = observation.boundingBox
        return Line(text: hit.string, confidence: hit.confidence, x: box.minX, y: 1-box.minY, height: box.height)
    }
    FileHandle.standardOutput.write(try JSONEncoder().encode(lines))
} catch {
    exit(1)
}
