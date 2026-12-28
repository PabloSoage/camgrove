import SwiftUI

/// What a camera covers of its picture (crates/baichuan/src/hidden.rs). In thousandths of it.
struct Hidden: Equatable {
    var on: Bool
    let most: Int
    var areas: [CGRect]

    init?(_ from: Any?) {
        guard let o = from as? Json, let on = o["on"] as? Bool, let most = o["most"] as? Int else { return nil }
        (self.on, self.most) = (on, most)
        areas = (o["areas"] as? [[String: Int]] ?? []).map {
            CGRect(x: $0["x"] ?? 0, y: $0["y"] ?? 0, width: $0["width"] ?? 0, height: $0["height"] ?? 0)
        }
    }

    var json: Json {
        [
            "on": on, "most": most,
            "areas": areas.map { ["x": Int($0.minX), "y": Int($0.minY), "width": Int($0.width), "height": Int($0.height)] },
        ]
    }

    /// From one corner to the other, whichever they are.
    static func between(_ a: CGPoint, _ b: CGPoint, _ size: CGSize) -> CGRect {
        func part(_ n: CGFloat, _ all: CGFloat) -> CGFloat { (min(max(n / all, 0), 1) * 1000).rounded() }
        let (x1, x2, y1, y2) = (part(a.x, size.width), part(b.x, size.width), part(a.y, size.height), part(b.y, size.height))
        return CGRect(x: min(x1, x2), y: min(y1, y2), width: abs(x1 - x2), height: abs(y1 - y2))
    }
}

/// The parts of the picture that a camera covers, drawn over it. Nothing if it does not cover any.
struct HiddenAreas: View {
    let camera: Camera
    @EnvironmentObject private var home: Home
    @State private var now: Hidden?
    @State private var first: Hidden?
    @State private var looked = false
    @State private var photo: UIImage?
    /// Only when it is asked for: whoever goes down the page with a finger over the picture would cover it.
    @State private var drawing = false
    @State private var new: CGRect?
    @State private var last: Task<Void, Never>?

    var body: some View {
        if let hidden = now {
            Section {
                Toggle(t("set_privacy_mask"), isOn: .init(get: { hidden.on }, set: { on in change { $0.on = on } }))
                if hidden.most == 0 { Text(t("hidden_areas_turn")).font(.footnote) } else { editor(hidden) }
            } header: { Text(t("hidden_areas")) } footer: { Text(t("hidden_areas_touch")) }
        } else if !looked {
            // Something has to be in sight to ask for it: nothing at all never appears.
            ProgressView().task { await look() }
        }
    }

    @ViewBuilder private func editor(_ hidden: Hidden) -> some View {
        GeometryReader { g in
            ZStack {
                Color.gray.opacity(0.3)
                if let photo { Image(uiImage: photo).resizable() }
                Canvas { context, size in draw(context, size, hidden) }
            }
            .contentShape(Rectangle())
            .onTapGesture { at in
                let p = CGPoint(x: at.x / g.size.width * 1000, y: at.y / g.size.height * 1000)
                // The last one is above the others.
                if let i = hidden.areas.lastIndex(where: { $0.contains(p) }) { change { $0.areas.remove(at: i) } }
            }
            .highPriorityGesture(DragGesture(minimumDistance: 8).onChanged { d in
                new = Hidden.between(d.startLocation, d.location, g.size)
            }.onEnded { _ in
                if let new, new.width >= 30, new.height >= 30, hidden.areas.count < hidden.most {
                    change { $0.areas.append(new); $0.on = true }
                }
                new = nil
            }, including: drawing ? .all : .subviews)
        }
        .aspectRatio(photo.map { $0.size.width / max($0.size.height, 1) } ?? 16 / 9, contentMode: .fit)
        .clipShape(RoundedRectangle(cornerRadius: 10))
        .task { if photo == nil { photo = Home.image(await Core.ask("photo", camera.id, "sub").value) } }
        .accessibilityElement().accessibilityLabel(t("hidden_areas")).accessibilityIdentifier("hidden")
        Toggle(t("cover"), isOn: $drawing).disabled(!drawing && hidden.areas.count >= hidden.most)
        HStack {
            Button(t("remove_all")) { change { $0.areas = [] } }.disabled(hidden.areas.isEmpty)
            if let first, first != hidden { Button(t("as_it_was")) { change { $0 = first } } }
            Spacer()
            Text(t("hidden_areas_count", "\(hidden.areas.count)", "\(hidden.most)")).font(.caption).foregroundStyle(.secondary)
        }
        .buttonStyle(.bordered)
    }

    private func draw(_ context: GraphicsContext, _ size: CGSize, _ hidden: Hidden) {
        func place(_ a: CGRect) -> Path {
            let (w, h) = (size.width / 1000, size.height / 1000)
            return Path(CGRect(x: a.minX * w, y: a.minY * h, width: a.width * w, height: a.height * h))
        }
        for a in hidden.areas {
            context.fill(place(a), with: .color(.black.opacity(hidden.on ? 0.85 : 0.45)))
            context.stroke(place(a), with: .color(.white.opacity(0.7)), lineWidth: 1.5)
        }
        if let new {
            context.fill(place(new), with: .color(.leaf.opacity(0.3)))
            context.stroke(place(new), with: .color(.leaf), lineWidth: 2)
        }
    }

    private func change(_ how: (inout Hidden) -> Void) {
        guard var to = now else { return }
        how(&to)
        now = to
        // One after another: the last one is the one that stays.
        let before = last
        last = Task {
            await before?.value
            if !(await home.order("set_hidden", camera.id, to.json)) { await look() }
        }
    }

    private func look() async {
        let answer = await Core.ask("hidden", camera.id)
        now = answer.kind == "hidden" ? Hidden(answer.value) : nil
        if first == nil { first = now }
        looked = true
    }
}
