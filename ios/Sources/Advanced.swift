import SwiftUI

/// What only some cameras have: where they go back to, their chimes, and the scenes of a hub of the maker.
struct Extras: View {
    let camera: Camera
    @EnvironmentObject private var home: Home
    @State private var chimes: [Json] = []
    @State private var watch: (on: Bool, seconds: Int)?
    @State private var scenes: [(id: Int?, name: String)] = []
    @State private var scene: Int?

    var body: some View {
        Section { NavigationLink(t("advanced")) { DocumentsScreen(camera: camera) } }
            .task { await look() }
        if let watch {
            Section(t("move")) {
                Toggle(t("watch_point"), isOn: .init(get: { watch.on }, set: { point($0, watch.seconds) }))
                if watch.on {
                    Slide(name: t("watch_point_seconds"), value: watch.seconds, range: 10...300) { point(true, $0) }
                }
                Button(t("watch_point_here")) { point(true, watch.seconds, here: true) }
            }
        }
        ForEach(chimes.indices, id: \.self) { i in chime(chimes[i]) }
        if !scenes.isEmpty {
            Section {
                Picker(t("scenes"), selection: .init(get: { scene }, set: { new in
                    order("set_scene", camera.device, new as Any? ?? NSNull())
                })) {
                    ForEach(scenes, id: \.id) { Text($0.name).tag($0.id) }
                }
            }
        }
    }

    @ViewBuilder private func chime(_ c: Json) -> some View {
        let id = c["id"] as? Int ?? 0
        let sounds = c["sounds"] as? [[Any]] ?? []
        Section("\(t("chimes")): \(c["name"] as? String ?? "")") {
            Slide(name: t("chime_volume"), value: c["volume"] as? Int ?? 0, range: 0...4) { set(c, "volume", $0) }
            Toggle(t("chime_led"), isOn: .init(get: { c["led"] as? Bool ?? false }, set: { set(c, "led", $0) }))
            ForEach(sounds.indices, id: \.self) { i in
                Toggle(word("seen", sounds[i].first as? String ?? ""), isOn: .init(
                    get: { sounds[i].count > 1 && sounds[i][1] as? Bool == true },
                    set: { on in
                        var new = sounds
                        if new[i].count > 1 { new[i][1] = on }
                        set(c, "sounds", new)
                    }
                ))
            }
            Button(t("chime_ring")) { order("ring", camera.id, id, 1) }
            Button(t("chime_silence")) { order("silence_chime", camera.id, id, 3600) }
        }
    }

    private func set(_ chime: Json, _ what: String, _ value: Any) {
        order("set_chime", camera.id, chime.merging([what: value]) { $1 })
    }

    private func point(_ on: Bool, _ seconds: Int, here: Bool = false) {
        order("set_watch_point", ["camera": camera.id, "on": on, "seconds": seconds, "here": here] as Json)
    }

    private func order(_ name: String, _ with: Any...) {
        Task {
            switch with.count {
            case 1: await home.order(name, with[0])
            case 2: await home.order(name, with[0], with[1])
            default: await home.order(name, with[0], with[1], with[2])
            }
            await look()
        }
    }

    private func look() async {
        if case let a = await Core.ask("chimes", camera.id), a.kind == "chimes" { chimes = a.value as? [Json] ?? [] }
        if case let a = await Core.ask("watch_point", camera.id), a.kind == "watch_point", let w = a.value as? [Any], w.count == 2 {
            watch = (w[0] as? Bool ?? false, w[1] as? Int ?? 60)
        }
        if case let a = await Core.ask("scenes", camera.device), a.kind == "scenes", let s = a.value as? [Any], s.count == 2 {
            scene = s[0] as? Int
            let all = (s[1] as? [[Any]] ?? []).compactMap { one -> (id: Int?, name: String)? in
                guard one.count == 2, let id = one[0] as? Int, let name = one[1] as? String else { return nil }
                return (id, name)
            }
            scenes = [(nil, t("no_scene"))] + all
        }
    }
}

/// A number that is sent when the finger leaves it.
private struct Slide: View {
    let name: String
    let value: Int
    let range: ClosedRange<Double>
    let done: (Int) -> Void
    @State private var now: Double?

    var body: some View {
        VStack(alignment: .leading) {
            LabeledContent(name, value: "\(Int(now ?? Double(value)))")
            Slider(value: .init(get: { now ?? Double(value) }, set: { now = $0 }), in: range, step: 1) { moving in
                if !moving, let n = now { done(Int(n)) }
            }
            .accessibilityLabel(name)
        }
    }
}

/// Everything else that a camera lets change, as it says it.
struct DocumentsScreen: View {
    let camera: Camera
    @State private var names: [String]?

    var body: some View {
        Form {
            Text(t("advanced_about")).font(.callout).foregroundStyle(.secondary)
            if let names {
                ForEach(names, id: \.self) { n in
                    // Those with an asterisk can only be read.
                    let name = n.replacingOccurrences(of: "*", with: "")
                    NavigationLink { DocumentScreen(camera: camera, name: name, writes: name == n) } label: {
                        VStack(alignment: .leading) {
                            Text(word("doc", name))
                            if name != n { Text(t("only_read")).font(.caption).foregroundStyle(.secondary) }
                        }
                    }
                }
            } else {
                ProgressView()
            }
        }
        .navigationTitle(t("advanced")).navigationBarTitleDisplayMode(.inline)
        .task { names = await Core.ask("documents", camera.id).value as? [String] ?? [] }
    }
}

