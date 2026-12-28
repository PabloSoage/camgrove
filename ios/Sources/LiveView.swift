import Photos
import SwiftUI

/// Leaves something in the library of the user.
@MainActor
func keep(_ file: URL, video: Bool) async {
    let saved: Void? = try? await PHPhotoLibrary.shared().performChanges {
        PHAssetCreationRequest.forAsset().addResource(with: video ? .video : .photo, fileURL: file, options: nil)
    }
    try? FileManager.default.removeItem(at: file)
    Home.shared.say(t(saved == nil ? "not_saved" : "saved"))
}

func temporary(_ kind: String) -> URL {
    FileManager.default.temporaryDirectory.appendingPathComponent("\(UUID().uuidString).\(kind)")
}

struct LiveView: View {
    let camera: Camera
    @EnvironmentObject private var home: Home
    @StateObject private var viewer: Viewer
    @State private var best = false
    @State private var sound = false
    @State private var lenses = false
    @State private var second = false
    @State private var voice: Voice?
    @State private var file: URL?
    @State private var there = false
    @State private var light = false
    @State private var presets: [Json] = []
    @State private var patrols: [Json] = []
    @State private var replies: [(Int, String)] = []

    init(camera: Camera) {
        self.camera = camera
        _viewer = StateObject(wrappedValue: Viewer(camera.id))
    }

    var body: some View {
        ScrollView {
            VStack(spacing: 14) {
                Screen(viewer: viewer).aspectRatio(16 / 9, contentMode: .fit).overlay { state }
                HStack {
                    Toggle(t("best"), isOn: $best)
                    if lenses { Toggle(t("other_lens"), isOn: $second) }
                }
                .toggleStyle(.button)
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 100))], spacing: 12) { buttons }.padding(.horizontal)
                movement
                NavigationLink(t("recordings")) { RecordingsView(camera: camera) }.buttonStyle(.bordered)
                NavigationLink(t("section_detection")) { DetectionScreen(camera: camera) }.buttonStyle(.bordered)
            }
            .padding(.bottom)
        }
        .navigationTitle(camera.name).navigationBarTitleDisplayMode(.inline)
        .toolbar { NavigationLink { CameraSettings(camera: camera) } label: { Image(systemName: "gearshape").accessibilityLabel(t("settings")) } }
        .onAppear(perform: open)
        .onDisappear {
            finish()
            voice = nil
            viewer.close()
        }
        .onChange(of: best) { _ in open() }
        .onChange(of: second) { _ in open() }
        .onChange(of: sound) { viewer.hearing = $0 }
        .task { await look() }
    }

    @ViewBuilder private var state: some View {
        if let problem = viewer.state.problem {
            Text(word("problem", problem)).foregroundStyle(.white)
        } else if !viewer.state.playing {
            ProgressView().tint(.white)
        } else {
            Text(viewer.state.measured).font(.caption.monospacedDigit()).foregroundStyle(.white)
                .padding(4).background(.black.opacity(0.6)).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topTrailing)
                .accessibilityIdentifier("measured")
        }
    }

    @ViewBuilder private var buttons: some View {
        Big("speaker.wave.2.fill", "sound", on: sound) { sound.toggle() }
        Big("mic.fill", voice == nil ? "talk" : "talking", on: voice != nil, act: talk)
        Big("camera.fill", "photo") {
            Task {
                let answer = await Core.ask("photo", camera.id, second ? "second" : "main")
                guard let data = (answer.value as? String).flatMap({ Data(base64Encoded: $0) }), answer.kind == "photo" else {
                    return home.say(word("problem", answer.problem ?? "unknown"))
                }
                let to = temporary("jpg")
                try? data.write(to: to)
                await keep(to, video: false)
            }
        }
        Big("record.circle", "record_here", on: file != nil) {
            if file != nil { return finish() }
            let to = temporary("mp4")
            if viewer.save(to) { file = to } else { home.say(t("not_saved")) }
        }
        Big("sdcard.fill", "record_there", on: there) {
            Task {
                let on = !there
                if await home.order("record_now", camera.id, on ? 60 : 0, done: t(on ? "record_there_detail" : "done")) { there = on }
            }
        }
        Big("light.beacon.max.fill", "siren", on: home.sirensUntil > .now) {
            Task { await home.act("siren", home.sirensUntil <= .now, to: ["these": [camera.id]]) }
        }
        Big("lightbulb.fill", "light", on: light) {
            light.toggle()
            Task { await home.act("spotlight", light, to: ["these": [camera.id]]) }
        }
    }

    private var movement: some View {
        VStack(spacing: 10) {
            HStack(spacing: 14) {
                ForEach(
                    [("arrow.left", "left"), ("arrow.up", "up"), ("arrow.down", "down"), ("arrow.right", "right"),
                     ("plus.magnifyingglass", "zoom_in"), ("minus.magnifyingglass", "zoom_out")], id: \.1
                ) { icon, turn in Hold(icon: icon, name: t("turn_\(turn)")) { on in Task { await Core.ask("turn", camera.id, on ? turn : "stop", 32) } } }
            }
            ScrollView(.horizontal, showsIndicators: false) {
                HStack {
                    ForEach(presets.indices, id: \.self) { i in
                        Button(presets[i]["name"] as? String ?? "") {
                            Task { await home.order("go_to", camera.id, presets[i]["id"] ?? 0) }
                        }
                    }
                    ForEach(patrols.indices, id: \.self) { i in
                        let going = patrols[i]["going"] as? Bool ?? false
                        Button("\(going ? "■" : "⟳") \(patrols[i]["name"] as? String ?? "")") {
                            Task {
                                await home.order("patrol", camera.id, patrols[i]["id"] ?? 0, !going)
                                await look()
                            }
                        }
                    }
                    ForEach(replies, id: \.0) { r in Button("💬 \(r.1)") { Task { await home.order("reply", camera.id, r.0) } } }
                }
                .buttonStyle(.bordered).padding(.horizontal)
            }
        }
    }

    private func open() {
        finish()
        viewer.open((best ? 0 : 1) + (second ? 2 : 0))
    }

    private func finish() {
        guard let done = file else { return }
        file = nil
        if viewer.save(nil) { Task { await keep(done, video: true) } } else { home.say(t("not_saved")) }
    }

    private func talk() {
        if voice != nil { return voice = nil }
        AVCaptureDeviceAccess.ask { allowed in
            guard allowed else { return home.say(t("cannot_talk")) }
            Task {
                voice = await Core.run { Voice(camera.id) }
                if voice == nil { home.say(t("cannot_talk")) }
            }
        }
    }

    private func look() async {
        func all(_ what: String) async -> [Json] {
            let answer = await Core.ask(what, camera.id)
            return answer.kind == what ? answer.value as? [Json] ?? [] : []
        }
        presets = await all("presets")
        patrols = await all("patrols")
        let said = await Core.ask("replies", camera.id)
        replies = (said.value as? [[Any]] ?? []).compactMap { r in
            guard let id = r.first as? Int, let text = r.last as? String else { return nil }
            return (id, text)
        }
        let two = await Core.ask("second_lens", camera.id)
        lenses = two.kind == "second_lens" && two.value as? Bool == true
    }
}

