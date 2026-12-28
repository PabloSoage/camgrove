import SwiftUI
import UserNotifications

struct Camera: Identifiable, Hashable {
    let id: String
    let name: String
    let online: Bool
    var device: String { String(id[..<(id.lastIndex(of: "/") ?? id.endIndex)]) }
}

struct Device: Identifiable {
    let id, name, host, model, firmware: String
    let anywhere: Bool
    /// Whether it has the cameras of others.
    let recorder: Bool
    /// The cameras that are not wanted here: their channels and their names.
    let hidden: [(channel: Int, name: String)]
    let problem: String?
}

/// Some of the cameras: those of a group, or those of a recorder.
struct Some: Hashable {
    let name: String
    let device: String?

    var target: Any { device.map { ["device": $0] } ?? ["group": name] }
}

struct Alert: Identifiable {
    let id: UInt64
    let camera, name: String
    let seen: [String]
    let at: Date

    /// What matters most of what was seen.
    var what: String {
        let order = ["visitor", "face", "people", "package", "cry", "vehicle", "dog_cat"]
        return word("seen", order.first(where: seen.contains) ?? "motion")
    }

    static func parse(_ o: Json) -> Alert? {
        guard let id = o["id"] as? NSNumber, let camera = o["camera"] as? String else { return nil }
        let at = Date(timeIntervalSince1970: (o["at"] as? Double ?? 0) / 1000)
        let name = o["name"] as? String ?? camera
        return Alert(id: id.uint64Value, camera: camera, name: name, seen: o["seen"] as? [String] ?? [], at: at)
    }
}

/// The cameras, and what is known of them.
@MainActor
final class Home: ObservableObject {
    static let shared = Home()
    /// What can be turned on and off in all at once.
    static let bulk = ["email", "siren_on_alarm", "recording"]

    @Published var known = false
    @Published var devices: [Device] = []
    @Published var cameras: [Camera] = []
    @Published var groups: [String: [String]] = [:]
    @Published var leftOut: [String: [String]] = [:]
    /// The steps of each one.
    @Published var modes: [String: [Json]] = [:]
    @Published var guards: [Guard] = []
    @Published var mail = false
    @Published var switches: [String: [String: Bool]] = [:]
    /// What each recorder lets its cameras do, whatever each of them says.
    @Published var general: [String: [String: Bool]] = [:]
    @Published var alerts: [Alert] = []
    @Published var photos: [UInt64: UIImage] = [:]
    @Published var hub: String?
    @Published var message: String?
    @Published var sirensUntil = Date.distantPast
    @Published var chosen: Some?

    private var started = false

    func start() {
        guard !started else { return }
        started = true
        Task {
            if let problem = await Core.run({ Core.start() }) { say(problem) }
            hub = await Core.run { Core.taken(camgrove_hub()) }
            await refresh()
            Thread.detachNewThread {
                while true {
                    guard let text = Core.taken(camgrove_news()) else { continue }
                    let news = Answer.parse(text)
                    Task { @MainActor in await Home.shared.heard(news) }
                }
            }
        }
    }

    private func heard(_ news: Answer) async {
        switch news.kind {
        case "alert":
            guard let alert = (news.value as? Json).flatMap(Alert.parse) else { return }
            alerts.insert(alert, at: 0)
            say("\(alert.name): \(alert.what)")
            let note = UNMutableNotificationContent()
            (note.title, note.body, note.sound) = (alert.name, alert.what, .default)
            try? await UNUserNotificationCenter.current().add(.init(identifier: "\(alert.id)", content: note, trigger: nil))
        case "photo":
            guard let both = news.value as? [Any], let id = both.first as? NSNumber else { return }
            photos[id.uint64Value] = Self.image(both.last)
        case "hub":
            if let problem = news.value as? String { say("\(t("hub")): \(word("problem", problem))") } else { await refresh() }
        default:
            await refresh()
        }
    }

    static func image(_ base64: Any?) -> UIImage? {
        (base64 as? String).flatMap { Data(base64Encoded: $0) }.flatMap(UIImage.init(data:))
    }

