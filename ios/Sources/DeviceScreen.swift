import SwiftUI

/// An NVR: its cameras, its switches, its disks and who enters it.
struct DeviceScreen: View {
    let id: String
    @EnvironmentObject private var home: Home
    @Environment(\.dismiss) private var dismiss
    @State private var removing: Camera?

    var body: some View {
        Form {
            if let device = home.devices.first(where: { $0.id == id }) {
                if let problem = device.problem { Text(word("problem", problem)).foregroundStyle(Color.alarm) }
                cameras(of: device)
                if let all = home.general[id] {
                    Section {
                        ForEach(all.keys.sorted(), id: \.self) { a in
                            Toggle(t("action_\(a)"), isOn: .init(get: { home.general[id]?[a] ?? false }, set: { on in
                                Task { await home.order("set_general", id, a, on); await home.refresh() }
                            }))
                        }
                    } header: { Text(t("general")) } footer: { Text(t("general_detail")) }
                }
                Machine(device: device) { dismiss() }
            }
        }
        .navigationTitle(home.devices.first { $0.id == id }?.name ?? "").navigationBarTitleDisplayMode(.inline)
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

/// What is of the whole of a device, also when it is only a camera.
struct Machine: View {
    let device: Device
    let gone: () -> Void
    @EnvironmentObject private var home: Home
    @State private var disks: [Disk] = []
    @State private var formatting: Disk?
    @State private var asking: String?
    @State private var naming = false
    @State private var name = ""

    struct Disk: Identifiable {
        let id: Int
        let size, free: Double
        let ready: Bool
    }

    var body: some View {
        Group {
            if !disks.isEmpty { Section(t("disks")) { ForEach(disks, content: row) } }
            Section {
                Button(t("email_test")) { order("try_email", device.id, done: "email_sent") }
            } footer: { Text(t("email_test_detail")) }
            Section(t("section_access")) {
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
            Section("\(device.model) · \(device.firmware)") {
                Button { (name, naming) = (device.name, true) } label: { LabeledContent(t("name"), value: device.name) }
                Button(t("set_clock")) { order("maintain", device.id, "set_clock") }
                Button(t("reboot")) { asking = "reboot" }
                Button(t("update_camera")) { asking = "update_camera" }
                Button(t("remove_camera"), role: .destructive) { asking = "remove_camera" }
            }
        }
        .task { await look() }
        .sheet(item: $formatting) { d in FormatSheet { order("format", device.id, d.id, done: "format_done") } }
        // Each in a view of its own: of several in the same one, only the last is shown.
        .background {
            Color.clear.alert(t("name"), isPresented: $naming) {
                TextField(t("name"), text: $name)
                Button(t("save")) {
                    Task { await home.order("rename", device.id, name); await home.refresh() }
                }
                Button(t("cancel"), role: .cancel) {}
            }
        }
        .background {
            Color.clear.alert(
                asking.map { t($0) } ?? "", isPresented: .init(get: { asking != nil }, set: { if !$0 { asking = nil } }), presenting: asking
            ) { what in
                Button(t(what), role: .destructive) { sure(what) }
                Button(t("cancel"), role: .cancel) {}
            } message: { _ in Text(device.name) }
        }
    }

    @ViewBuilder private func row(_ d: Disk) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                VStack(alignment: .leading) {
                    Text(t("disk_number", "\(d.id + 1)"))
                    let free = t("disk_free", String(format: "%.0f", d.free / 1000), String(format: "%.0f", d.size / 1000))
                    Text(d.ready ? free : t("disk_bad")).font(.caption).foregroundStyle(d.ready ? Color.secondary : .alarm)
                }
                Spacer()
                Button(t("format_disk"), role: .destructive) { formatting = d }.buttonStyle(.borderless)
            }
            if d.ready, d.size > 0 { ProgressView(value: min(max(1 - d.free / d.size, 0), 1)) }
        }
    }

    private func look() async {
        let answer = await Core.ask("disks", device.id)
        guard answer.kind == "disks" else { return }
        disks = (answer.value as? [Json] ?? []).compactMap { d in
            guard let n = d["number"] as? Int, let size = d["size"] as? Double, let free = d["free"] as? Double else { return nil }
            return Disk(id: n, size: size, free: free, ready: d["ready"] as? Bool ?? false)
        }
    }

    private func order(_ name: String, _ first: Any, _ second: Any? = nil, done: String = "done") {
        Task {
            if let second { await home.order(name, first, second, done: t(done)) } else { await home.order(name, first, done: t(done)) }
            if name == "format" { await look() }
        }
    }

    private func sure(_ what: String) {
        switch what {
        case "reboot": order("maintain", device.id, "reboot")
        case "update_camera": order("maintain", device.id, "update")
        default:
            Task {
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
