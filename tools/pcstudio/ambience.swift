// Local, generated bedside noise. EOF from the editor always stops playback.
import AVFoundation
import Foundation
let engine = AVAudioEngine()
let format = AVAudioFormat(standardFormatWithSampleRate: 44100, channels: 1)!
let count = AVAudioFrameCount(44100 * 8)
var voices: [AVAudioPlayerNode] = []
for channel in 0..<3 {
    let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: count)!
    buffer.frameLength = count
    var a: Float = 0
    var b: Float = 0
    for i in 0..<Int(count) {
        let x = Float.random(in: -1...1)
        a += 0.1 * (x - a)
        b += 0.01 * (a - b)
        let t = Float(i) / Float(count)
        let envelope = min(1, min(t, 1-t) * 500)
        let sample = channel == 0 ? x * 0.065 : channel == 1 ? a * 0.23 : b * (0.58 - 0.32 * cos(4 * Float.pi * t))
        buffer.floatChannelData![0][i] = sample * envelope
    }
    let voice = AVAudioPlayerNode()
    voice.volume = 0
    engine.attach(voice)
    engine.connect(voice, to: engine.mainMixerNode, format: format)
    voice.scheduleBuffer(buffer, at: nil, options: [.loops])
    voices.append(voice)
}
try engine.start()
voices.forEach { $0.play() }
while let line = readLine() {
    let volumes = line.split(separator:" ").compactMap { Float($0) }
    if volumes.count == 3 {
        for i in voices.indices { voices[i].volume = min(1,max(0,volumes[i])) }
    }
}
engine.stop()