import AVFoundation

enum AVCaptureDeviceAccess {
    static func ask(_ then: @escaping @MainActor (Bool) -> Void) {
        AVCaptureDevice.requestAccess(for: .audio) { good in Task { @MainActor in then(good) } }
    }
}

struct Big: View {
    let icon, text: String
    let on: Bool
    let act: () -> Void

    init(_ icon: String, _ text: String, on: Bool = false, act: @escaping () -> Void) {
        (self.icon, self.text, self.on, self.act) = (icon, text, on, act)
    }

    var body: some View {
        Button(action: act) {
            VStack(spacing: 6) {
                Image(systemName: icon).font(.title2)
                Text(t(text)).font(.caption).multilineTextAlignment(.center)
            }
            .frame(maxWidth: .infinity, minHeight: 64)
            .background(on ? AnyShapeStyle(.tint) : AnyShapeStyle(.quaternary), in: RoundedRectangle(cornerRadius: 12))
            .foregroundStyle(on ? AnyShapeStyle(.white) : AnyShapeStyle(.primary))
        }
        .buttonStyle(.plain)
    }
}

/// Moves the camera while it is pressed.
struct Hold: View {
    let icon, name: String
    let act: (Bool) -> Void
    @State private var held = false

    var body: some View {
        Image(systemName: icon).font(.title2).frame(width: 44, height: 44)
            .background(held ? AnyShapeStyle(.tint) : AnyShapeStyle(.quaternary), in: Circle())
            .gesture(
                DragGesture(minimumDistance: 0)
                    .onChanged { _ in if !held { held = true; act(true) } }
                    .onEnded { _ in held = false; act(false) }
            )
            .accessibilityLabel(name).accessibilityAddTraits(.isButton)
            // Without a finger on it, it moves a little.
            .accessibilityAction {
                act(true)
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { act(false) }
            }
    }
}

