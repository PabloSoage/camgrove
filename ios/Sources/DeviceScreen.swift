import SwiftUI

/// An NVR: its cameras, its switches, its disks and who enters it.
struct DeviceScreen: View {
    let id: String
    @EnvironmentObject private var home: Home
    @Environment(\.dismiss) private var dismiss
    @State private var removing: Camera?
    @State private var page = "general"
    @StateObject private var care = Care()

    var body: some View {
        Form {
            if let device = home.devices.first(where: { $0.id == id }) {
                if let problem = device.problem { Text(word("problem", problem)).foregroundStyle(Color.alarm) }
                Pages(all: ["general", "notices", "clock", "network", "more"], now: $page)
                if page == "general" { cameras(of: device) }
                if page == "general", let all = home.general[id] {
                    Section {
                        ForEach(all.keys.sorted(), id: \.self) { a in
                            Toggle(t("action_\(a)"), isOn: .init(get: { home.general[id]?[a] ?? false }, set: { on in
                                Task { await home.order("set_general", id, a, on); await home.refresh() }
                            }))
                        }
                    } header: { Text(t("general")) } footer: { Text(t("general_detail")) }
                }
                Machine(device: device, page: page, care: care)
                // Its documents are asked for through a camera that is connected.
                let mine = home.cameras.filter { $0.device == id }
                if page == "more", let c = mine.first(where: \.online) ?? mine.first { Extras(camera: c) }
            }
        }
        .navigationTitle(home.devices.first { $0.id == id }?.name ?? "").navigationBarTitleDisplayMode(.inline)
        .modifier(CareQuestions(care: care, device: home.devices.first { $0.id == id }) { dismiss() })
        .alert(t("remove_camera"), isPresented: .init(get: { removing != nil }, set: { if !$0 { removing = nil } }), presenting: removing) { c in
            Button(t("remove_camera"), role: .destructive) { hide(c.id, true) }
            Button(t("cancel"), role: .cancel) {}
        } message: { Text("\($0.name)\n\n\(t("hide_camera_detail"))") }
    }

    @ViewBuilder private func cameras(of device: Device) -> some View {
        Section {
            ForEach(home.cameras.filter { $0.device == id }) { c in
                NavigationLink { CameraSettings(camera: c) } label: {
                    HStack {
                        VStack(alignment: .leading) {
                            Text(c.name)
                            Text(t(c.online ? "connected" : "offline")).font(.caption).foregroundStyle(.secondary)
                        }
                        Spacer()
                        Button { removing = c } label: { Image(systemName: "trash") }
                            .buttonStyle(.borderless).accessibilityLabel("\(t("remove_camera")): \(c.name)")
                    }
                }
            }
        } header: { Text(t("cameras")) } footer: { if device.recorder { Text(t("free_channel")) } }
        if !device.hidden.isEmpty {
            Section(t("removed_cameras")) {
                ForEach(device.hidden, id: \.channel) { h in
                    HStack {
                        Text(h.name.isEmpty ? "\(h.channel + 1)" : h.name)
                        Spacer()
                        Button(t("show_camera")) { hide("\(id)/\(h.channel)", false) }.buttonStyle(.borderless)
                    }
                }
            }
        }
    }

    private func hide(_ camera: String, _ away: Bool) {
        Task { await home.order("hide", camera, away); await home.refresh() }
    }
}

/// What is known of the whole of a device, and what is being asked about it.
@MainActor
final class Care: ObservableObject {
    @Published var disks: [Disk] = []
    @Published var formatting: Disk?
    @Published var asking: String?
    @Published var naming = false
    @Published var name = ""
    @Published var settings: [Setting]?
    /// As the device has them.
    @Published var sent: [Setting] = []
    /// What is about to change of its network.
    @Published var network: [Setting] = []

    struct Disk: Identifiable {
        let id: Int
        let size, free: Double
        let ready: Bool
    }

    func lookDisks(_ device: String) async {
        let answer = await Core.ask("disks", device)
        guard answer.kind == "disks" else { return }
        disks = (answer.value as? [Json] ?? []).compactMap { d in
            guard let n = d["number"] as? Int, let size = d["size"] as? Double, let free = d["free"] as? Double else { return nil }
            return Disk(id: n, size: size, free: free, ready: d["ready"] as? Bool ?? false)
        }
    }

    func lookSettings(_ device: String) async {
        let answer = await Core.ask("device_settings", device)
        if let problem = answer.problem { Home.shared.say(word("problem", problem)) }
        sent = (answer.value as? [Json] ?? []).compactMap(Setting.init)
        settings = sent
    }

    func change(_ device: String, _ new: [Setting]) {
        Task {
            await Home.shared.order("set_device", device, new.map { [$0.id, $0.value] }, done: t("done"))
            await lookSettings(device)
        }
    }
}

/// What is of the whole of a device, also when it is only a camera.
struct Machine: View {
    let device: Device
    let page: String
    @ObservedObject var care: Care
    @EnvironmentObject private var home: Home

