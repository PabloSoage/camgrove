import AVFoundation
import SwiftUI

/// What a view is doing.
struct Playing {
    var playing = false, over = false, saving = false
    var problem: String?
    var measured = ""
    var at = 0.0

    init(_ json: String? = nil) {
        guard let o = Answer.json(json) else { return }
        playing = o["playing"] as? Bool ?? false
        over = o["over"] as? Bool ?? false
        saving = o["saving"] as? Bool ?? false
        problem = o["problem"] as? String
        at = (o["at"] as? Double ?? 0) / 1000
        if let m = o["measured"] as? Json, let w = m["width"] as? Int, w > 0 {
            let codec = (m["codec"] as? String ?? "").uppercased()
            let mbps = (m["kbps"] as? Double ?? 0) / 1000
            measured = String(
                format: "%d×%d  %@  %.0f fps  %.1f Mbit/s", w, m["height"] as? Int ?? 0, codec, m["fps"] as? Double ?? 0, mbps
            )
        }
    }
}

extension Answer {
    static func json(_ text: String?) -> Json? {
        text.flatMap { try? JSONSerialization.jsonObject(with: Data($0.utf8)) as? Json }
    }
}

/// A camera that is being seen. Rust gives each piece in its own thread, and the phone decodes it.
final class Viewer: ObservableObject {
    let layer = AVSampleBufferDisplayLayer()
    @Published var state = Playing()
    private let camera: String
    private let times: String?
    private var view: OpaquePointer?
    private var format: CMVideoFormatDescription?
    private var parameters: [Data] = []
    private let sound = Sound()
    private var timer: Timer?

    init(_ camera: String, times: String? = nil) {
        (self.camera, self.times) = (camera, times)
        layer.videoGravity = .resizeAspect
    }

    var hearing = false { didSet { sound.on = hearing } }

    /// Quality: 0 the best one, 1 the small one, and 2 and 3 those of the other lens.
    func open(_ quality: Int32) {
        close()
        let me = Unmanaged.passUnretained(self).toOpaque()
        view = camgrove_open(camera, times, quality, me) { who, what, data, len, _, key in
            guard let who, let data else { return }
            let me = Unmanaged<Viewer>.fromOpaque(who).takeUnretainedValue()
            let piece = UnsafeBufferPointer(start: data, count: len)
            if what < 3 { me.picture(piece, h265: what == 2, key: key) } else { me.sound.play(piece, aac: what == 3) }
        }
        timer = Timer.scheduledTimer(withTimeInterval: 0.5, repeats: true) { [weak self] _ in
            guard let self, let view = self.view else { return }
            self.state = Playing(Core.taken(camgrove_state(view)))
        }
    }

    func close() {
        timer?.invalidate()
        camgrove_close(view)
        view = nil
        format = nil
        state = Playing()
    }

    func pace(paused: Bool, speed: Double) { if let view { camgrove_pace(view, paused, UInt32(speed * 100)) } }

    /// Saves what is seen in a file, or stops.
    func save(_ file: URL?) -> Bool { view.map { camgrove_save($0, file?.path) } ?? false }

    deinit { close() }

