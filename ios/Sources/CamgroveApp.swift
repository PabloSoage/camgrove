import LocalAuthentication
import SwiftUI
import UserNotifications

@main
struct CamgroveApp: App {
    @StateObject private var home = Home.shared
    @StateObject private var updates = Updates.shared
    @Environment(\.scenePhase) private var phase
    @AppStorage("lock") private var lock = false
    @State private var open = false
    @State private var link: String?
    private let notes = Notes()

    var body: some Scene {
        WindowGroup {
            Group {
                if lock && !open {
                    VStack(spacing: 24) {
                        Image(systemName: "lock.fill").font(.largeTitle)
                        Button(t("unlock"), action: unlock).buttonStyle(.borderedProminent)
                    }
                    .onAppear(perform: unlock)
                } else {
                    tabs
                }
            }
            .environmentObject(home)
            .tint(.leaf)
            .overlay(alignment: .bottom) { message }
            .onAppear {
                UNUserNotificationCenter.current().delegate = notes
                home.start()
                updates.start()
            }
            .sheet(isPresented: $updates.offered) { if let new = updates.new { UpdateSheet(new: new) } }
            .onOpenURL { link = $0.absoluteString }
            .alert(t("use_a_hub"), isPresented: .init(get: { link != nil }, set: { if !$0 { link = nil } }), presenting: link) { l in
                Button(t("use_a_hub")) { Task { await home.use(hub: l) } }
                Button(t("cancel"), role: .cancel) {}
            } message: { l in
                Text(t("hub_ask", l.replacingOccurrences(of: "camgrove://", with: "").components(separatedBy: "/")[0]))
            }
        }
        .onChange(of: phase) { now in
            if now == .background { open = false }
            if now == .active { Task { camgrove_retry(); await home.refresh() } }
        }
    }

    private var tabs: some View {
        TabView {
            NavigationStack { CamerasTab() }.tabItem { Label(t("cameras"), systemImage: "video.fill") }
            NavigationStack { AlertsTab() }.tabItem { Label(t("alerts"), systemImage: "bell.fill") }
            NavigationStack { SettingsTab() }.tabItem { Label(t("settings"), systemImage: "gearshape.fill") }
        }
    }

    @ViewBuilder private var message: some View {
        if let text = home.message {
            Text(text).padding().background(.regularMaterial, in: RoundedRectangle(cornerRadius: 14)).padding(.bottom, 70)
                .onTapGesture { home.message = nil }
        }
    }

    private func unlock() {
        LAContext().evaluatePolicy(.deviceOwnerAuthentication, localizedReason: t("lock_ask")) { good, _ in
            if good { Task { @MainActor in open = true } }
        }
    }
}

/// The alerts are also shown with the app open.
final class Notes: NSObject, UNUserNotificationCenterDelegate {
    func userNotificationCenter(
        _: UNUserNotificationCenter, willPresent _: UNNotification
    ) async -> UNNotificationPresentationOptions { [.banner, .sound] }
}

