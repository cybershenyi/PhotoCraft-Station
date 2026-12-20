// One AVPlayer per editor. Commands are delivered on stdin. Parent EOF ends playback.
import Foundation
import AVFoundation

import WebKit

// The official web player runs in the existing audio helper. PCS owns the
// controls and the lifetime of this session, including when the panel closes.
final class Radio: NSObject, WKNavigationDelegate {
    let view: WKWebView
    let host: NSWindow
    var timer: Timer?
    var pending = true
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
        config.userContentController.addUserScript(WKUserScript(source:"window.patchyGain=\(gain);window.patchyMode='sequence';"+script,injectionTime:.atDocumentStart,forMainFrameOnly:true))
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
            if self.pending { self.pending=false; self.run("window.patchyStartUnplayed()") }
            if self.names==tracks {state.removeValue(forKey:"names")} else {self.names=tracks}
            if let data=try? JSONSerialization.data(withJSONObject:state),let line=String(data:data,encoding:.utf8){
                FileHandle.standardOutput.write(Data("radio \(line)\n".utf8))
            }
        }
    }
    func run(_ code:String) {view.evaluateJavaScript(code,completionHandler:nil)}
    func command(_ value:[String:Any]){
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
    let line = "\(state) \(p.isFinite ? p : 0) \(d.isFinite ? d : 0)\n"
    FileHandle.standardOutput.write(Data(line.utf8))
}
let observer = NotificationCenter.default.addObserver(forName: .AVPlayerItemDidPlayToEndTime, object:nil, queue:.main){ note in
    if let item = note.object as? AVPlayerItem, item === player.currentItem {report("end")}
}
let timer = Timer.scheduledTimer(withTimeInterval: 0.4, repeats: true){ _ in
    if player.currentItem?.status == .failed {report("error"); player.replaceCurrentItem(with:nil)}
    else if player.currentItem != nil {report(player.timeControlStatus == .waitingToPlayAtSpecifiedRate ? "loading" : "clock")}
}
DispatchQueue.global(qos:.userInitiated).async {
    while let line = readLine() {
        guard let value = try? JSONSerialization.jsonObject(with:Data(line.utf8)) as? [String:Any] else {continue}
        DispatchQueue.main.async {
            if value["radio"] as? Bool == true {
                radio = Radio(gain:value["gain"] as? Double ?? 0.38)
                if radio==nil {report("unavailable")}
                return
            }
            if let radio { radio.command(value); return }
            if let gain = value["gain"] as? NSNumber {player.volume = max(0,min(1,gain.floatValue))}
            if let path = value["file"] as? String {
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
    DispatchQueue.main.async {player.pause();exit(0)}
}
RunLoop.main.run()
