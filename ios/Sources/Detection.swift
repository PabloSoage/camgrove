import SwiftUI

/// How a camera looks for something (crates/baichuan/src/detection.rs).
struct Detector: Equatable {
    struct Zone: Equatable {
        let columns, rows: Int
        var cells: [Bool]

        var text: String { cells.map { $0 ? "1" : "0" }.joined() }
    }

    let kind: String
    var sensitivity: Int
    let most: Int
    var seconds: Int?
    /// The least wide and high, and the most, in thousandths of the picture. Zero is any.
    var sizes: [[Int]]?
    var zone: Zone?

    init?(_ o: Json) {
        guard let kind = o["kind"] as? String, let now = o["sensitivity"] as? Int, let most = o["most"] as? Int else { return nil }
        (self.kind, sensitivity, self.most, seconds) = (kind, now, most, o["seconds"] as? Int)
        if let s = o["sizes"] as? Json, let min = s["min"] as? [Int], let max = s["max"] as? [Int], min.count == 2, max.count == 2 {
            sizes = [min, max]
        }
        if let z = o["zone"] as? Json, let columns = z["columns"] as? Int, let rows = z["rows"] as? Int,
           let cells = z["cells"] as? String, columns > 0, rows > 0, cells.utf8.count == columns * rows {
            zone = Zone(columns: columns, rows: rows, cells: cells.utf8.map { $0 == UInt8(ascii: "1") })
        }
    }

    var json: Json {
        [
            "kind": kind, "sensitivity": sensitivity, "most": most, "seconds": seconds as Any? ?? NSNull(),
            "sizes": sizes.map { ["min": $0[0], "max": $0[1]] as Any } ?? NSNull(),
            "zone": zone.map { ["columns": $0.columns, "rows": $0.rows, "cells": $0.text] as Any } ?? NSNull(),
        ]
    }
}

/// When a camera does something about what it sees.
struct Plan: Identifiable, Equatable {
    let task, kind: String
    /// Of the week, from Sunday.
    var hours: [Bool]
    var id: String { "\(task) \(kind)" }

    init?(_ o: Json) {
        guard let task = o["task"] as? String, let kind = o["kind"] as? String, let hours = o["hours"] as? String,
              hours.utf8.count == 7 * 24 else { return nil }
        (self.task, self.kind) = (task, kind)
        self.hours = hours.utf8.map { $0 == UInt8(ascii: "1") }
    }

    var json: Json { ["task": task, "kind": kind, "hours": hours.map { $0 ? "1" : "0" }.joined()] }
}

/// What a camera looks for, where, and when it does something about it.
struct DetectionScreen: View {
    let camera: Camera
    @EnvironmentObject private var home: Home
    @State private var all: [Detector]?
    @State private var first: [Detector] = []
    @State private var plans: [Plan] = []
    @State private var own: Set<String> = []
    @State private var kind = "motion"
    @State private var photo: UIImage?
    @State private var copying = false
    @State private var last: Task<Void, Never>?

    var body: some View {
        Form {
            if let all {
                if all.isEmpty { Text(t("no_detectors")) }
                // How much it takes for each thing, and for how long: what is most changed, all together.
                ForEach(all.indices, id: \.self) { i in when(i, all[i], last: i == all.count - 1) }
                if all.count > 1 {
                    Picker(t("where_and_when"), selection: $kind) {
                        ForEach(all, id: \.kind) { Text(word("kind", $0.kind)).tag($0.kind) }
                    }
                }
                if let i = all.firstIndex(where: { $0.kind == kind }) { page(i, all[i]) }
                if !all.isEmpty, home.cameras.contains(where: { $0.id != camera.id && $0.online }) {
                    Button(t("copy_detection")) { copying = true }
                }
            } else {
                ProgressView()
            }
        }
        .navigationTitle("\(t("section_detection")) · \(camera.name)").navigationBarTitleDisplayMode(.inline)
        .sheet(isPresented: $copying) { CopySheet(camera: camera) }
        .task {
            await look()
            photo = Home.image(await Core.ask("photo", camera.id, "sub").value)
        }
    }

