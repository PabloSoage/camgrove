import LocalAuthentication
import SwiftUI
import UserNotifications

struct SettingsTab: View {
    @EnvironmentObject private var home: Home
    @AppStorage("lock") private var lock = false

    var body: some View {
        List {
            ForEach(home.devices) { d in
                let cameras = home.cameras.filter { $0.device == d.id }
                Section {
                    // One that has never been reached has no cameras yet, and it can be taken away.
                    if d.recorder || cameras.isEmpty {
                        NavigationLink { DeviceScreen(id: d.id) } label: {
                            VStack(alignment: .leading) {
                                Text(d.name).font(.headline)
                                let connected = t("connected_count", "\(cameras.filter(\.online).count)", "\(cameras.count)")
                                Text(d.problem.map { word("problem", $0) } ?? connected).font(.caption)
                                    .foregroundStyle(d.problem == nil ? Color.secondary : .alarm)
                            }
                        }
                        .accessibilityIdentifier("manage \(d.name)")
                    }
                    ForEach(cameras) { c in
                        NavigationLink { CameraSettings(camera: c) } label: {
                            LabeledContent(c.name, value: c.online ? "" : t("offline"))
                        }
                    }
                }
            }
            Section {
                NavigationLink(t(home.devices.isEmpty ? "add_camera" : "add_another")) { AddCamera() }
                NavigationLink(t("groups")) { GroupsScreen() }
            }
            Section(t("modes")) {
                ForEach(home.modes.keys.sorted(), id: \.self) { m in NavigationLink(m) { ModeScreen(old: m) } }
                NavigationLink(t("new_mode")) { ModeScreen(old: nil) }
            }
            Section {
                ForEach(home.guards, id: \.name) { g in
                    HStack {
                        NavigationLink(g.name) { GuardScreen(old: g.name) }
                        Toggle(g.name, isOn: .init(get: { g.on }, set: { on in
                            var new = g
                            new.on = on
                            Task { [new] in await home.order("set_guard", new.json); await home.refresh() }
                        }))
                        .labelsHidden()
                    }
                }
                NavigationLink(t("new_guard")) { GuardScreen(old: nil) }
            } header: { Text(t("guards")) } footer: { Text(t("guards_detail")) }
            Section(t("hub")) { NavigationLink(home.hub ?? t("hub_none")) { HubScreen() } }
            Section {
                Button(t("allow_notifications")) {
                    UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound]) { _, _ in }
                }
                Toggle(isOn: .init(get: { lock }, set: turnLock)) {
                    VStack(alignment: .leading) {
                        Text(t("lock"))
                        Text(t("lock_detail")).font(.caption).foregroundStyle(.secondary)
                    }
                }
            }
            Section {
                let version = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? ""
                Link(t("version", version), destination: URL(string: "https://github.com/PabloSoage/camgrove/releases")!)
            }
        }
        .navigationTitle(t("settings"))
    }

    private func turnLock(_ on: Bool) {
        let context = LAContext()
        guard context.canEvaluatePolicy(.deviceOwnerAuthentication, error: nil) else { return home.say(t("lock_none")) }
        context.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: t("lock_ask")) { good, _ in
            if good { Task { @MainActor in lock = on } }
        }
    }
}

struct AddCamera: View {
    @EnvironmentObject private var home: Home
    @Environment(\.dismiss) private var dismiss
    @State private var found: [String]?
    @State private var host = ""
    @State private var user = "admin"
    @State private var password = ""
    @State private var adding = false
    @Environment(\.openURL) private var open

    var body: some View {
        Form {
            Section(t("found_here")) {
                if let found {
                    if found.isEmpty { Text(t("none_found")) }
                    ForEach(found, id: \.self) { a in
                        Button { host = a } label: {
                            HStack {
                                Text(a)
                                Spacer()
                                if home.devices.contains(where: { $0.host == a }) { Text(t("already_added")).font(.caption) }
                                if host == a { Image(systemName: "checkmark") }
                            }
                        }
                    }
                    Button(t("search_again")) { Task { await search() } }
                } else {
                    HStack { Text(t("searching")); Spacer(); ProgressView() }
                }
            }
            Section {
                Scanner { text in
                    // The link of a hub goes where all of them do.
                    if text.hasPrefix("camgrove://"), let link = URL(string: text) { open(link) } else { host = text }
                }
            }
            Section {
                TextField(t("address"), text: $host).accessibilityIdentifier("address")
                TextField(t("user"), text: $user)
                SecureField(t("password"), text: $password).accessibilityIdentifier("password")
            } footer: { Text(t("password_detail")) }
                .textInputAutocapitalization(.never).autocorrectionDisabled()
            Button(t(adding ? "connecting" : "add"), action: add).disabled(host.isEmpty || adding).accessibilityIdentifier("add")
        }
        .navigationTitle(t("add_camera"))
        .task { await search() }
    }