    /// A picture, as the units of a stream: the decoder wants the parameters apart, and lengths and not marks.
    private func picture(_ data: UnsafeBufferPointer<UInt8>, h265: Bool, key: Bool) {
        var own: [Data] = [], rest = Data(capacity: data.count + 16)
        for unit in Self.units(data) {
            guard let first = unit.first else { continue }
            let kind = h265 ? first >> 1 & 63 : first & 31
            if h265 ? (32...34).contains(kind) : (kind == 7 || kind == 8) {
                own.append(Data(unit))
            } else if h265 ? kind != 35 : kind != 9 {
                withUnsafeBytes(of: UInt32(unit.count).bigEndian) { rest.append(contentsOf: $0) }
                rest.append(contentsOf: unit)
            }
        }
        if key, !own.isEmpty, own != parameters || format == nil {
            parameters = own
            format = Self.describe(own, h265: h265)
        }
        guard let format, !rest.isEmpty else { return }
        if layer.status == .failed || layer.requiresFlushToResumeDecoding {
            layer.flush()
            if !key { return }
        }
        var block: CMBlockBuffer?, sample: CMSampleBuffer?
        let count = rest.count
        guard CMBlockBufferCreateWithMemoryBlock(
            allocator: nil, memoryBlock: nil, blockLength: count, blockAllocator: nil, customBlockSource: nil,
            offsetToData: 0, dataLength: count, flags: kCMBlockBufferAssureMemoryNowFlag, blockBufferOut: &block
        ) == noErr, let block else { return }
        _ = rest.withUnsafeBytes {
            CMBlockBufferReplaceDataBytes(with: $0.baseAddress!, blockBuffer: block, offsetIntoDestination: 0, dataLength: count)
        }
        var size = count
        guard CMSampleBufferCreateReady(
            allocator: nil, dataBuffer: block, formatDescription: format, sampleCount: 1, sampleTimingEntryCount: 0,
            sampleTimingArray: nil, sampleSizeEntryCount: 1, sampleSizeArray: &size, sampleBufferOut: &sample
        ) == noErr, let sample else { return }
        // It is live: each picture is shown when it comes.
        if let all = CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: true) as? [NSMutableDictionary] {
            all.first?[kCMSampleAttachmentKey_DisplayImmediately] = true
            if !key { all.first?[kCMSampleAttachmentKey_NotSync] = true }
        }
        layer.enqueue(sample)
    }

    private static func units(_ data: UnsafeBufferPointer<UInt8>) -> [Slice<UnsafeBufferPointer<UInt8>>] {
        var starts: [Int] = [], i = 0
        while i + 3 <= data.count {
            if data[i + 2] > 1 {
                i += 3
            } else if data[i] == 0, data[i + 1] == 0, data[i + 2] == 1 {
                starts.append(i)
                i += 3
            } else {
                i += 1
            }
        }
        return starts.enumerated().map { n, from in
            var to = n + 1 < starts.count ? starts[n + 1] : data.count
            while to > from + 3, data[to - 1] == 0 { to -= 1 }
            return data[(from + 3)..<to]
        }
    }

    private static func describe(_ own: [Data], h265: Bool) -> CMVideoFormatDescription? {
        // They have to stay where they are while it reads them.
        let copies = own.map { d -> UnsafeMutableBufferPointer<UInt8> in
            let copy = UnsafeMutableBufferPointer<UInt8>.allocate(capacity: d.count)
            _ = copy.initialize(from: d)
            return copy
        }
        defer { copies.forEach { $0.deallocate() } }
        let pointers = copies.map { UnsafePointer($0.baseAddress!) }, sizes = own.map(\.count)
        var out: CMFormatDescription?
        if h265 {
            CMVideoFormatDescriptionCreateFromHEVCParameterSets(
                allocator: nil, parameterSetCount: own.count, parameterSetPointers: pointers, parameterSetSizes: sizes,
                nalUnitHeaderLength: 4, extensions: nil, formatDescriptionOut: &out
            )
        } else {
            CMVideoFormatDescriptionCreateFromH264ParameterSets(
                allocator: nil, parameterSetCount: own.count, parameterSetPointers: pointers, parameterSetSizes: sizes,
                nalUnitHeaderLength: 4, formatDescriptionOut: &out
            )
        }
        return out
    }
}

/// The sound of a camera, with a short queue so that it does not get late.
final class Sound {
    private let engine = AVAudioEngine()
    private let player = AVAudioPlayerNode()
    private var converter: AVAudioConverter?
    private var header: [UInt8] = []
    private var output: AVAudioFormat?
    private var waiting = 0.0
    private let lock = NSLock()

    var on = false {
        didSet {
            guard on != oldValue else { return }
            if on {
                // As it is: with the switch in silence too, since it was asked for.
                try? AVAudioSession.sharedInstance().setCategory(.playAndRecord, options: [.defaultToSpeaker, .allowBluetoothA2DP])
                try? AVAudioSession.sharedInstance().setActive(true)
            } else {
                lock.withLock { engine.stop(); output = nil; waiting = 0 }
            }
        }
    }

    func play(_ data: UnsafeBufferPointer<UInt8>, aac: Bool) {
        guard on, let samples = aac ? decode(data) : plain(data), samples.frameLength > 0 else { return }
        lock.withLock {
            if output != samples.format {
                engine.stop()
                if player.engine == nil { engine.attach(player) }
                engine.connect(player, to: engine.mainMixerNode, format: samples.format)
                guard (try? engine.start()) != nil else { return }
                player.play()
                (output, waiting) = (samples.format, 0)
            }
            let length = Double(samples.frameLength) / samples.format.sampleRate
            // More than this and it is late: this piece is lost.
            guard waiting < 0.5, engine.isRunning else { return }
            waiting += length
            player.scheduleBuffer(samples) { [weak self] in
                // Not from here: stopping the engine may wait for this.
                DispatchQueue.global().async {
                    guard let self else { return }
                    self.lock.withLock { self.waiting = max(0, self.waiting - length) }
                }
            }
        }
    }