    @ViewBuilder private func page(_ i: Int, _ d: Detector) -> some View {
        if let zone = d.zone {
            Section {
                ZoneView(photo: photo, zone: zone, sizes: d.sizes, before: first.first { $0.kind == d.kind }?.zone?.cells) { cells in
                    all?[i].zone?.cells = cells
                    save(i)
                }
                .id(d.kind)
            } header: { Text(t("where_it_looks")) } footer: { Text(t("zone_about")) }
        }
        if let sizes = d.sizes {
            Section {
                ForEach(0..<4) { n in
                    let (end, side) = (n / 2, n % 2)
                    let name = "\(t(end == 0 ? "smallest" : "largest")): \(t(side == 0 ? "wide" : "high").lowercased())"
                    number(name, sizes[end][side] / 10, 0...100, i) { all?[i].sizes?[end][side] = $0 * 10 }
                }
            } header: { Text(t("how_it_looks")) } footer: { Text(t("size_detail")) }
        }
        let ours = plans.filter { $0.kind == d.kind || (d.kind == "motion" && $0.kind == "always") }
        if !ours.isEmpty { Section(t("when_it_acts")) { ForEach(ours, content: plan) } }
    }

    private func when(_ i: Int, _ d: Detector, last: Bool) -> some View {
        Section {
            number(t("sensitivity"), d.sensitivity, (d.kind == "motion" ? 1 : 0)...max(d.most, 2), i) { all?[i].sensitivity = $0 }
            if let seconds = d.seconds {
                number(t("alarm_delay"), seconds, 0...8, i) { all?[i].seconds = $0 }
            } else {
                Text(t("motion_no_delay")).font(.caption).foregroundStyle(.secondary)
            }
        } header: { Text(word("kind", d.kind)) } footer: {
            if last { Text("\(t("sensitivity")): \(t("sensitivity_detail"))\n\(t("alarm_delay")): \(t("alarm_delay_detail"))") }
        }
    }

    private func number(_ name: String, _ now: Int, _ range: ClosedRange<Int>, _ i: Int, _ put: @escaping (Int) -> Void) -> some View {
        VStack(alignment: .leading) {
            LabeledContent(name, value: "\(now)")
            Slider(
                value: .init(get: { Double(now) }, set: { put(Int($0.rounded())) }),
                in: Double(range.lowerBound)...Double(range.upperBound), step: 1
            ) { if !$0 { save(i) } }
            .accessibilityLabel(name)
        }
    }

    @ViewBuilder private func plan(_ p: Plan) -> some View {
        let name = p.kind == "always" ? t("plan_always") : t("plan_\(p.task)")
        let now = own.contains(p.id) ? "own_hours" : p.hours.allSatisfy { $0 } ? "always" : p.hours.contains(true) ? "own_hours" : "never"
        VStack(alignment: .leading) {
            Text(name)
            if home.switches[camera.id]?[p.task] == false { Text(t("plan_off")).font(.caption).foregroundStyle(.secondary) }
            Picker(name, selection: .init(get: { now }, set: { choose($0, p) })) {
                ForEach(["never", "always", "own_hours"], id: \.self) { Text(t($0)).tag($0) }
            }
            .pickerStyle(.segmented)
            if now == "own_hours" { HoursView(hours: p.hours) { put($0, p) } }
        }
    }

    private func choose(_ what: String, _ p: Plan) {
        if what == "own_hours" { own.insert(p.id) } else {
            own.remove(p.id)
            put(Array(repeating: what == "always", count: 7 * 24), p)
        }
    }

    private func put(_ hours: [Bool], _ p: Plan) {
        guard let i = plans.firstIndex(where: { $0.id == p.id }) else { return }
        plans[i].hours = hours
        send("set_plan", plans[i].json)
    }

    private func save(_ i: Int) {
        if let d = all?[i] { send("set_detector", d.json) }
    }