    private func search() async {
        found = nil
        found = await Core.ask("discover").value as? [String] ?? []
    }

    private func add() {
        adding = true
        let parts = host.trimmingCharacters(in: .whitespaces).split(separator: ":")
        let login: Json = [
            "host": String(parts[0]), "port": parts.count > 1 ? Int(parts[1]) ?? 9000 : 9000, "user": user, "password": password,
        ]
        Task {
            let good = await home.order("add_device", login)
            adding = false
            if good {
                await home.refresh()
                dismiss()
            }
        }
    }
}

struct HubScreen: View {
    @EnvironmentObject private var home: Home
    @State private var link = ""

    var body: some View {
        Form {
            Text(t("hub_detail"))
            if let hub = home.hub {
                Section(hub) {
                    Button(t("hub_leave"), role: .destructive) { Task { await home.use(hub: nil) } }
                    Text(t("hub_leave_detail")).font(.caption)
                }
            } else {
                Scanner { text in if text.hasPrefix("camgrove://") { link = text } else { home.say(t("scan_nothing")) } }
                SecureField(t("hub_link"), text: $link)
                Button(t("use_a_hub")) { Task { await home.use(hub: link.trimmingCharacters(in: .whitespacesAndNewlines)) } }
                    .disabled(!link.contains("camgrove://"))
            }
        }
        .navigationTitle(t("hub"))
    }
}

struct GroupsScreen: View {
    @EnvironmentObject private var home: Home
    @State private var name = ""
    @State private var chosen: Set<String> = []

    var body: some View {
        Form {
            ForEach(home.groups.keys.sorted(), id: \.self) { g in
                HStack {
                    VStack(alignment: .leading) {
                        Text(g)
                        Text((home.groups[g] ?? []).map(home.name).joined(separator: ", ")).font(.caption).foregroundStyle(.secondary)
                    }
                    Spacer()
                    Button(t("change")) { (name, chosen) = (g, Set(home.groups[g] ?? [])) }.buttonStyle(.borderless)
                    Button(t("remove"), role: .destructive) { save(g, []) }.buttonStyle(.borderless)
                }
            }
            Section(t("new_group")) {
                TextField(t("name"), text: $name)
                ForEach(home.cameras) { c in
                    Toggle(c.name, isOn: .init(
                        get: { chosen.contains(c.id) }, set: { if $0 { chosen.insert(c.id) } else { chosen.remove(c.id) } }
                    ))
                }
                Button(t("save")) { save(name, Array(chosen)) }.disabled(name.isEmpty || chosen.isEmpty)
            }
        }
        .navigationTitle(t("groups"))
    }

    private func save(_ group: String, _ cameras: [String]) {
        Task {
            await home.order("set_group", group, cameras)
            (name, chosen) = ("", [])
            await home.refresh()
        }
    }
}

struct CameraSettings: View {
    let camera: Camera
    @EnvironmentObject private var home: Home
    @Environment(\.dismiss) private var dismiss
    @State private var settings: [Setting]?
    @State private var page = "general"
    @StateObject private var care = Care()
    @State private var health: Json = [:]
    @State private var asking: Question?

    struct Question {
        let text, detail: String
        let act: () async -> Void
    }

    private var device: Device? { home.devices.first { $0.id == camera.device } }

    var body: some View {
        Form {
            Pages(all: ["general", "image", "light", "recording"] + (device?.recorder == false ? ["notices", "clock", "network"] : []) + ["more"], now: $page)
            if page == "more" { Extras(camera: camera) }
            if page == "image" { Qualities(camera: camera) }
            if page == "general" {
                Section {
                    ForEach((home.switches[camera.id] ?? [:]).keys.sorted(), id: \.self) { a in
                        Toggle(t("action_\(a)"), isOn: .init(
                            get: { home.switches[camera.id]?[a] ?? false },
                            set: { on in Task { await home.act(a, on, to: ["these": [camera.id]]); await home.refresh() } }
                        ))
                    }
                }
                Section {
                    NavigationLink { DetectionScreen(camera: camera) } label: {
                        VStack(alignment: .leading) {
                            Text(t("section_detection"))
                            Text(t("when_it_alerts")).font(.caption).foregroundStyle(.secondary)
                        }
                    }
                }
                if !health.isEmpty { Section(t("health")) { state } }
            }
            if page == "image" || page == "light" || page == "recording" || page == "general" {
                // Those of the detectors have a page of their own.
                let theirs = page == "general" ? "alerts" : page
                if settings == nil { ProgressView() }
                SettingRows(all: $settings, page: theirs) { s in
                    Task { await home.order("set", camera.id, s.id, s.value) }
                }
            }
            if page == "image" { HiddenAreas(camera: camera) }
            if page == "general", home.mail {
                Button(t("mail_here")) { ask("mail_here", "mail_here_detail") { await home.order("mail_here", camera.id, done: t("done")) } }
            }
            if let device {
                if !device.recorder {
                    Machine(device: device, page: page, care: care)
                } else if page == "general" {
                    Section { NavigationLink(t("belongs", device.name)) { DeviceScreen(id: device.id) } }
                }
            }
        }
        .navigationTitle(camera.name).navigationBarTitleDisplayMode(.inline)
        .modifier(CareQuestions(care: care, device: device?.recorder == false ? device : nil) { dismiss() })
        .alert(asking?.text ?? "", isPresented: .init(get: { asking != nil }, set: { if !$0 { asking = nil } }), presenting: asking) { q in
            Button(q.text, role: .destructive) { Task { await q.act() } }
            Button(t("cancel"), role: .cancel) {}
        } message: { Text($0.detail) }
        .task {
            health = await Core.ask("health", camera.id).value as? Json ?? [:]
            let answer = await Core.ask("settings", camera.id)
            if let problem = answer.problem { home.say(word("problem", problem)) }
            settings = (answer.value as? [Json] ?? []).compactMap(Setting.init)
        }
    }