/// What a camera has recorded in a day.
struct RecordingsView: View {
    let camera: Camera
    @EnvironmentObject private var home: Home
    @State private var day = Date()
    @State private var events: [Piece]?
    @State private var files: [Piece] = []
    @State private var only = ""

    struct Piece: Identifiable, Hashable {
        let from, to: String
        let seen: [String]
        var id: String { "\(from)/\(to)" }
        var text: String { "\(from.suffix(8)) – \(to.suffix(8))" }

        init?(_ raw: Any) {
            guard let parts = raw as? [Any], parts.count > 1, let a = parts[0] as? String, let b = parts[1] as? String else { return nil }
            (from, to, seen) = (a, b, parts.count > 2 ? parts[2] as? [String] ?? [] : [])
        }
    }

    var body: some View {
        List {
            DatePicker(t("recordings"), selection: $day, in: ...Date(), displayedComponents: .date)
            if let events {
                if events.isEmpty, files.isEmpty { Text(t("nothing_recorded")) }
                // Some cameras do not say what they saw.
                if !events.isEmpty { kinds(events) }
                let wanted = { (p: Piece) in events.isEmpty || only.isEmpty || p.seen.contains(only) }
                let those = Array(events.filter(wanted).reversed())
                if those.isEmpty, !events.isEmpty { Text(t("nothing_like_it")) }
                ForEach(those) { row($0, whole: false) }
                let whole = Array(files.filter(wanted).reversed())
                if !whole.isEmpty { Section(t("whole_files")) { ForEach(whole) { row($0, whole: true) } } }
            } else {
                ProgressView()
            }
        }
        .navigationTitle(camera.name).navigationBarTitleDisplayMode(.inline)
        .task(id: day) {
            events = nil
            let d = Calendar(identifier: .gregorian).dateComponents([.year, .month, .day], from: day)
            let answer = await Core.ask("recordings", camera.id, [d.year!, d.month!, d.day!], "main")
            if let problem = answer.problem { home.say(word("problem", problem)) }
            let o = answer.value as? Json ?? [:]
            files = (o["files"] as? [Any] ?? []).compactMap(Piece.init)
            events = (o["events"] as? [Any] ?? []).compactMap(Piece.init)
        }
    }

    /// What to list: everything, or only what was made by something. With how many there are of each.
    private func kinds(_ events: [Piece]) -> some View {
        let all = (Self.main + events.flatMap(\.seen) + [only]).reduce(into: [String]()) { if !$1.isEmpty, !$0.contains($1) { $0.append($1) } }
        // All in sight, in as many lines as they need.
        return LazyVGrid(columns: [GridItem(.adaptive(minimum: 140), spacing: 8)], spacing: 8) {
            ForEach([""] + all, id: \.self) { k in
                let many = k.isEmpty ? events.count : events.filter { $0.seen.contains(k) }.count
                let name = k.isEmpty ? t("all") : word("kind", k)
                Button { only = k } label: {
                    HStack(spacing: 6) {
                        if !k.isEmpty { Drawing(what: k) }
                        Text(name).lineLimit(1).minimumScaleFactor(0.8)
                        Text("\(many)").foregroundStyle(.secondary)
                    }
                    .font(.subheadline).padding(.horizontal, 10).frame(maxWidth: .infinity, minHeight: 36)
                    .background(only == k ? AnyShapeStyle(Color.leaf.opacity(0.22)) : AnyShapeStyle(Color(.tertiarySystemFill)), in: Capsule())
                }
                .buttonStyle(.plain).accessibilityLabel("\(name): \(many)").accessibilityAddTraits(only == k ? .isSelected : [])
            }
        }
    }

    /// What is always offered, as it is what cameras tell apart.
    private static let main = ["motion", "people", "dog_cat", "vehicle"]