    /// One after another: the last one is the one that stays.
    private func send(_ name: String, _ what: Json) {
        let before = last
        last = Task {
            await before?.value
            if !(await home.order(name, camera.id, what)) { await look() }
        }
    }

    private func look() async {
        let answer = await Core.ask("detectors", camera.id)
        if let problem = answer.problem { home.say(word("problem", problem)) }
        let found = answer.kind == "detectors" ? (answer.value as? [Json] ?? []).compactMap(Detector.init) : []
        if first.isEmpty { first = found }
        if !found.contains(where: { $0.kind == kind }) { kind = found.first?.kind ?? kind }
        all = found
        let when = await Core.ask("plans", camera.id)
        plans = when.kind == "plans" ? (when.value as? [Json] ?? []).compactMap(Plan.init) : []
    }
}

/// The picture of the camera, with what does not count in the dark, to be painted with a finger.
private struct ZoneView: View {
    let photo: UIImage?
    let zone: Detector.Zone
    let sizes: [[Int]]?
    let before: [Bool]?
    let change: ([Bool]) -> Void
    @State private var painting: [Bool]?
    @State private var from: CGPoint?
    /// Nothing until it is chosen: whoever only goes down the page would leave the camera blind there.
    @State private var clearing: Bool?

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            GeometryReader { g in
                ZStack {
                    Color.gray.opacity(0.3)
                    if let photo { Image(uiImage: photo).resizable() }
                    Canvas(rendersAsynchronously: false) { context, size in draw(context, size) }
                }
                .contentShape(Rectangle())
                .highPriorityGesture(DragGesture(minimumDistance: 0).onChanged { d in
                    paint(from ?? d.location, d.location, g.size)
                    from = d.location
                }.onEnded { _ in
                    if let painting, painting != zone.cells { change(painting) }
                    (painting, from) = (nil, nil)
                }, including: clearing == nil ? .subviews : .all)
            }
            .aspectRatio(photo.map { $0.size.width / max($0.size.height, 1) } ?? 16 / 9, contentMode: .fit)
            .clipShape(RoundedRectangle(cornerRadius: 10))
            .accessibilityElement().accessibilityLabel(t("where_it_looks")).accessibilityIdentifier("zone")
            Picker(t("where_it_looks"), selection: $clearing) {
                Text(t("zone_mark")).tag(Bool?.some(false))
                Text(t("zone_clear")).tag(Bool?.some(true))
            }
            .pickerStyle(.segmented)
            HStack {
                Button(t("mark_all")) { change(Array(repeating: true, count: zone.cells.count)) }
                Button(t("mark_none")) { change(Array(repeating: false, count: zone.cells.count)) }
                if let before, before != zone.cells { Button(t("as_it_was")) { change(before) } }
            }
            .buttonStyle(.bordered)
        }
    }

    private func draw(_ context: GraphicsContext, _ size: CGSize) {
        let cells = painting ?? zone.cells
        let (w, h) = (size.width / CGFloat(zone.columns), size.height / CGFloat(zone.rows))
        context.withCGContext { g in
            // Squares side by side that let see through would have lines between them.
            g.setShouldAntialias(false)
            g.setFillColor(UIColor.black.withAlphaComponent(0.7).cgColor)
            for i in cells.indices where !cells[i] {
                g.addRect(CGRect(x: CGFloat(i % zone.columns) * w, y: CGFloat(i / zone.columns) * h, width: w, height: h))
            }
            g.fillPath()
        }
        for (size2, color) in zip(sizes ?? [], [Color.leaf, .white]) where size2 != [0, 0] {
            // The one that is not said is any.
            let part = size2.map { $0 == 0 ? 1 : CGFloat($0) / 1000 }
            let box = CGSize(width: size.width * part[0], height: size.height * part[1])
            let at = CGPoint(x: (size.width - box.width) / 2, y: (size.height - box.height) / 2)
            context.stroke(Path(CGRect(origin: at, size: box)), with: .color(color), lineWidth: 2)
        }
    }

    private func paint(_ a: CGPoint, _ b: CGPoint, _ size: CGSize) {
        var cells = painting ?? zone.cells
        let brush = size.width / 18
        let way = CGPoint(x: b.x - a.x, y: b.y - a.y)
        let long = max(way.x * way.x + way.y * way.y, 1e-6)
        for i in cells.indices {
            let x = (CGFloat(i % zone.columns) + 0.5) * size.width / CGFloat(zone.columns) - a.x
            let y = (CGFloat(i / zone.columns) + 0.5) * size.height / CGFloat(zone.rows) - a.y
            let part = min(max((x * way.x + y * way.y) / long, 0), 1)
            if hypot(x - way.x * part, y - way.y * part) <= brush { cells[i] = clearing == false }
        }
        painting = cells
    }
}