    private func plain(_ data: UnsafeBufferPointer<UInt8>) -> AVAudioPCMBuffer? {
        guard let format = AVAudioFormat(standardFormatWithSampleRate: 8000, channels: 1),
              let out = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(data.count / 2)) else { return nil }
        out.frameLength = out.frameCapacity
        for i in 0..<data.count / 2 {
            let sample = Int16(bitPattern: UInt16(data[2 * i]) | UInt16(data[2 * i + 1]) << 8)
            out.floatChannelData![0][i] = Float(sample) / 32768
        }
        return out
    }

    private func decode(_ data: UnsafeBufferPointer<UInt8>) -> AVAudioPCMBuffer? {
        guard data.count > 7 else { return nil }
        let start = data[1] & 1 == 1 ? 7 : 9, now = [data[2], data[3] & 0xc0]
        guard data.count > start else { return nil }
        if converter == nil || header != now {
            let rates = [96000.0, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350]
            let rate = Int(data[2] >> 2 & 15), channels = UInt32((data[2] & 1) << 2 | data[3] >> 6)
            guard rate < rates.count else { return nil }
            var about = AudioStreamBasicDescription(
                mSampleRate: rates[rate], mFormatID: kAudioFormatMPEG4AAC, mFormatFlags: 0, mBytesPerPacket: 0,
                mFramesPerPacket: 1024, mBytesPerFrame: 0, mChannelsPerFrame: max(1, channels), mBitsPerChannel: 0, mReserved: 0
            )
            guard let from = AVAudioFormat(streamDescription: &about),
                  let to = AVAudioFormat(standardFormatWithSampleRate: rates[rate], channels: max(1, channels)) else { return nil }
            (converter, header) = (AVAudioConverter(from: from, to: to), now)
        }
        guard let converter, let out = AVAudioPCMBuffer(pcmFormat: converter.outputFormat, frameCapacity: 2048) else { return nil }
        let len = data.count - start
        let packet = AVAudioCompressedBuffer(format: converter.inputFormat, packetCapacity: 1, maximumPacketSize: len)
        packet.data.copyMemory(from: data.baseAddress! + start, byteCount: len)
        (packet.byteLength, packet.packetCount) = (UInt32(len), 1)
        packet.packetDescriptions?.pointee = .init(mStartOffset: 0, mVariableFramesInPacket: 0, mDataByteSize: UInt32(len))
        var given = false
        converter.convert(to: out, error: nil) { _, status in
            status.pointee = given ? .noDataNow : .haveData
            defer { given = true }
            return given ? nil : packet
        }
        return out
    }
}

/// The voice of the user, to a camera.
final class Voice {
    private let engine = AVAudioEngine()
    private let talk: OpaquePointer

    init?(_ camera: String) {
        guard let talk = camgrove_talk(camera) else { return nil }
        self.talk = talk
        try? AVAudioSession.sharedInstance().setCategory(.playAndRecord, options: [.defaultToSpeaker, .allowBluetoothHFP])
        try? AVAudioSession.sharedInstance().setActive(true)
        let from = engine.inputNode.outputFormat(forBus: 0)
        let rate = Double(camgrove_talk_rate(talk))
        guard from.sampleRate > 0, from.channelCount > 0,
              let to = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: rate, channels: 1, interleaved: true),
              let converter = AVAudioConverter(from: from, to: to) else {
            camgrove_hang_up(talk)
            return nil
        }
        engine.inputNode.installTap(onBus: 0, bufferSize: 2048, format: from) { said, _ in
            let room = AVAudioFrameCount(Double(said.frameLength) * rate / from.sampleRate) + 32
            guard let out = AVAudioPCMBuffer(pcmFormat: to, frameCapacity: room) else { return }
            var given = false
            converter.convert(to: out, error: nil) { _, status in
                status.pointee = given ? .noDataNow : .haveData
                defer { given = true }
                return given ? nil : said
            }
            if let samples = out.int16ChannelData { _ = camgrove_say(talk, samples[0], Int(out.frameLength)) }
        }
        guard (try? engine.start()) != nil else {
            engine.inputNode.removeTap(onBus: 0)
            camgrove_hang_up(talk)
            return nil
        }
    }

    deinit {
        engine.inputNode.removeTap(onBus: 0)
        engine.stop()
        camgrove_hang_up(talk)
    }
}

/// The place of the screen where a camera is seen.
struct Screen: UIViewRepresentable {
    let viewer: Viewer

    final class Place: UIView {
        var video: CALayer? { didSet { oldValue?.removeFromSuperlayer(); video.map(layer.addSublayer) } }
        override func layoutSubviews() {
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            video?.frame = bounds
            CATransaction.commit()
        }
    }

    func makeUIView(context: Context) -> Place {
        let place = Place()
        place.backgroundColor = .black
        place.video = viewer.layer
        return place
    }

    func updateUIView(_ place: Place, context: Context) { if place.video !== viewer.layer { place.video = viewer.layer } }
}
