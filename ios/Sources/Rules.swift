import SwiftUI

/// Which cameras.
enum Target: Hashable {
    case all, device(String), group(String), these([String])

    init(_ from: Any?) {
        let o = from as? Json
        if let id = o?["device"] as? String { self = .device(id) }
        else if let name = o?["group"] as? String { self = .group(name) }
        else if let some = o?["these"] as? [String] { self = .these(some) }
        else { self = .all }
    }

    var json: Any {
        switch self {
        case .all: "all"
        case let .device(id): ["device": id]
        case let .group(name): ["group": name]
        case let .these(some): ["these": some]
        }
    }
}

/// What a mode does: each thing that it turns on or off, and where.
struct Mode {
    /// What can be turned on and off and stays so, in the order of the other apps.
    static let actions = ["email", "siren_on_alarm", "recording", "push", "privacy", "buzzer", "ftp"]

    var wanted: [String: Bool] = [:]
    var to = Target.all

    init(_ steps: [Json]) {
        for s in steps { if let a = s["action"] as? String { wanted[a] = s["on"] as? Bool } }
        to = Target(steps.first?["to"])
    }

    var json: [Json] {
        Self.actions.compactMap { a in wanted[a].map { ["action": a, "on": $0, "to": to.json] } }
    }
}

/// If a camera sees something at some hours, something is turned on.
struct Guard {
    static let seen = ["visitor", "face", "people", "package", "cry", "vehicle", "dog_cat", "motion"]
    static let actions = ["siren", "spotlight", "recording"]
    static let night = [23 * 60, 7 * 60]

    var name = ""
    var on = true
    var cameras = Target.all
    var seen: Set<String> = ["people"]
    /// Minutes of the day. Nothing is always.
    var hours: [Int]? = Self.night
    var actions: Set<String> = ["siren"]
    var to = Target.all

    init() {}

    init?(_ o: Json) {
        guard let name = o["name"] as? String else { return nil }
        (self.name, on) = (name, o["on"] as? Bool ?? true)
        (cameras, to) = (Target(o["cameras"]), Target(o["to"]))
        (seen, actions) = (Set(o["seen"] as? [String] ?? []), Set(o["actions"] as? [String] ?? []))
        hours = (o["hours"] as? [Int]).flatMap { $0.count == 2 ? $0 : nil }
    }

    var json: Json {
        [
            "name": name.trimmingCharacters(in: .whitespaces), "on": on, "cameras": cameras.json, "to": to.json,
            "seen": Self.seen.filter(seen.contains), "actions": Self.actions.filter(actions.contains),
            "hours": hours as Any? ?? NSNull(),
        ]
    }
}

/// All, those of a recorder or a group, or some of them.
private struct TargetRows: View {
    @Binding var target: Target
    @EnvironmentObject private var home: Home

    var body: some View {
        row(t("all"), target == .all) { target = .all }
        ForEach(home.some, id: \.self) { s in
            let its = s.device.map(Target.device) ?? .group(s.name)
            row(s.name, target == its) { target = its }
        }
        ForEach(home.cameras) { c in
            row(c.name, some.contains(c.id)) {
                let now = some.contains(c.id) ? some.filter { $0 != c.id } : some + [c.id]
                target = now.isEmpty ? .all : .these(now)
            }
        }
    }

    private var some: [String] { if case let .these(some) = target { some } else { [] } }

    private func row(_ name: String, _ on: Bool, _ choose: @escaping () -> Void) -> some View {
        Check(name: name, on: on, change: choose)
    }
}

/// A line with a mark if it is chosen.
private struct Check: View {
    let name: String
    let on: Bool
    let change: () -> Void