    private func ask(_ text: String, _ detail: String = "", _ act: @escaping () async -> Void) {
        asking = Question(text: t(text), detail: detail.isEmpty ? camera.name : t(detail), act: act)
    }

    @ViewBuilder private var state: some View {
        if let b = health["battery"] as? Int { LabeledContent(t("battery"), value: "\(b) %") }
        if let w = health["wifi"] as? Int { LabeledContent(t("wifi"), value: w < 0 ? "\(w) dBm" : "\(w)/4") }
        if let d = health["disk"] as? [Double], d.count == 2 {
            LabeledContent(t("disk"), value: String(format: "%.0f / %.0f GB", d[1] / 1000, d[0] / 1000))
        }
    }
}

/// Something that can be changed, as the core gives it (crates/baichuan/src/settings.rs).
struct Setting: Identifiable {
    let id, section, page, kind: String
    /// Its section is changed as a whole, when somebody says so.
    let together: Bool
    let range: ClosedRange<Double>
    let choices: [String]
    var value: String

    init?(_ o: Json) {
        guard let id = o["id"] as? String, let section = o["section"] as? String, let value = o["value"] as? String else { return nil }
        let kind = o["kind"] as? Json
        let with = kind?.first?.value as? [Any] ?? []
        let ends = with.compactMap { $0 as? Double }
        (self.id, self.section, self.value) = (id, section, value)
        page = o["page"] as? String ?? ""
        together = o["together"] as? Bool ?? false
        self.kind = kind?.keys.first ?? o["kind"] as? String ?? "text"
        range = ends.count == 2 && ends[0] < ends[1] ? ends[0]...ends[1] : 0...1
        choices = with.compactMap { $0 as? String }
    }
}

/// The names of the pages, to go from one to another.
struct Pages: View {
    let all: [String]
    @Binding var now: String

    var body: some View {
        // All of them are in sight.
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 105), spacing: 8)], spacing: 8) {
            ForEach(all, id: \.self) { p in
                Button { now = p } label: {
                    Text(word("page", p)).font(.footnote).lineLimit(1).minimumScaleFactor(0.7).padding(.horizontal, 8)
                        .frame(maxWidth: .infinity, minHeight: 36)
                        .background(now == p ? AnyShapeStyle(.tint) : AnyShapeStyle(.quaternary), in: Capsule())
                        .foregroundStyle(now == p ? AnyShapeStyle(.white) : AnyShapeStyle(.primary))
                }
                .buttonStyle(.plain).accessibilityAddTraits(now == p ? .isSelected : [])
            }
        }
        .listRowInsets(EdgeInsets()).listRowBackground(Color.clear)
    }
}

/// The settings of a page, by sections. Those that go together are only given when they are saved.
struct SettingRows: View {
    @Binding var all: [Setting]?
    /// As they are where they are kept, for what is saved as a whole.
    var sent: [Setting] = []
    let page: String
    let send: (Setting) -> Void
    var save: ([Setting]) -> Void = { _ in }

    var body: some View {
        let ours = (all ?? []).filter { $0.page == page && $0.section != "detector" }
        ForEach(ours.map(\.section).reduce(into: [String]()) { if !$0.contains($1) { $0.append($1) } }, id: \.self) { name in
            let those = ours.filter { $0.section == name }
            Section {
                ForEach(those, content: row)
                if those.contains(where: \.together) {
                    let new = those.filter { s in sent.contains { $0.id == s.id && $0.value != s.value } }
                    Button(t("save")) { save(new) }.disabled(new.isEmpty)
                    if !new.isEmpty { Text(t("unsaved")).font(.caption).foregroundStyle(.secondary) }
                }
            } header: { Text(word("section", name)) } footer: {
                if t("about_\(name)") != "about_\(name)" { Text(t("about_\(name)")) }
            }
        }
    }