struct CamerasTab: View {
    @EnvironmentObject private var home: Home
    @State private var choosing = false
    @State private var looking: Bulk?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                if home.cameras.isEmpty {
                    if home.known { welcome } else { ProgressView().frame(maxWidth: .infinity) }
                } else {
                    siren
                    if !home.modes.isEmpty || !home.some.isEmpty { modes }
                    VStack(spacing: 0) { ForEach(Home.bulk, id: \.self, content: bulk) }
                        .background(Color(.secondarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: 16))
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 260), spacing: 12)], spacing: 12) {
                        ForEach(home.shown) { c in
                            NavigationLink(value: c) { Card(camera: c) }.buttonStyle(.plain).accessibilityIdentifier(c.id)
                        }
                    }
                }
            }
            .padding()
        }
        .background(Color(.systemGroupedBackground))
        .navigationTitle(t("cameras"))
        .navigationDestination(for: Camera.self) { LiveView(camera: $0) }
        .refreshable { await home.refresh() }
        .sheet(isPresented: $choosing) { SirenSheet() }
        .sheet(item: $looking) { BulkSheet(action: $0.id) }
    }

    private var welcome: some View {
        VStack(spacing: 16) {
            Text(t("welcome")).font(.title2).multilineTextAlignment(.center)
            NavigationLink(t("add_camera")) { AddCamera() }.buttonStyle(.borderedProminent)
            NavigationLink(t("use_a_hub")) { HubScreen() }
        }
        .frame(maxWidth: .infinity).padding(.top, 60)
    }

    private var siren: some View {
        TimelineView(.periodic(from: .now, by: 1)) { now in
            let sounding = home.sirensUntil > now.date
            Button {
                if sounding { Task { await home.act("siren", false, to: "all") } } else { choosing = true }
            } label: {
                let text = home.chosen.map { t("siren_of", $0.name) } ?? t("siren_all")
                Label(sounding ? t("stop_sirens") : text, systemImage: "light.beacon.max.fill")
                    .font(.headline).frame(maxWidth: .infinity, minHeight: 52)
                    .foregroundStyle(sounding ? .white : Color.alarm)
                    .background(sounding ? Color.alarm : Color.alarm.opacity(0.14), in: RoundedRectangle(cornerRadius: 16))
            }
            .buttonStyle(.plain)
        }
    }

    private var modes: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack {
                ForEach(home.modes.keys.sorted(), id: \.self) { m in
                    Button(m) { Task { await home.order("mode", m, done: t("mode_done", m)); await home.refresh() } }
                        .buttonStyle(.bordered)
                }
                if !home.some.isEmpty {
                    Picker(t("groups"), selection: $home.chosen) {
                        Text(t("all")).tag(Some?.none)
                        ForEach(home.some, id: \.self) { Text($0.name).tag(Some?.some($0)) }
                    }
                }
            }
        }
    }

    @ViewBuilder private func bulk(_ action: String) -> some View {
        let out = home.leftOut[action] ?? []
        let able = home.shown.filter { !out.contains($0.id) && home.switches[$0.id]?[action] != nil }
        let on = able.filter { home.switches[$0.id]?[action] == true }
        // A recorder may not let its cameras, whatever they say.
        let works = on.contains { home.lets($0, action) }
        let stopped = !works && able.contains { !home.lets($0, action) }
        if !able.isEmpty {
            HStack(spacing: 14) {
                Button { looking = Bulk(id: action) } label: {
                    HStack(spacing: 14) {
                        Image(systemName: Self.drawings[action] ?? "circle").frame(width: 26).foregroundStyle(works ? Color.leaf : .secondary)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(t("action_\(action)"))
                            Text(state(on.count, able.count, stopped)).font(.caption)
                                .foregroundStyle(stopped && !on.isEmpty ? Color.alarm : .secondary)
                        }
                        Spacer(minLength: 0)
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                Toggle(t("action_\(action)"), isOn: .init(get: { works }, set: { v in Task { await home.whole(action, v) } }))
                    .labelsHidden()
            }
            .padding(.horizontal, 16).padding(.vertical, 12)
        }
    }

    private static let drawings = ["email": "envelope", "siren_on_alarm": "light.beacon.max", "recording": "record.circle"]

    private func state(_ on: Int, _ all: Int, _ stopped: Bool) -> String {
        if stopped { return t("general_off") }
        if on == 0 { return t("off_in_all") }
        return on == all ? t("on_in_all") : t("on_in_some", "\(on)", "\(all)")
    }
}

/// Something that is turned on and off in many cameras.
struct Bulk: Identifiable { let id: String }

extension Color {
    /// The green of the icon, for what is on or can be touched.
    static let leaf = Color(UIColor { $0.userInterfaceStyle == .dark
        ? UIColor(red: 0.34, green: 0.73, blue: 0.56, alpha: 1) : UIColor(red: 0.12, green: 0.48, blue: 0.35, alpha: 1) })
    static let alarm = Color(red: 0.75, green: 0.22, blue: 0.17)
}

/// The switch of each recorder, and then camera by camera.
struct BulkSheet: View {
    let action: String
    @EnvironmentObject private var home: Home
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List {
                ForEach(home.devices.filter { home.general[$0.id]?[action] != nil }) { d in
                    let on = home.general[d.id]?[action] == true
                    Section {
                        Toggle(t("general_of", d.name), isOn: .init(get: { on }, set: { v in
                            Task { await home.order("set_general", d.id, action, v); await home.refresh() }
                        }))
                    } footer: {
                        Text(t(on ? "general_detail" : "general_off_detail")).foregroundStyle(on ? Color.secondary : .alarm)
                    }
                }
                Section {
                    ForEach(home.shown.filter { home.switches[$0.id]?[action] != nil }) { c in
                        Toggle(c.name, isOn: .init(get: { home.switches[c.id]?[action] == true }, set: { v in
                            Task { await home.act(action, v, to: ["these": [c.id]]) }
                        }))
                    }
                }
            }
            .navigationTitle(t("action_\(action)")).navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button(t("done")) { dismiss() } } }
        }
        .tint(.leaf)
    }
}