/// The hours of a week. The first square that is touched says whether to mark or to clear the others.
private struct HoursView: View {
    let hours: [Bool]
    let change: ([Bool]) -> Void
    @State private var painting: [Bool]?
    @State private var mark = true

    var body: some View {
        HStack(spacing: 8) {
            VStack(spacing: 0) {
                ForEach(Calendar.current.shortWeekdaySymbols, id: \.self) { Text($0).font(.caption2).frame(maxHeight: .infinity) }
            }
            GeometryReader { g in
                Canvas { context, size in
                    let (w, h) = (size.width / 24, size.height / 7)
                    for (i, on) in (painting ?? hours).enumerated() {
                        let square = CGRect(x: CGFloat(i % 24) * w, y: CGFloat(i / 24) * h, width: w, height: h).insetBy(dx: 0.5, dy: 0.5)
                        context.fill(Path(square), with: .color(on ? .leaf : .gray.opacity(0.25)))
                    }
                }
                .contentShape(Rectangle())
                .gesture(SpatialTapGesture().onEnded { d in
                    let i = square(d.location, g.size)
                    var new = hours
                    new[i].toggle()
                    change(new)
                })
                // Up and down is to move the page.
                .gesture(DragGesture(minimumDistance: 12).onChanged { d in
                    if painting == nil {
                        guard abs(d.translation.width) > abs(d.translation.height) else { return }
                        (painting, mark) = (hours, !hours[square(d.startLocation, g.size)])
                        painting?[square(d.startLocation, g.size)] = mark
                    }
                    painting?[square(d.location, g.size)] = mark
                }.onEnded { _ in
                    if let painting { change(painting) }
                    painting = nil
                })
            }
        }
        .frame(height: 170)
        HStack { ForEach(["0 h", "6 h", "12 h", "18 h", "24 h"], id: \.self) { Text($0).font(.caption2).frame(maxWidth: .infinity) } }
    }

    private func square(_ at: CGPoint, _ size: CGSize) -> Int {
        let x = min(max(Int(at.x / size.width * 24), 0), 23)
        return min(max(Int(at.y / size.height * 7), 0), 6) * 24 + x
    }
}

/// Has others look as this one does.
private struct CopySheet: View {
    let camera: Camera
    @EnvironmentObject private var home: Home
    @Environment(\.dismiss) private var dismiss
    @State private var chosen: Set<String> = []

    var body: some View {
        NavigationStack {
            Form {
                Text(t("copy_detection_detail"))
                ForEach(home.cameras.filter { $0.id != camera.id && $0.online }) { c in
                    Toggle(c.name, isOn: .init(
                        get: { chosen.contains(c.id) }, set: { if $0 { chosen.insert(c.id) } else { chosen.remove(c.id) } }
                    ))
                }
                Button(t("copy_detection")) {
                    let to: Json = ["these": Array(chosen)]
                    Task { await home.order("copy_detection", camera.id, to, done: t("copied")) }
                    dismiss()
                }
                .disabled(chosen.isEmpty)
            }
            .navigationTitle(t("copy_detection")).navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button(t("cancel")) { dismiss() } } }
        }
    }
}