    @ViewBuilder private func row(_ s: Setting) -> some View {
        let value = Binding<String>(
            get: { all?.first { $0.id == s.id }?.value ?? s.value },
            set: { v in if let i = all?.firstIndex(where: { $0.id == s.id }) { all?[i].value = v } }
        )
        let name = word("set", s.id)
        switch s.kind {
        case "on_off":
            Toggle(name, isOn: .init(get: { value.wrappedValue == "1" }, set: { value.wrappedValue = $0 ? "1" : "0"; done(s.id) }))
        case "range":
            VStack(alignment: .leading) {
                LabeledContent(name, value: value.wrappedValue)
                Slider(value: .init(
                    get: { Double(value.wrappedValue) ?? s.range.lowerBound }, set: { value.wrappedValue = String(Int($0)) }
                ), in: s.range, step: 1) { if !$0 { done(s.id) } }
            }
        case "choice":
            Picker(name, selection: .init(get: { value.wrappedValue }, set: { value.wrappedValue = $0; done(s.id) })) {
                ForEach(s.choices, id: \.self) { Text(word("choice", $0)).tag($0) }
            }
        case "secret":
            VStack(alignment: .leading) {
                LabeledContent(name) { SecureField(name, text: value).multilineTextAlignment(.trailing).onSubmit { done(s.id) } }
                Text(t("password_kept")).font(.caption).foregroundStyle(.secondary)
            }
        case "number":
            LabeledContent(name) {
                TextField(name, text: value).multilineTextAlignment(.trailing).keyboardType(.numbersAndPunctuation).onSubmit {
                    if let n = Double(value.wrappedValue), s.range.contains(n) { done(s.id) }
                }
            }
        default:
            LabeledContent(name) {
                TextField(name, text: value).multilineTextAlignment(.trailing).textInputAutocapitalization(.never)
                    .autocorrectionDisabled().onSubmit { done(s.id) }
            }
        }
    }

    private func done(_ id: String) {
        if let s = all?.first(where: { $0.id == id }), !s.together { send(s) }
    }
}

/// Who can enter a camera with its password.
struct UsersScreen: View {
    let device: String
    @EnvironmentObject private var home: Home
    @State private var users: [Json]?
    @State private var problem: String?
    @State private var name = ""
    @State private var password = ""
    @State private var admin = false
    @State private var renewing: String?
    @State private var removing: String?

    var body: some View {
        Form {
            if let problem { Text(word("problem", problem)) }
            if let users {
                ForEach(users.indices, id: \.self) { i in
                    let who = users[i]["name"] as? String ?? ""
                    HStack {
                        VStack(alignment: .leading) {
                            Text(who)
                            Text(t(users[i]["admin"] as? Bool == true ? "user_admin" : "user_looks")).font(.caption).foregroundStyle(.secondary)
                        }
                        Spacer()
                        Button(t("new_password")) { (renewing, password) = (who, "") }.buttonStyle(.borderless)
                        Button(role: .destructive) { removing = who } label: { Image(systemName: "trash") }.buttonStyle(.borderless)
                            .accessibilityLabel(t("remove"))
                    }
                }
                Section(t("new_user")) {
                    TextField(t("user"), text: $name).textInputAutocapitalization(.never).autocorrectionDisabled()
                    if renewing == nil { SecureField(t("password"), text: $password) }
                    Toggle(t("user_admin"), isOn: $admin)
                    Button(t("add")) { change(["add": [["name": name, "admin": admin] as Json, password] as [Any]]) }
                        .disabled(name.isEmpty || password.isEmpty)
                }
            } else {
                ProgressView()
            }
        }
        .navigationTitle(t("users"))
        .task { await look() }
        .alert(t("new_password"), isPresented: .init(get: { renewing != nil }, set: { if !$0 { renewing = nil } }), presenting: renewing) { who in
            SecureField(t("password"), text: $password)
            Button(t("save")) { change(["password": [who, password]]) }
            Button(t("cancel"), role: .cancel) { password = "" }
        } message: { Text($0) }
        .alert(t("remove"), isPresented: .init(get: { removing != nil }, set: { if !$0 { removing = nil } }), presenting: removing) { who in
            Button(t("remove"), role: .destructive) { change(["remove": who]) }
            Button(t("cancel"), role: .cancel) {}
        } message: { Text($0) }
    }

    private func look() async {
        let answer = await Core.ask("users", device)
        problem = answer.problem
        users = answer.value as? [Json] ?? []
    }

    private func change(_ what: Json) {
        (name, password, admin) = ("", "", false)
        Task {
            await home.order("change_user", device, what, done: t("done"))
            await look()
        }
    }
}
