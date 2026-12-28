import PDFKit
import SwiftUI

struct PDFKitView: UIViewRepresentable {
    let url: URL
    var reloadToken: String = ""

    func makeUIView(context: Context) -> PDFView {
        let view = PDFView()
        view.autoScales = true
        view.displayMode = .singlePageContinuous
        view.displayDirection = .vertical
        view.backgroundColor = .secondarySystemBackground
        view.document = PDFDocument(url: url)
        return view
    }

    func updateUIView(_ uiView: PDFView, context: Context) {
        if uiView.document?.documentURL != url || context.coordinator.lastToken != reloadToken {
            uiView.document = PDFDocument(url: url)
            context.coordinator.lastToken = reloadToken
        }
    }

    func makeCoordinator() -> Coordinator {
        Coordinator(lastToken: reloadToken)
    }

    final class Coordinator {
        var lastToken: String
        init(lastToken: String) {
            self.lastToken = lastToken
        }
    }
}