    var body: some View {
        if ["notices", "clock", "network"].contains(page) {
            if care.settings == nil { ProgressView() }
            SettingRows(all: $care.settings, sent: care.sent, page: page) { care.change(device.id, [$0]) } save: { new in
                // This one is asked twice: with a mistake, somebody has to go to where the device is.
                if new.contains(where: { $0.section == "network" }) { care.network = new } else { care.change(device.id, new) }
            }
        }
        if page == "notices" {
            Section {
                Button(t("email_test")) { Task { await home.order("try_email", device.id, done: t("email_sent")) } }
            } footer: { Text(t("email_test_detail")) }
        }
        if page == "network" {
            Section {
                // Its only address may be its number: there is nothing to go back to.
                let only = device.host.range(of: "^[A-Z0-9]{16}$", options: .regularExpression) != nil
                Toggle(isOn: .init(get: { device.anywhere }, set: { on in
                    Task { await home.order("anywhere", device.id, on); await home.refresh() }
                })) {
                    Text(t("anywhere"))
                    Text(t("anywhere_detail")).font(.caption).foregroundStyle(.secondary)
                }
                .disabled(only)
                NavigationLink(t("users")) { UsersScreen(device: device.id) }
            }
        }
        if page == "general" {
            if !care.disks.isEmpty { Section(t("disks")) { ForEach(care.disks, content: row) } }
            Section("\(device.model) · \(device.firmware)") {
                Button { (care.name, care.naming) = (device.name, true) } label: { LabeledContent(t("name"), value: device.name) }
                Button(t("set_clock")) { Task { await home.order("maintain", device.id, "set_clock", done: t("done")) } }
                Button(t("reboot")) { care.asking = "reboot" }
                Button(t("update_camera")) { care.asking = "update_camera" }
                Button(t("remove_camera"), role: .destructive) { care.asking = "remove_camera" }
            }
        }
    }

    @ViewBuilder private func row(_ d: Care.Disk) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                VStack(alignment: .leading) {
                    Text(t("disk_number", "\(d.id + 1)"))
                    let free = t("disk_free", String(format: "%.0f", d.free / 1000), String(format: "%.0f", d.size / 1000))
                    Text(d.ready ? free : t("disk_bad")).font(.caption).foregroundStyle(d.ready ? Color.secondary : .alarm)
                }
                Spacer()
                Button(t("format_disk"), role: .destructive) { care.formatting = d }.buttonStyle(.borderless)
            }
            if d.ready, d.size > 0 { ProgressView(value: min(max(1 - d.free / d.size, 0), 1)) }
        }
    }
}

/// What is asked before doing something to a device. It goes in the page and not in its lines, which come and go.
struct CareQuestions: ViewModifier {
    @ObservedObject var care: Care
    let device: Device?
    let gone: () -> Void
    @EnvironmentObject private var home: Home

    func body(content: Content) -> some View {
        content
            .task(id: device?.id) { if let device { await care.lookDisks(device.id) } }
            .task(id: device?.id) { if let device { await care.lookSettings(device.id) } }
            .sheet(item: $care.formatting) { d in
                FormatSheet {
                    guard let device else { return }
                    Task {
                        await home.order("format", device.id, d.id, done: t("format_done"))
                        await care.lookDisks(device.id)
                    }
                }
            }
            // Each in a view of its own: of several in the same one, only the last is shown.
            .background {
                Color.clear.alert(t("change_network"), isPresented: .init(get: { !care.network.isEmpty }, set: { if !$0 { care.network = [] } }), presenting: care.network) { new in
                    Button(t("change_network"), role: .destructive) { if let device { care.change(device.id, new) } }
                    Button(t("cancel"), role: .cancel) {}
                } message: { _ in Text(t("about_network")) }
            }
            .background {
                Color.clear.alert(t("name"), isPresented: $care.naming) {
                    TextField(t("name"), text: $care.name)
                    Button(t("save")) {
                        guard let device else { return }
                        Task { await home.order("rename", device.id, care.name); await home.refresh() }
                    }
                    Button(t("cancel"), role: .cancel) {}
                }
            }
            .background {
                Color.clear.alert(
                    care.asking.map { t($0) } ?? "", isPresented: .init(get: { care.asking != nil }, set: { if !$0 { care.asking = nil } }),
                    presenting: care.asking
                ) { what in
                    Button(t(what), role: .destructive) { sure(what) }
                    Button(t("cancel"), role: .cancel) {}
                } message: { _ in Text(device?.name ?? "") }
            }
    }

    private func sure(_ what: String) {
        guard let device else { return }
        Task {
            switch what {
            case "reboot": await home.order("maintain", device.id, "reboot", done: t("done"))
            case "update_camera": await home.order("maintain", device.id, "update", done: t("done"))
            default:
                await home.order("remove_device", device.id)
                await home.refresh()
                gone()
            }
        }
    }
}

/// Nobody loses what is recorded with one touch.
private struct FormatSheet: View {
    let format: () -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var sure = false

    var body: some View {
        NavigationStack {
            Form {
                Text(t("format_detail"))
                Toggle(t("format_sure"), isOn: $sure)
                Button(t("format_disk"), role: .destructive) { dismiss(); format() }.disabled(!sure)
            }
            .navigationTitle(t("format_disk")).navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button(t("cancel")) { dismiss() } } }
        }
    }
}