    var body: some View {
        Button(action: change) {
            HStack {
                Text(name).foregroundStyle(Color.primary)
                Spacer()
                if on { Image(systemName: "checkmark").foregroundStyle(Color.leaf) }
            }
            .contentShape(Rectangle())
        }
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

/// With one tap, everything as it has to be at night, or when leaving home.
struct ModeScreen: View {
    let old: String?
    @EnvironmentObject private var home: Home
    @State private var name = ""
    @State private var mode = Mode([])

    var body: some View {
        Form {
            if old == nil { TextField(t("name"), text: $name).accessibilityIdentifier("name") }
            Section(t("what_it_does")) {
                ForEach(Mode.actions, id: \.self) { a in
                    Picker(t("action_\(a)"), selection: $mode.wanted[a]) {
                        Text(t("as_it_is")).tag(Bool?.none)
                        Text(t("turn_on")).tag(Bool?.some(true))
                        Text(t("turn_off")).tag(Bool?.some(false))
                    }
                }
            }
            Section(t("cameras")) { TargetRows(target: $mode.to) }
            SaveAndRemove(old: old, good: !name.trimmingCharacters(in: .whitespaces).isEmpty && !mode.wanted.isEmpty) {
                await home.order("set_mode", name.trimmingCharacters(in: .whitespaces), mode.json)
            } remove: {
                await home.order("set_mode", name, [Json]())
            }
        }
        .navigationTitle(old ?? t("new_mode")).navigationBarTitleDisplayMode(.inline)
        .onAppear { if let old, name.isEmpty { (name, mode) = (old, Mode(home.modes[old] ?? [])) } }
    }
}

/// If this camera sees this at these hours, those sound.
struct GuardScreen: View {
    let old: String?
    @EnvironmentObject private var home: Home
    @State private var its = Guard()

    var body: some View {
        Form {
            if old == nil { TextField(t("name"), text: $its.name).accessibilityIdentifier("name") }
            Section(t("guard_when")) {
                ForEach(Guard.seen, id: \.self) { s in Check(name: word("seen", s), on: its.seen.contains(s)) { its.seen.formSymmetricDifference([s]) } }
            }
            Section(t("cameras")) { TargetRows(target: $its.cameras) }
            Section(t("guard_hours")) {
                Toggle(t("always"), isOn: .init(get: { its.hours == nil }, set: { its.hours = $0 ? nil : Guard.night }))
                if its.hours != nil {
                    DatePicker(t("from"), selection: hour(0), displayedComponents: .hourAndMinute)
                    DatePicker(t("until"), selection: hour(1), displayedComponents: .hourAndMinute)
                }
            }
            Section(t("guard_then")) {
                ForEach(Guard.actions, id: \.self) { a in Check(name: t("action_\(a)"), on: its.actions.contains(a)) { its.actions.formSymmetricDifference([a]) } }
            }
            Section { TargetRows(target: $its.to) } header: { Text(t("cameras")) } footer: { Text(t(home.hub == nil ? "guard_phone" : "guard_hub")) }
            let good = !its.name.trimmingCharacters(in: .whitespaces).isEmpty && !its.seen.isEmpty && !its.actions.isEmpty
            SaveAndRemove(old: old, good: good) {
                await home.order("set_guard", its.json)
            } remove: {
                await home.order("remove_guard", its.name)
            }
        }
        .navigationTitle(old ?? t("new_guard")).navigationBarTitleDisplayMode(.inline)
        .onAppear { if let old, its.name.isEmpty, let now = home.guards.first(where: { $0.name == old }) { its = now } }
    }

    /// An hour of the day, which here is only shown with a date.
    private func hour(_ end: Int) -> Binding<Date> {
        let calendar = Calendar.current
        return .init(
            get: {
                let minutes = its.hours?[end] ?? 0
                return calendar.date(bySettingHour: minutes / 60, minute: minutes % 60, second: 0, of: Date()) ?? Date()
            },
            set: {
                let now = calendar.dateComponents([.hour, .minute], from: $0)
                its.hours?[end] = (now.hour ?? 0) * 60 + (now.minute ?? 0)
            }
        )
    }
}

private struct SaveAndRemove: View {
    let old: String?
    let good: Bool
    let save: () async -> Bool
    let remove: () async -> Bool
    @EnvironmentObject private var home: Home
    @Environment(\.dismiss) private var dismiss
    @State private var asking = false

    var body: some View {
        Section {
            Button(t("save")) { end(save) }.disabled(!good).accessibilityIdentifier("save")
            if let old {
                Button(t("remove"), role: .destructive) { asking = true }
                    .alert(t("remove"), isPresented: $asking) {
                        Button(t("remove"), role: .destructive) { end(remove) }
                        Button(t("cancel"), role: .cancel) {}
                    } message: { Text(old) }
            }
        }
    }

    private func end(_ what: @escaping () async -> Bool) {
        Task {
            guard await what() else { return }
            await home.refresh()
            dismiss()
        }
    }
}
