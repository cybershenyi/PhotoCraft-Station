// One AVPlayer per editor. Commands are delivered on stdin. Parent EOF ends playback.
import Foundation
import AVFoundation

import WebKit
import MediaPlayer

// One system transport session for the lifetime of a playing (or paused) helper.
// Rust owns the queue, including shuffle and repeat, even with the panel closed.
final class Transport {
    let center = MPNowPlayingInfoCenter.default()
    var title = "在线音乐"
    var last = ""
    init() {
        let commands = MPRemoteCommandCenter.shared()
        for (command, action) in [(commands.togglePlayPauseCommand,"toggle"), (commands.playCommand,"play"),
                                  (commands.pauseCommand,"pause"), (commands.previousTrackCommand,"previous"),
                                  (commands.nextTrackCommand,"next")] {
            command.isEnabled = true
            command.addTarget { _ in
                FileHandle.standardOutput.write(Data(("remote " + action + "\n").utf8))
                return .success
            }
        }
    }
    func update(_ playing:Bool, _ position:Double, _ duration:Double) {
        let key = "\(title)|\(playing)|\(Int(duration))|\(Int(position))"
        guard last != key else {return}
        last = key
        var info: [String:Any] = [MPMediaItemPropertyTitle:title, MPMediaItemPropertyArtist:"PhotoCraft Station",
                                  MPNowPlayingInfoPropertyElapsedPlaybackTime:position,
                                  MPNowPlayingInfoPropertyPlaybackRate:playing ? 1.0 : 0.0]
        if duration > 0 { info[MPMediaItemPropertyPlaybackDuration] = duration }
        center.nowPlayingInfo = info
        let state:MPNowPlayingPlaybackState = playing ? .playing : .paused
        if center.playbackState != state { center.playbackState = state }
    }
    func stop() {
        center.playbackState = .stopped
        center.nowPlayingInfo = nil
    }
}
_ = NSApplication.shared
NSApp.setActivationPolicy(.prohibited)
let transport = Transport()


// The official web player runs in the existing audio helper. PCS owns the
// controls and the lifetime of this session, including when the panel closes.
final class Radio: NSObject, WKNavigationDelegate {
    let view: WKWebView
    let host: NSWindow
    var timer: Timer?
    var pending = true
    var firstTrack:Int?
    var preferred:String?
    private var mode = "repeat"
    func setOrder(_ order:Int) {
        mode = order == 1 ? "one" : (order == 2 ? "shuffle" : "repeat")
        if ready { run("window.patchyMode='\(mode)'") }
    }
    var ready=false
    var attempts = 0
    var names = [String]()
    var busy = false
    init?(gain:Double) {
        _ = NSApplication.shared
        NSApp.setActivationPolicy(.prohibited)
        let file = URL(fileURLWithPath:CommandLine.arguments[0]).deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("Resources/focus_radio_player.js")
        guard let script = try? String(contentsOf:file,encoding:.utf8) else {return nil}
        let config = WKWebViewConfiguration()
        config.websiteDataStore = .nonPersistent()
        config.mediaTypesRequiringUserActionForPlayback = []
        config.userContentController.addUserScript(WKUserScript(source:"window.patchyGain=\(gain);window.patchyMode='repeat';"+script,injectionTime:.atDocumentStart,forMainFrameOnly:true))
        let rect = NSRect(x:0,y:0,width:440,height:430)
        view = WKWebView(frame:rect, configuration:config)
        host = NSWindow(contentRect:rect,styleMask:.borderless,backing:.buffered,defer:false)
        super.init()
        host.contentView = view
        view.navigationDelegate = self
        view.load(URLRequest(url:URL(string:"https://music.163.com/outchain/player?type=4&id=1502968985&auto=0&height=430")!))
        timer = Timer.scheduledTimer(withTimeInterval:0.6,repeats:true) { [weak self] _ in self?.update() }
    }
    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction, decisionHandler: @escaping (WKNavigationActionPolicy)->Void) {
        let url=action.request.url
        decisionHandler(action.targetFrame != nil && url?.scheme=="https" && url?.host=="music.163.com" ? .allow : .cancel)
    }
    func update() {
        guard !busy else {return}
        busy=true
        view.evaluateJavaScript("({...window.patchyRadioState(),names:window.patchyRadioTracks().names})") { [weak self] value,_ in
            guard let self else {return}
            self.busy=false
            self.attempts+=1
            guard var state=value as? [String:Any],let tracks=state["names"] as? [String], !tracks.isEmpty else {
                if self.attempts>25 {self.timer?.invalidate();report("unavailable")}
                return
            }
            self.attempts=0
            if !self.ready {
                self.ready = true
                self.run("window.patchyMode='\(self.mode)'")
                if self.pending {
                    let target = self.preferred.flatMap { tracks.firstIndex(of:$0) } ?? self.firstTrack ?? 0
                    let index = tracks.indices.contains(target) ? target : 0
                    self.run("window.patchyRadioTrack(\(index))")
                    return
                }
            }
            if let i = state["track"] as? Int, tracks.indices.contains(i) {
                transport.title = tracks[i]
                transport.update(state["playing"] as? Bool ?? false, state["seconds"] as? Double ?? 0, state["duration"] as? Double ?? 0)
            }
            if self.names==tracks {state.removeValue(forKey:"names")} else {self.names=tracks}
            if let data=try? JSONSerialization.data(withJSONObject:state),let line=String(data:data,encoding:.utf8){
                FileHandle.standardOutput.write(Data("radio \(line)\n".utf8))
            }
        }
    }
    func run(_ code:String) {view.evaluateJavaScript(code,completionHandler:nil)}
    func command(_ value:[String:Any]){
        if let order=value["order"] as? Int { setOrder(order) }
        if !ready {
            if let n=value["track"] as? Int { firstTrack=n; preferred=nil; pending=true }
            if let play=value["play"] as? Bool { pending=play }
            return
        }
        if let n=value["track"] as? Int {run("window.patchyRadioTrack(\(n))")}
        if let n=value["step"] as? Int {run("window.patchyRadioStep(\(n))")}
        if let t=value["seek"] as? Double {run("window.patchyRadioSeek(\(t))")}
        if let gain=value["gain"] as? Double {run("window.patchyRadioVolume(\(gain))")}
        if let play=value["play"] as? Bool {
            pending=false
            run("window.stationPlay(\(play))")
        }
    }
}
var radio:Radio?

