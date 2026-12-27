import LocalAuthentication
import SwiftUI
import UserNotifications

@main
struct CamgroveApp: App {
    @StateObject private var home = Home.shared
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
            .tint(Color(red: 0.08, green: 0.5, blue: 0.53))
            .overlay(alignment: .bottom) { message }
            .onAppear {
                UNUserNotificationCenter.current().delegate = notes
                home.start()
            }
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

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                if home.cameras.isEmpty {
                    if home.known { welcome } else { ProgressView().frame(maxWidth: .infinity) }
                } else {
                    siren
                    if !home.modes.isEmpty || !home.groups.isEmpty { modes }
                    VStack(spacing: 12) { ForEach(Home.bulk, id: \.self, content: bulk) }
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 260), spacing: 12)], spacing: 12) {
                        ForEach(home.shown) { c in
                            NavigationLink(value: c) { Card(camera: c) }.buttonStyle(.plain).accessibilityIdentifier(c.id)
                        }
                    }
                }
            }
            .padding()
        }
        .navigationTitle(t("cameras"))
        .navigationDestination(for: Camera.self) { LiveView(camera: $0) }
        .refreshable { await home.refresh() }
        .sheet(isPresented: $choosing) { SirenSheet() }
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
                let text = home.group.map { t("siren_of", $0) } ?? t("siren_all")
                Label(sounding ? t("stop_sirens") : text, systemImage: "light.beacon.max.fill")
                    .font(.title3.bold()).frame(maxWidth: .infinity, minHeight: 48)
            }
            .buttonStyle(.borderedProminent).tint(Color(red: 0.7, green: 0.15, blue: 0.12))
        }
    }

    private var modes: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack {
                ForEach(home.modes, id: \.self) { m in
                    Button(m) { Task { await home.order("mode", m, done: t("mode_done", m)); await home.refresh() } }
                        .buttonStyle(.bordered)
                }
                if !home.groups.isEmpty {
                    Picker(t("groups"), selection: $home.group) {
                        Text(t("all")).tag(String?.none)
                        ForEach(home.groups.keys.sorted(), id: \.self) { Text($0).tag(String?.some($0)) }
                    }
                }
            }
        }
    }

    @ViewBuilder private func bulk(_ action: String) -> some View {
        let out = home.leftOut[action] ?? []
        let all = home.shown.filter { !out.contains($0.id) }.compactMap { home.switches[$0.id]?[action] }
        let on = all.filter { $0 }.count
        if !all.isEmpty {
            Toggle(isOn: .init(get: { on == all.count }, set: { v in Task { await home.act(action, v, to: home.target) } })) {
                VStack(alignment: .leading) {
                    Text(t("action_\(action)"))
                    if on > 0, on < all.count {
                        Text(t("on_in_some", "\(on)", "\(all.count)")).font(.caption).foregroundStyle(.secondary)
                    }
                }
            }
        }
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
                    .buttonStyle(.borderedProminent).tint(.red).disabled(chosen.isEmpty).padding()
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
                .padding(6).background(.black.opacity(0.6), in: RoundedRectangle(cornerRadius: 6)).foregroundStyle(.white).padding(8)
        }
        .clipShape(RoundedRectangle(cornerRadius: 12))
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