private struct DocumentScreen: View {
    let camera: Camera
    let name: String
    let writes: Bool
    @EnvironmentObject private var home: Home
    @State private var fields: [Field]?
    @State private var editing: Field?
    @State private var doubt: Field?
    @State private var text = ""

    struct Field: Identifiable {
        let path: String
        var value: String
        var id: String { path }
        var name: String { String(path.split(separator: "/").last ?? "") }
        var place: String { path.split(separator: "/").dropFirst().dropLast().joined(separator: "/") }
        var secret: Bool { name.lowercased().contains("password") || name.lowercased() == "key" }
        var short: String { secret && !value.isEmpty ? "••••••" : String(value.prefix(24)) }
        var isSwitch: Bool { name.lowercased().contains("enable") && ["0", "1"].contains(value) }
    }

    var body: some View {
        Form {
            if let fields { ForEach(fields.filter { $0.name != "channelId" }, content: row) } else { ProgressView() }
        }
        .navigationTitle(word("doc", name)).navigationBarTitleDisplayMode(.inline)
        .task { await look() }
        .alert(editing?.name ?? "", isPresented: .init(get: { editing != nil }, set: { if !$0 { editing = nil } }), presenting: editing) { f in
            TextField(f.name, text: $text).textInputAutocapitalization(.never).autocorrectionDisabled()
            Button(t("save")) { change(Field(path: f.path, value: text)) }
            Button(t("cancel"), role: .cancel) {}
        }
        .background {
            Color.clear.alert(t("save"), isPresented: .init(get: { doubt != nil }, set: { if !$0 { doubt = nil } }), presenting: doubt) { f in
                Button(t("save"), role: .destructive) { save(f) }
                Button(t("cancel"), role: .cancel) {}
            } message: { _ in Text(t("may_be_lost")) }
        }
    }

    @ViewBuilder private func row(_ f: Field) -> some View {
        let label = VStack(alignment: .leading) {
            Text(f.name)
            if !f.place.isEmpty { Text(f.place).font(.caption).foregroundStyle(.secondary) }
        }
        if writes, f.isSwitch {
            Toggle(isOn: .init(get: { f.value == "1" }, set: { change(Field(path: f.path, value: $0 ? "1" : "0")) })) { label }
        } else {
            Button { (text, editing) = (f.secret ? "" : f.value, f) } label: { LabeledContent { Text(f.short) } label: { label } }
                .disabled(!writes)
        }
    }

    private func change(_ f: Field) {
        // With a mistake in these, somebody has to go to where the camera is.
        if ["wifi", "network"].contains(name) {
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.4) { doubt = f }
        } else {
            save(f)
        }
    }

    private func save(_ f: Field) {
        Task {
            await home.order("set_document", camera.id, name, [["path": f.path, "value": f.value]])
            // As the camera has left it.
            await look()
        }
    }

    private func look() async {
        let answer = await Core.ask("document", camera.id, name)
        if let problem = answer.problem { home.say(word("problem", problem)) }
        fields = (answer.value as? [Json] ?? []).compactMap { o in
            guard let path = o["path"] as? String, let value = o["value"] as? String else { return nil }
            return Field(path: path, value: value)
        }
    }
}

/// How the two streams of a camera are set, to choose among what it can do.
struct Qualities: View {
    let camera: Camera
    @EnvironmentObject private var home: Home
    @State private var now: [String: Json] = [:]
    @State private var able: [String: [Json]] = [:]

    var body: some View {
        Section {
            ForEach(["main", "sub"].filter { now[$0] != nil }, id: \.self) { which in
                let current = text(now[which] ?? [:])
                let all = (able[which] ?? []).reduce(into: [current]) { list, e in
                    if !list.contains(text(e)) { list.append(text(e)) }
                }
                Picker(t("quality_\(which)"), selection: .init(get: { current }, set: { put(which, $0) })) {
                    ForEach(all, id: \.self) { Text($0).tag($0) }
                }
                .pickerStyle(.navigationLink)
            }
        } header: { Text(t("quality")) } footer: { Text(t("quality_real")) }
            .task { await look() }
    }

    private func text(_ e: Json) -> String {
        let n = { (name: String) in e[name] as? Int ?? 0 }
        return "\(n("width"))×\(n("height")) · \(n("fps")) fps · \(n("kbps")) kbit/s"
    }

    private func put(_ which: String, _ chosen: String) {
        guard let old = now[which], var new = able[which]?.first(where: { text($0) == chosen }) else { return }
        // Only the size, the speed and the bitrate are of what it can do; the rest stays.
        (new["codec"], new["audio"]) = (old["codec"], old["audio"])
        now[which] = new
        Task {
            await home.order("set_quality", camera.id, which, new, done: t("done"))
            await look()
        }
    }

    private func look() async {
        let set = await Core.ask("encodings", camera.id)
        guard set.kind == "encodings", let both = set.value as? Json else { return }
        now = both.compactMapValues { $0 as? Json }
        let can = await Core.ask("qualities", camera.id)
        guard can.kind == "qualities", let lists = can.value as? [[Json]], lists.count == 2 else { return }
        able = ["main": lists[0], "sub": lists[1]]
    }
}