let player = AVPlayer()
func report(_ state: String) {
    let p = player.currentTime().seconds
    let d = player.currentItem?.duration.seconds ?? 0
    if player.currentItem != nil {
        transport.update(player.rate > 0, p.isFinite ? p : 0, d.isFinite ? d : 0)
    }
    let line = "\(state) \(p.isFinite ? p : 0) \(d.isFinite ? d : 0)\n"
    FileHandle.standardOutput.write(Data(line.utf8))
}
let observer = NotificationCenter.default.addObserver(forName: .AVPlayerItemDidPlayToEndTime, object:nil, queue:.main){ note in
    if let item = note.object as? AVPlayerItem, item === player.currentItem {report("end")}
}
let timer = Timer.scheduledTimer(withTimeInterval: 0.4, repeats: true){ _ in
    if player.currentItem?.status == .failed {report("error"); player.replaceCurrentItem(with:nil)}
    else if player.currentItem != nil {report(player.timeControlStatus == .waitingToPlayAtSpecifiedRate ? "loading" : (player.rate > 0 ? "playing" : "paused"))}
}
DispatchQueue.global(qos:.userInitiated).async {
    while let line = readLine() {
        guard let value = try? JSONSerialization.jsonObject(with:Data(line.utf8)) as? [String:Any] else {continue}
        DispatchQueue.main.async {
            if value["radio"] as? Bool == true {
                radio = Radio(gain:value["gain"] as? Double ?? 0.38)
                radio?.setOrder(value["order"] as? Int ?? 0)
                radio?.pending = value["play"] as? Bool ?? true
                radio?.firstTrack = value["track"] as? Int
                radio?.preferred = value["title"] as? String
                if radio==nil {report("unavailable")}
                return
            }
            if let radio { radio.command(value); return }
            if let gain = value["gain"] as? NSNumber {player.volume = max(0,min(1,gain.floatValue))}
            if let path = value["file"] as? String {
                transport.title = value["title"] as? String ?? "在线音乐"
                let url = path.hasPrefix("/") ? URL(fileURLWithPath:path) : URL(string:path)
                guard let url, url.isFileURL || url.scheme == "https" else {report("error");return}
                player.replaceCurrentItem(with: AVPlayerItem(url:url))
            }
            if let time = value["seek"] as? Double, time.isFinite, time >= 0 {
                player.seek(to:CMTime(seconds:time,preferredTimescale:600))
            }
            if let play = value["play"] as? Bool {
                if play {player.play()} else {player.pause()}
            }
        }
    }
    DispatchQueue.main.async {player.pause();transport.stop();exit(0)}
}
RunLoop.main.run()