    func refresh() async {
        let home = await Core.ask("home")
        known = true
        if let problem = home.problem { say(word("problem", problem)) }
        if let o = home.value as? Json, home.kind == "home" {
            devices = (o["devices"] as? [Json] ?? []).map { d in
                func text(_ n: String) -> String { d[n] as? String ?? "" }
                return Device(
                    id: text("id"), name: text("name"), host: text("host"), model: text("model"),
                    firmware: text("firmware"), anywhere: d["anywhere"] as? Bool ?? false,
                    recorder: d["recorder"] as? Bool ?? false,
                    hidden: (d["hidden"] as? [[Any]] ?? []).compactMap { h in
                        guard h.count == 2, let channel = h[0] as? Int, let name = h[1] as? String else { return nil }
                        return (channel, name)
                    },
                    problem: d["problem"] as? String
                )
            }
            cameras = (o["cameras"] as? [Json] ?? []).compactMap { c in
                (c["id"] as? String).map {
                    Camera(id: $0, name: c["name"] as? String ?? $0, online: c["online"] as? Bool ?? false)
                }
            }
            groups = o["groups"] as? [String: [String]] ?? [:]
            leftOut = o["left_out"] as? [String: [String]] ?? [:]
            modes = o["modes"] as? [String: [Json]] ?? [:]
            guards = (o["guards"] as? [Json] ?? []).compactMap(Guard.init)
            mail = o["mail"] as? Bool ?? false
        }
        if case let on = await Core.ask("switches", "all"), on.kind == "switches" {
            switches = on.value as? [String: [String: Bool]] ?? [:]
        }
        if case let all = await Core.ask("general"), all.kind == "general" {
            general = all.value as? [String: [String: Bool]] ?? [:]
        }
        if case let last = await Core.ask("alerts"), last.kind == "alerts" {
            alerts = (last.value as? [Json] ?? []).compactMap(Alert.parse)
        }
    }

    /// Asks for something that is only done or not, and says what went wrong.
    @discardableResult
    func order(_ name: String, _ with: Any..., done: String? = nil) async -> Bool {
        let answer: Answer = switch with.count {
        case 0: await Core.ask(name)
        case 1: await Core.ask(name, with[0])
        case 2: await Core.ask(name, with[0], with[1])
        default: await Core.ask(name, with[0], with[1], with[2])
        }
        if let problem = answer.problem {
            say(word("problem", problem))
            return false
        }
        let bad = (answer.value as? Json ?? [:]).compactMap { id, p in
            (p as? String).map { "\(self.name(id)): \(word("problem", $0))" }
        }
        if !bad.isEmpty { say(bad.sorted().joined(separator: "\n")) } else if let done { say(done) }
        return bad.isEmpty
    }

    func act(_ action: String, _ on: Bool, to: Any) async {
        if action == "siren" { sirensUntil = on ? Date().addingTimeInterval(180) : .distantPast }
        await order("do", ["action": action, "on": on, "to": to] as Json)
        if Self.bulk.contains(action) || action == "privacy" { await refresh() }
    }

    func lets(_ camera: Camera, _ action: String) -> Bool { general[camera.device]?[action] ?? true }

    /// Leaves something working in what is seen, or not, whatever it takes.
    func whole(_ action: String, _ on: Bool) async {
        await order("whole", ["action": action, "on": on, "to": target] as Json)
        await refresh()
    }

    /// All, or those of the group or the recorder that is seen.
    var target: Any { chosen?.target ?? "all" }

    /// With more than one device, each recorder can be seen apart.
    var some: [Some] {
        devices.filter { $0.recorder && devices.count > 1 }.map { Some(name: $0.name, device: $0.id) }
            + groups.keys.sorted().map { Some(name: $0, device: nil) }
    }

    var shown: [Camera] {
        guard let chosen, some.contains(chosen) else { return cameras }
        if let device = chosen.device { return cameras.filter { $0.device == device } }
        let these = groups[chosen.name] ?? []
        return cameras.filter { these.contains($0.id) }
    }

    func name(_ id: String) -> String { cameras.first { $0.id == id }?.name ?? id }

    func say(_ text: String) {
        message = text
        Task {
            try? await Task.sleep(nanoseconds: 5_000_000_000)
            if message == text { message = nil }
        }
    }

    func use(hub link: String?) async {
        if let problem = await Core.run({ Core.taken(camgrove_use_hub(link)) }) {
            say(problem == "link" ? t("bad_link") : problem)
            return
        }
        hub = await Core.run { Core.taken(camgrove_hub()) }
        (cameras, photos, chosen, general) = ([], [:], nil, [:])
        await refresh()
    }
}