/// Which sirens: all but those always left out, and each can be changed.
struct SirenSheet: View {
    @EnvironmentObject private var home: Home
    @Environment(\.dismiss) private var dismiss
    @State private var chosen: Set<String> = []

    var body: some View {
        NavigationStack {
            List(home.shown) { c in
                Toggle(c.name, isOn: .init(
                    get: { chosen.contains(c.id) }, set: { if $0 { chosen.insert(c.id) } else { chosen.remove(c.id) } }
                ))
            }
            .navigationTitle(t("siren_which"))
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button(t("cancel")) { dismiss() } }
            }
            .safeAreaInset(edge: .bottom) {
                Button {
                    let these = Array(chosen)
                    Task { await home.act("siren", true, to: ["these": these]) }
                    dismiss()
                } label: { Text(t("sound_siren")).font(.title3.bold()).frame(maxWidth: .infinity, minHeight: 44) }
                    .buttonStyle(.borderedProminent).tint(.alarm).disabled(chosen.isEmpty).padding()
            }
        }
        .onAppear { chosen = Set(home.shown.map(\.id)).subtracting(home.leftOut["siren"] ?? []) }
    }
}

/// A camera at the start: its photo of now.
struct Card: View {
    let camera: Camera
    @State private var photo: UIImage?

    var body: some View {
        ZStack(alignment: .bottomLeading) {
            Color.black.aspectRatio(16 / 9, contentMode: .fit)
                .overlay { if let photo { Image(uiImage: photo).resizable().scaledToFill() } }
                .clipped()
            Text(camera.online ? camera.name : "\(camera.name) · \(t("offline"))")
                .font(.subheadline.weight(.semibold)).padding(.horizontal, 10).padding(.vertical, 5)
                .background(.black.opacity(0.6), in: RoundedRectangle(cornerRadius: 8)).foregroundStyle(.white).padding(10)
        }
        .clipShape(RoundedRectangle(cornerRadius: 16))
        .task(id: camera.online) {
            while camera.online, !Task.isCancelled {
                if let new = Home.image(await Core.ask("photo", camera.id, "sub").value) { photo = new }
                try? await Task.sleep(nanoseconds: 30_000_000_000)
            }
        }
    }
}

struct AlertsTab: View {
    @EnvironmentObject private var home: Home

    var body: some View {
        List(home.alerts) { a in
            NavigationLink {
                AlertView(alert: a)
            } label: {
                HStack {
                    Photo(alert: a).frame(width: 112, height: 63).clipShape(RoundedRectangle(cornerRadius: 6))
                    VStack(alignment: .leading) {
                        Text(a.what).font(.headline)
                        Text(a.name)
                        Text(a.at, format: .dateTime.day().month().hour().minute().second()).font(.caption).foregroundStyle(.secondary)
                    }
                }
            }
        }
        .overlay { if home.alerts.isEmpty { Text(t("no_alerts")).foregroundStyle(.secondary).padding() } }
        .navigationTitle(t("alerts"))
        .refreshable { await home.refresh() }
    }
}

struct Photo: View {
    let alert: Alert
    @EnvironmentObject private var home: Home

    var body: some View {
        ZStack {
            Color.black
            if let photo = home.photos[alert.id] { Image(uiImage: photo).resizable().scaledToFit() }
        }
        .task {
            guard home.photos[alert.id] == nil else { return }
            home.photos[alert.id] = Home.image(await Core.ask("alert_photo", alert.id).value)
        }
    }
}

struct AlertView: View {
    let alert: Alert
    @EnvironmentObject private var home: Home

    var body: some View {
        VStack {
            Photo(alert: alert)
            if let camera = home.cameras.first(where: { $0.id == alert.camera }) {
                HStack {
                    NavigationLink(t("live")) { LiveView(camera: camera) }.buttonStyle(.borderedProminent)
                    Button(t("sound_siren"), role: .destructive) {
                        Task { await home.act("siren", true, to: ["these": [camera.id]]) }
                    }
                    .buttonStyle(.bordered)
                }
                .padding()
            }
        }
        .navigationTitle("\(alert.name): \(alert.what)").navigationBarTitleDisplayMode(.inline)
    }
}
