import MinoCoreKit
import SwiftUI

struct DocumentDetailView: View {
    @EnvironmentObject private var vault: VaultViewModel
    @State var session: DocumentSession
    @State private var exportedURL: URL?
    @State private var showExportShare = false
    @State private var showOcrSheet = false
    @State private var ocrLayerText = ""
    @State private var copiedToast = false

    private var fileSizeLabel: String {
        let attrs = try? FileManager.default.attributesOfItem(atPath: session.fileURL.path)
        let bytes = (attrs?[.size] as? NSNumber)?.int64Value ?? 0
        return ByteCountFormatter.string(fromByteCount: bytes, countStyle: .file)
    }

    private var piiKindsSummary: String {
        let kinds = Array(Set(session.analysis.piiMatches.map { $0.kind.displayName })).sorted()
        return kinds.joined(separator: ", ")
    }

    var body: some View {
        VStack(spacing: 0) {
            PDFKitView(url: session.fileURL, reloadToken: session.record.updatedAt)
                .ignoresSafeArea(edges: .horizontal)

            Divider()

            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 10) {
                    Label(session.record.category.displayName, systemImage: session.record.category.systemImageName)
                    Text("•")
                    Text("\(session.record.pageCount) trang")
                    Text("•")
                    Text(fileSizeLabel)
                    Spacer()
                    if session.isRedacted {
                        Label("Đã che vĩnh viễn", systemImage: "checkmark.shield.fill")
                            .foregroundStyle(.green)
                    }
                }
                .font(.caption)
                .foregroundStyle(.secondary)

                proactiveActionChips

                if let invoice = session.analysis.invoice {
                    invoiceSummaryCard(invoice)
                }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 12)
            .background(.ultraThinMaterial)
        }
        .navigationTitle(session.record.title)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Menu {
                    Button {
                        ocrLayerText = vault.extractEmbeddedText(for: session)
                        showOcrSheet = true
                    } label: {
                        Label("Xem lớp chữ ẩn (OCR Layer)", systemImage: "text.viewfinder")
                    }

                    Button {
                        Task {
                            if let rotated = await vault.rotatePage(for: session, pageNumber: 1, degrees: 90) {
                                session = rotated
                            }
                        }
                    } label: {
                        Label("Xoay trang 90°", systemImage: "rotate.right")
                    }

                    Divider()

                    ShareLink(item: session.fileURL) {
                        Label("Chia sẻ PDF sạch", systemImage: "square.and.arrow.up")
                    }
                } label: {
                    Image(systemName: "ellipsis.circle")
                }
            }
        }
        .overlay {
            if vault.isProcessing {
                processingOverlay
            }
        }
        .sheet(isPresented: $showExportShare) {
            if let exportedURL {
                ShareSheet(items: [exportedURL])
            }
        }
        .sheet(isPresented: $showOcrSheet) {
            ocrInspectorSheet
        }
    }

    private var proactiveActionChips: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 10) {
                // Proactive Chip 1: True Privacy Redaction
                if !session.isRedacted && !session.analysis.piiMatches.isEmpty {
                    Button {
                        Task {
                            if let updated = await vault.applyTrueRedaction(for: session) {
                                session = updated
                            }
                        }
                    } label: {
                        Label(
                            "Che \(session.analysis.piiMatches.count) thông tin nhạy cảm (\(piiKindsSummary))",
                            systemImage: "shield.lefthalf.filled"
                        )
                        .font(.subheadline.weight(.semibold))
                        .padding(.horizontal, 14)
                        .padding(.vertical, 9)
                        .background(Color.orange.opacity(0.18))
                        .foregroundStyle(.orange)
                        .clipShape(Capsule())
                    }
                } else if session.isRedacted {
                    Label("Đã đốt pixel & xóa text ẩn", systemImage: "checkmark.shield.fill")
                        .font(.subheadline.weight(.semibold))
                        .padding(.horizontal, 14)
                        .padding(.vertical, 9)
                        .background(Color.green.opacity(0.16))
                        .foregroundStyle(.green)
                        .clipShape(Capsule())
                }

                // Proactive Chip 2: Export Invoice to XLSX / CSV
                if let invoice = session.analysis.invoice {
                    Button {
                        if let url = vault.exportInvoices(format: .xlsx, customList: [invoice]) {
                            exportedURL = url
                            showExportShare = true
                        }
                    } label: {
                        Label("Xuất Excel (.xlsx)", systemImage: "tablecells")
                            .font(.subheadline.weight(.semibold))
                            .padding(.horizontal, 14)
                            .padding(.vertical, 9)
                            .background(Color.indigo.opacity(0.16))
                            .foregroundStyle(.indigo)
                            .clipShape(Capsule())
                    }

                    Button {
                        if let url = vault.exportInvoices(format: .csv, customList: [invoice]) {
                            exportedURL = url
                            showExportShare = true
                        }
                    } label: {
                        Label("Xuất CSV", systemImage: "doc.plaintext")
                            .font(.subheadline.weight(.semibold))
                            .padding(.horizontal, 14)
                            .padding(.vertical, 9)
                            .background(Color.teal.opacity(0.16))
                            .foregroundStyle(.teal)
                            .clipShape(Capsule())
                    }
                }

                // Chip 3: Share Clean PDF (Zero watermark)
                ShareLink(item: session.fileURL) {
                    Label("Gửi PDF sạch", systemImage: "paperplane.fill")
                        .font(.subheadline.weight(.semibold))
                        .padding(.horizontal, 14)
                        .padding(.vertical, 9)
                        .background(Color.blue.opacity(0.14))
                        .foregroundStyle(.blue)
                        .clipShape(Capsule())
                }
            }
        }
    }

    private func invoiceSummaryCard(_ invoice: FfiInvoice) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Text(invoice.vendorName ?? "Hóa đơn")
                    .font(.subheadline.weight(.semibold))
                    .lineLimit(1)
                Spacer()
                if let total = invoice.totalAmount {
                    Text(invoice.currency.format(total))
                        .font(.headline.monospacedDigit())
                        .foregroundStyle(.indigo)
                }
            }

            HStack(spacing: 12) {
                if let date = invoice.issueDate {
                    Label(date, systemImage: "calendar")
                }
                if let taxId = invoice.taxId {
                    Label("MST: \(taxId)", systemImage: "building.2")
                }
                if let vat = invoice.vatAmount {
                    Text("VAT: \(invoice.currency.format(vat))")
                }
            }
            .font(.caption)
            .foregroundStyle(.secondary)
            .lineLimit(1)
        }
        .padding(12)
        .background(Color(.secondarySystemGroupedBackground))
        .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
    }

    private var ocrInspectorSheet: some View {
        NavigationStack {
            ScrollView {
                Text(ocrLayerText.isEmpty ? "Không có lớp chữ ẩn trong PDF." : ocrLayerText)
                    .font(.system(.footnote, design: .monospaced))
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding()
            }
            .navigationTitle("Lớp chữ ẩn trong PDF")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarLeading) {
                    Button("Đóng") { showOcrSheet = false }
                }
                ToolbarItem(placement: .topBarTrailing) {
                    Button(copiedToast ? "Đã chép" : "Sao chép") {
                        UIPasteboard.general.string = ocrLayerText
                        copiedToast = true
                        DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) {
                            copiedToast = false
                        }
                    }
                    .disabled(ocrLayerText.isEmpty)
                }
            }
        }
    }

    private var processingOverlay: some View {
        ZStack {
            Color.black.opacity(0.28).ignoresSafeArea()
            VStack(spacing: 12) {
                ProgressView()
                Text(vault.statusMessage ?? "Đang xử lý...")
                    .font(.subheadline.weight(.medium))
            }
            .padding(24)
            .background(.regularMaterial)
            .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
        }
    }
}

struct ShareSheet: UIViewControllerRepresentable {
    let items: [Any]

    func makeUIViewController(context: Context) -> UIActivityViewController {
        UIActivityViewController(activityItems: items, applicationActivities: nil)
    }

    func updateUIViewController(_ uiViewController: UIActivityViewController, context: Context) {}
}
