import AVFoundation
import CoreImage
import PhotosUI
import SwiftUI

/// Finds the QR of a device or a hub, with the camera of the phone or in a picture. Gives its number or its link.
struct Scanner: View {
    let found: (String) -> Void
    @EnvironmentObject private var home: Home
    @State private var looking = false
    @State private var picture: PhotosPickerItem?

    var body: some View {
        if AVCaptureDevice.default(for: .video) != nil {
            Button { Task { await scan() } } label: { Label(t("scan_qr"), systemImage: "qrcode.viewfinder") }
                .sheet(isPresented: $looking) { sheet }
        }
        PhotosPicker(selection: $picture, matching: .images) { Label(t("scan_photo"), systemImage: "photo") }
            .onChange(of: picture) { new in
                guard let new else { return }
                picture = nil
                Task {
                    // One that cannot be opened is not one without a QR.
                    guard let data = try? await new.loadTransferable(type: Data.self) else { return home.say(t("problem_unknown")) }
                    if let text = await Core.run({ Self.inPicture(data) }) { found(text) } else { home.say(t("scan_nothing")) }
                }
            }
    }

    private var sheet: some View {
        NavigationStack {
            Eye { text in
                looking = false
                found(text)
            }
            .ignoresSafeArea(edges: .bottom)
            .overlay(alignment: .bottom) {
                Text(t("scan_about")).padding().frame(maxWidth: .infinity).background(.thinMaterial)
            }
            .navigationTitle(t("scan_qr")).navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button(t("cancel")) { looking = false } } }
        }
    }

    private func scan() async {
        if await AVCaptureDevice.requestAccess(for: .video) { looking = true } else { home.say(t("scan_denied")) }
    }

    /// Of what a QR says, what is of use here.
    static func said(_ text: String) -> String? { Core.taken(camgrove_in_qr(text)) }

    private static func inPicture(_ data: Data) -> String? {
        guard let image = CIImage(data: data, options: [.applyOrientationProperty: true]) else { return nil }
        let reader = CIDetector(ofType: CIDetectorTypeQRCode, context: nil, options: [CIDetectorAccuracy: CIDetectorAccuracyHigh])
        return (reader?.features(in: image) ?? []).compactMap { ($0 as? CIQRCodeFeature)?.messageString }.compactMap(said).first
    }
}

/// What the camera of the phone sees, until there is a QR that is of use.
private struct Eye: UIViewRepresentable {
    let found: (String) -> Void

    func makeUIView(context: Context) -> Sight {
        let view = Sight()
        view.begin(context.coordinator)
        return view
    }

    func updateUIView(_: Sight, context _: Context) {}
    static func dismantleUIView(_ view: Sight, coordinator _: Reader) { view.end() }
    func makeCoordinator() -> Reader { Reader(found) }

    final class Reader: NSObject, AVCaptureMetadataOutputObjectsDelegate {
        private var found: ((String) -> Void)?

        init(_ found: @escaping (String) -> Void) { self.found = found }

        func metadataOutput(_: AVCaptureMetadataOutput, didOutput all: [AVMetadataObject], from _: AVCaptureConnection) {
            let texts = all.compactMap { ($0 as? AVMetadataMachineReadableCodeObject)?.stringValue }
            guard let text = texts.compactMap(Scanner.said).first, let found else { return }
            // Only once.
            self.found = nil
            found(text)
        }
    }

    final class Sight: UIView {
        private let session = AVCaptureSession()
        private let turn = DispatchQueue(label: "camgrove.scan")

        override class var layerClass: AnyClass { AVCaptureVideoPreviewLayer.self }
        private var preview: AVCaptureVideoPreviewLayer { layer as! AVCaptureVideoPreviewLayer }

        func begin(_ reader: Reader) {
            (preview.session, preview.videoGravity) = (session, .resizeAspectFill)
            guard let camera = AVCaptureDevice.default(for: .video), let input = try? AVCaptureDeviceInput(device: camera),
                  session.canAddInput(input) else { return }
            session.addInput(input)
            let output = AVCaptureMetadataOutput()
            guard session.canAddOutput(output) else { return }
            session.addOutput(output)
            output.setMetadataObjectsDelegate(reader, queue: .main)
            if output.availableMetadataObjectTypes.contains(.qr) { output.metadataObjectTypes = [.qr] }
            // It waits for the camera, and the screen cannot.
            turn.async { [session] in session.startRunning() }
        }

        func end() { turn.async { [session] in session.stopRunning() } }

        override func layoutSubviews() {
            super.layoutSubviews()
            guard let way = window?.windowScene?.interfaceOrientation, let to = preview.connection, to.isVideoOrientationSupported else { return }
            to.videoOrientation = switch way {
            case .landscapeLeft: .landscapeLeft
            case .landscapeRight: .landscapeRight
            case .portraitUpsideDown: .portraitUpsideDown
            default: .portrait
            }
        }
    }
}
