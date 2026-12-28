import SwiftUI

/// Looks in GitHub for a newer release. An iPhone does not let an app replace itself, so the page is where to get it.
@MainActor final class Updates: ObservableObject {
    enum State { case nothing, looking, upToDate, failed, there(New) }

    struct New {
        let version, notes: String
    }

    static let shared = Updates()
    static let page = URL(string: "https://github.com/PabloSoage/camgrove/releases/latest")!
    private static let api = "https://api.github.com/repos/PabloSoage/camgrove/releases"

    @Published private(set) var state = State.nothing
    /// The window that says it is open.
    @Published var offered = false
    private var started = false

    static var installed: String { Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "" }

    var new: New? { if case .there(let new) = state { new } else { nil } }

    /// Once, when the app opens, and without a word if it cannot be: not every home has internet.
    func start() {
        guard !started else { return }
        started = true
        #if DEBUG
        // Only for the tests: how it says it, without waiting for there to be one.
        if let version = UserDefaults.standard.string(forKey: "sample_update") {
            (state, offered) = (.there(New(version: version, notes: Self.plain("## News\n- **Better** `things`"))), true)
            return
        }
        #endif
        if UserDefaults.standard.object(forKey: "check_updates_on_start") as? Bool ?? true { Task { await look(asked: false) } }
    }

    func look(asked: Bool = true) async {
        if case .looking = state { return }
        state = .looking
        // The list is sometimes late, and the other one hides what is not the last: both, then.
        async let list = Self.get("?per_page=30") as? [Json]
        async let latest = Self.get("/latest") as? Json
        let (all, last) = (await list, await latest)
        // With nothing published there is a list, and it is empty.
        guard all != nil || last != nil else { return state = asked ? .failed : .nothing }
        if let new = Self.pick((all ?? []) + (last.map { [$0] } ?? [])) { (state, offered) = (.there(new), true) } else { state = .upToDate }
    }

    private static func get(_ path: String) async -> Any? {
        var request = URLRequest(url: URL(string: api + path)!, timeoutInterval: 20)
        request.setValue("application/vnd.github+json", forHTTPHeaderField: "Accept")
        request.setValue("camgrove-updater", forHTTPHeaderField: "User-Agent")
        guard let (data, answer) = try? await URLSession.shared.data(for: request), (answer as? HTTPURLResponse)?.statusCode == 200 else { return nil }
        return try? JSONSerialization.jsonObject(with: data)
    }

    /// The newest one, with the notes of all that were missed.
    private static func pick(_ all: [Json]) -> New? {
        guard let mine = number(installed) else { return nil }
        var missed: [(number: [Int], title: String, body: String)] = []
        for r in all where r["draft"] as? Bool != true {
            guard let tag = r["tag_name"] as? String, let n = number(tag), mine.lexicographicallyPrecedes(n),
                  !missed.contains(where: { $0.number == n }) else { continue }
            let title = r["name"] as? String ?? ""
            missed.append((n, title.isEmpty ? tag : title, plain(r["body"] as? String ?? "")))
        }
        missed.sort { $1.number.lexicographicallyPrecedes($0.number) }
        guard let first = missed.first else { return nil }
        let notes = missed.count == 1 ? first.body : missed.map { "\($0.title)\n\n\($0.body)" }.joined(separator: "\n\n")
        return New(version: first.number.map(String.init).joined(separator: "."), notes: notes)
    }

    /// The numbers of `v1.2.3-beta`.
    private static func number(_ text: String) -> [Int]? {
        guard let found = text.range(of: #"\d+\.\d+(\.\d+)?"#, options: .regularExpression) else { return nil }
        let parts = text[found].split(separator: ".").compactMap { Int($0) }
        return parts.count == 2 ? parts + [0] : parts
    }

    private static func plain(_ notes: String) -> String {
        notes.replacingOccurrences(of: "\r", with: "").replacingOccurrences(of: #"(?m)^#+\s*|\*\*|`"#, with: "", options: .regularExpression)
    }
}

/// What is new, and the way to have it.
struct UpdateSheet: View {
    let new: Updates.New
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            ScrollView { Text(new.notes).frame(maxWidth: .infinity, alignment: .leading).padding() }
                .safeAreaInset(edge: .bottom) {
                    Link(destination: Updates.page) { Text(t("open_github")).frame(maxWidth: .infinity) }
                        .buttonStyle(.borderedProminent).controlSize(.large).padding()
                }
                .navigationTitle(t("update_title", new.version)).navigationBarTitleDisplayMode(.inline)
                .toolbar { ToolbarItem(placement: .cancellationAction) { Button(t("later")) { dismiss() } } }
        }
        .tint(.leaf)
    }
}

/// The lines of the settings.
struct UpdateRows: View {
    @ObservedObject private var updates = Updates.shared
    @AppStorage("check_updates_on_start") private var onStart = true

    var body: some View {
        Button { if updates.new != nil { updates.offered = true } else { Task { await updates.look() } } } label: {
            VStack(alignment: .leading) {
                Text(t("version", Updates.installed)).foregroundStyle(Color.primary)
                Text(detail).font(.caption)
            }
        }
        .accessibilityIdentifier("updates")
        Toggle(t("check_on_start"), isOn: $onStart)
    }

    private var detail: String {
        switch updates.state {
        case .nothing: t("check_updates")
        case .looking: t("searching")
        case .upToDate: t("up_to_date")
        case .failed: t("update_failed")
        case .there(let new): t("update_available", new.version)
        }
    }
}