    private func row(_ p: Piece, whole: Bool) -> some View {
        let names = (p.seen.isEmpty && !whole ? ["motion"] : p.seen).map { word("seen", $0) }.joined(separator: ", ")
        return NavigationLink { PlayView(camera: camera, piece: p) } label: {
            HStack(spacing: 12) {
                if !whole { Drawing(what: p.seen.first ?? "motion").frame(width: 26) }
                VStack(alignment: .leading) {
                    if !whole { Text(names) }
                    Text(p.text).monospacedDigit().font(whole ? .body : .caption).foregroundStyle(whole ? .primary : .secondary)
                }
                if whole {
                    Spacer()
                    HStack(spacing: 4) { ForEach(p.seen, id: \.self) { Drawing(what: $0) } }
                        .font(.footnote).accessibilityElement().accessibilityLabel(names)
                }
            }
        }
    }
}

/// The drawing and the colour of what was seen: the same ones in every app.
struct Drawing: View {
    let what: String

    var body: some View {
        let (name, color): (String, Color) = switch what {
        case "people": ("figure.stand", Color(red: 0.18, green: 0.53, blue: 0.87))
        case "face": ("face.smiling", Color(red: 0.18, green: 0.53, blue: 0.87))
        case "dog_cat": ("pawprint.fill", Color(red: 0.85, green: 0.51, blue: 0.17))
        case "vehicle": ("car.fill", Color(red: 0.56, green: 0.39, blue: 0.88))
        case "visitor": ("bell.fill", Color(red: 0.79, green: 0.31, blue: 0.49))
        case "package": ("shippingbox.fill", Color(red: 0.66, green: 0.45, blue: 0.23))
        case "cry": ("waveform", Color(red: 0.79, green: 0.31, blue: 0.49))
        case "other": ("exclamationmark.circle", .secondary)
        default: ("figure.walk.motion", .secondary)
        }
        Image(systemName: name).foregroundStyle(color)
    }
}

struct PlayView: View {
    let piece: RecordingsView.Piece
    @StateObject private var viewer: Viewer
    @State private var paused = false
    @State private var speed = 1.0
    /// The light one comes sooner from outside.
    @State private var best = false
    @State private var file: URL?

    init(camera: Camera, piece: RecordingsView.Piece) {
        self.piece = piece
        _viewer = StateObject(wrappedValue: Viewer(camera.id, times: piece.id))
    }

    var body: some View {
        VStack(spacing: 16) {
            Screen(viewer: viewer).aspectRatio(16 / 9, contentMode: .fit).overlay {
                if let problem = viewer.state.problem {
                    Text(word("problem", problem)).foregroundStyle(.white)
                } else if !viewer.state.playing, !viewer.state.over {
                    ProgressView().tint(.white)
                }
            }
            Text(Duration.seconds(viewer.state.at).formatted(.time(pattern: .minuteSecond))).monospacedDigit()
            HStack(spacing: 20) {
                Button { paused.toggle() } label: { Image(systemName: paused ? "play.fill" : "pause.fill").font(.title) }
                Picker("", selection: $speed) { ForEach([0.5, 1, 2, 4, 8], id: \.self) { Text("\($0.formatted())×").tag($0) } }
                Button(t("record_here")) {
                    if let done = file {
                        file = nil
                        if viewer.save(nil) { Task { await keep(done, video: true) } }
                    } else {
                        let to = temporary("mp4")
                        if viewer.save(to) { file = to }
                    }
                }
                .buttonStyle(.bordered).tint(file == nil ? nil : .red)
            }
            Picker(t("best"), selection: $best) {
                Text(t("fluent")).tag(false)
                Text(t("best")).tag(true)
            }
            .pickerStyle(.segmented).padding(.horizontal).disabled(file != nil)
            Spacer()
        }
        .onChange(of: best) { viewer.open($0 ? 0 : 1) }
        .navigationTitle(piece.text).navigationBarTitleDisplayMode(.inline)
        .onAppear { viewer.hearing = true; viewer.open(best ? 0 : 1) }
        .onDisappear {
            if let done = file, viewer.save(nil) { Task { await keep(done, video: true) } }
            viewer.close()
        }
        .onChange(of: paused) { viewer.pace(paused: $0, speed: speed) }
        .onChange(of: speed) { viewer.pace(paused: paused, speed: $0) }
    }
}
