import Foundation
import MinoCoreKit
import SwiftUI
import UIKit

enum DemoPreset: String, CaseIterable, Identifiable {
    case vnVatInvoice
    case vnCccdCard
    case enInvoice

    var id: String { rawValue }

    var label: String {
        switch self {
        case .vnVatInvoice: return "Mẫu Hóa đơn VAT 1.250.000đ"
        case .vnCccdCard: return "Mẫu CCCD 12 số (Thử Redact)"
        case .enInvoice: return "Sample English Invoice ($1,247.75)"
        }
    }
}

enum ExportFormat {
    case csv
    case xlsx

    var fileExtension: String {
        switch self {
        case .csv: return "csv"
        case .xlsx: return "xlsx"
        }
    }
}

struct DocumentSession: Identifiable, Hashable {
    let id: String
    var record: FfiDocumentRecord
    var analysis: FfiDocumentAnalysis
    var pageBlocks: [[FfiOcrBlock]]
    var fileURL: URL
    var isRedacted: Bool

    static func == (lhs: DocumentSession, rhs: DocumentSession) -> Bool {
        lhs.id == rhs.id && lhs.isRedacted == rhs.isRedacted && lhs.record.updatedAt == rhs.record.updatedAt
    }

    func hash(into hasher: inout Hasher) {
        hasher.combine(id)
        hasher.combine(isRedacted)
        hasher.combine(record.updatedAt)
    }
}

@MainActor
final class VaultViewModel: ObservableObject {
    @Published var documents: [FfiDocumentRecord] = []
    @Published var searchResults: [FfiSearchHit] = []
    @Published var searchQuery: String = "" {
        didSet { refreshSearchOrList() }
    }
    @Published var selectedCategory: FfiDocCategory? = nil {
        didSet { refreshDocuments() }
    }
    @Published var isProcessing: Bool = false
    @Published var statusMessage: String?
    @Published var errorMessage: String?
    @Published var activeSession: DocumentSession?

    private let store: FfiMinoStore?
    private let scansDirectory: URL
    private var sessionCache: [String: DocumentSession] = [:]

    init() {
        let fm = FileManager.default
        let appSupport = fm.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? fm.temporaryDirectory
        try? fm.createDirectory(at: appSupport, withIntermediateDirectories: true)

        let docsDir = fm.urls(for: .documentDirectory, in: .userDomainMask).first
            ?? fm.temporaryDirectory
        self.scansDirectory = docsDir.appendingPathComponent("Scans", isDirectory: true)
        try? fm.createDirectory(at: scansDirectory, withIntermediateDirectories: true)

        let dbURL = appSupport.appendingPathComponent("minoscan.sqlite3")
        do {
            self.store = try FfiMinoStore.open(dbPath: dbURL.path)
        } catch {
            self.store = try? FfiMinoStore.openInMemory()
            self.errorMessage = "Không mở được kho dữ liệu cục bộ: \(error.localizedDescription)"
        }
        refreshDocuments()
    }

    func refreshDocuments() {
        guard let store else { return }
        do {
            documents = try store.listDocuments(categoryFilter: selectedCategory, limit: 200)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func refreshSearchOrList() {
        let trimmed = searchQuery.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            searchResults = []
            refreshDocuments()
            return
        }
        guard let store else { return }
        do {
            searchResults = try store.search(query: trimmed, limit: 50)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func processScannedImages(_ images: [UIImage]) async {
        guard !images.isEmpty else { return }
        isProcessing = true
        statusMessage = "Đang chạy OCR & đóng gói PDF sạch..."
        defer {
            isProcessing = false
            statusMessage = nil
        }

        do {
            var scanPages: [FfiScanPage] = []
            var allBlocks: [FfiOcrBlock] = []
            var perPageBlocks: [[FfiOcrBlock]] = []
            var textParts: [String] = []

            for img in images {
                let ocr = try await VisionOCRService.recognize(image: img)
                scanPages.append(ocr.scanPage)
                perPageBlocks.append(ocr.blocks)
                allBlocks.append(contentsOf: ocr.blocks)
                if !ocr.combinedText.isEmpty {
                    textParts.append(ocr.combinedText)
                }
            }

            let fullText = textParts.joined(separator: "\n")
            let fallbackDate = MinoCoreHelpers.todayISO()
            let analysis = ffiAnalyzeDocument(blocks: allBlocks, fallbackDate: fallbackDate)
            let pdfBytes = try ffiBuildSearchablePdf(
                pages: scanPages,
                options: MinoCoreHelpers.defaultPdfOptions
            )

            let fileURL = uniqueFileURL(preferredName: analysis.suggestedFilename)
            try Data(pdfBytes).write(to: fileURL, options: .atomic)

            let now = MinoCoreHelpers.nowTimestampISO()
            let docId = UUID().uuidString
            let record = FfiDocumentRecord(
                id: docId,
                title: fileURL.lastPathComponent,
                category: analysis.category,
                filePath: fileURL.path,
                pageCount: UInt32(images.count),
                documentDate: analysis.documentDate,
                ocrText: fullText,
                createdAt: now,
                updatedAt: now
            )

            if let store {
                try store.upsertDocument(doc: record, invoice: analysis.invoice)
            }

            let session = DocumentSession(
                id: docId,
                record: record,
                analysis: analysis,
                pageBlocks: perPageBlocks,
                fileURL: fileURL,
                isRedacted: false
            )
            sessionCache[docId] = session
            activeSession = session
            refreshDocuments()
        } catch {
            errorMessage = "Xử lý tài liệu thất bại: \(error.localizedDescription)"
        }
    }

    func importDemoSample(_ preset: DemoPreset) async {
        let lines: [String]
        switch preset {
        case .vnVatInvoice:
            lines = [
                "HÓA ĐƠN GIÁ TRỊ GIA TĂNG (VAT INVOICE)",
                "Ngày 15 tháng 12 năm 2026",
                "Đơn vị bán hàng: CÔNG TY CỔ PHẦN VIỄN THÔNG FPT",
                "Mã số thuế: 0101778163",
                "Điện thoại: 024 7300 2222",
                "STK: 19036812345678 - Techcombank",
                "Cộng tiền hàng: 1.136.364 đ",
                "Tiền thuế GTGT (10%): 113.636 đ",
                "Tổng cộng tiền thanh toán: 1.250.000đ",
            ]
        case .vnCccdCard:
            lines = [
                "CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM",
                "CĂN CƯỚC CÔNG DÂN",
                "Số / No.: 079095012345",
                "Họ và tên / Full name: Nguyễn Văn An",
                "Ngày sinh: 12/04/1995",
                "SĐT liên hệ: 0909 123 456",
                "Ngày cấp: 20/08/2024",
            ]
        case .enInvoice:
            lines = [
                "Acme Cloud Services Inc.",
                "Invoice #: INV-2026-1042",
                "Invoice Date: December 18, 2026",
                "Email: billing@acmecloud.io",
                "Subtotal: $1,150.00",
                "Sales Tax (8.5%): $97.75",
                "Total Due: $1,247.75",
            ]
        }

        let image = renderSyntheticDocumentImage(lines: lines)
        await processScannedImages([image])
    }

    func session(for docId: String) -> DocumentSession? {
        if let cached = sessionCache[docId] {
            return cached
        }
        guard let store,
              let record = try? store.getDocument(docId: docId) else {
            return nil
        }
        let url = URL(fileURLWithPath: record.filePath)
        var restoredPages: [[FfiOcrBlock]] = []
        if let pdfData = try? Data(contentsOf: url) {
            for p in 1...max(1, Int(record.pageCount)) {
                if let pageBlocks = try? ffiExtractPdfPageBlocks(pdfBytes: pdfData, pageNumber: UInt32(p)),
                   !pageBlocks.isEmpty {
                    restoredPages.append(pageBlocks)
                }
            }
        }
        let allBlocks: [FfiOcrBlock]
        if restoredPages.isEmpty {
            let fallback = FfiOcrBlock(text: record.ocrText, bbox: nil)
            restoredPages = [[fallback]]
            allBlocks = [fallback]
        } else {
            allBlocks = restoredPages.flatMap { $0 }
        }
        let analysis = ffiAnalyzeDocument(blocks: allBlocks, fallbackDate: MinoCoreHelpers.todayISO())
        let built = DocumentSession(
            id: record.id,
            record: record,
            analysis: analysis,
            pageBlocks: restoredPages,
            fileURL: url,
            isRedacted: record.title.contains("_Redacted")
        )
        sessionCache[docId] = built
        return built
    }

    func rotatePage(for session: DocumentSession, pageNumber: UInt32 = 1, degrees: Int32 = 90) async -> DocumentSession? {
        isProcessing = true
        statusMessage = "Đang xoay trang PDF..."
        defer {
            isProcessing = false
            statusMessage = nil
        }
        do {
            let pdfData = try Data(contentsOf: session.fileURL)
            let rotatedBytes = try ffiRotatePdfPage(
                pdfBytes: pdfData,
                pageNumber: pageNumber,
                deltaDegrees: degrees
            )
            try rotatedBytes.write(to: session.fileURL, options: .atomic)
            var updatedRecord = session.record
            updatedRecord.updatedAt = MinoCoreHelpers.nowTimestampISO()
            if let store {
                try store.upsertDocument(doc: updatedRecord, invoice: session.analysis.invoice)
            }
            let updatedSession = DocumentSession(
                id: session.id,
                record: updatedRecord,
                analysis: session.analysis,
                pageBlocks: session.pageBlocks,
                fileURL: session.fileURL,
                isRedacted: session.isRedacted
            )
            sessionCache[session.id] = updatedSession
            activeSession = updatedSession
            refreshDocuments()
            return updatedSession
        } catch {
            errorMessage = "Xoay trang thất bại: \(error.localizedDescription)"
            return nil
        }
    }

    func extractEmbeddedText(for session: DocumentSession) -> String {
        guard let pdfData = try? Data(contentsOf: session.fileURL) else {
            return ""
        }
        var pages: [String] = []
        for p in 1...max(1, Int(session.record.pageCount)) {
            if let text = try? ffiExtractPdfPageText(pdfBytes: pdfData, pageNumber: UInt32(p)),
               !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                pages.append(session.record.pageCount > 1 ? "--- Trang \(p) ---\n\(text)" : text)
            }
        }
        return pages.joined(separator: "\n\n")
    }

    func applyTrueRedaction(for session: DocumentSession) async -> DocumentSession? {
        isProcessing = true
        statusMessage = "Đang đốt pixel & xóa text ẩn..."
        defer {
            isProcessing = false
            statusMessage = nil
        }

        do {
            let pdfData = try Data(contentsOf: session.fileURL)
            var pageRedactions: [FfiPageRedaction] = []

            for (idx, blocks) in session.pageBlocks.enumerated() {
                let matches = ffiDetectPii(blocks: blocks)
                let boxes = matches.compactMap { $0.redactionBbox ?? $0.spanBbox }
                if !boxes.isEmpty {
                    pageRedactions.append(FfiPageRedaction(pageNumber: UInt32(idx + 1), boxes: boxes))
                }
            }

            guard !pageRedactions.isEmpty else {
                errorMessage = "Không tìm thấy tọa độ PII cần che trên tài liệu này."
                return nil
            }

            let redactedBytes = try ffiRedactPdf(
                pdfBytes: pdfData,
                redactions: pageRedactions
            )

            let baseName = session.fileURL.deletingPathExtension().lastPathComponent
            let redactedURL = uniqueFileURL(preferredName: "\(baseName)_Redacted.pdf")
            try redactedBytes.write(to: redactedURL, options: .atomic)

            var extractedPages: [String] = []
            for p in 1...max(1, Int(session.record.pageCount)) {
                if let text = try? ffiExtractPdfPageText(pdfBytes: redactedBytes, pageNumber: UInt32(p)) {
                    extractedPages.append(text)
                }
            }
            let safeText = extractedPages.joined(separator: "\n")
            let now = MinoCoreHelpers.nowTimestampISO()

            if let store {
                try store.updateAfterRedaction(
                    docId: session.id,
                    newFilePath: redactedURL.path,
                    redactedOcrText: safeText,
                    updatedAt: now
                )
            }

            var updatedRecord = session.record
            updatedRecord.filePath = redactedURL.path
            updatedRecord.ocrText = safeText
            updatedRecord.title = redactedURL.lastPathComponent
            updatedRecord.updatedAt = now

            let updatedAnalysis = ffiAnalyzeDocument(
                blocks: [FfiOcrBlock(text: safeText, bbox: nil)],
                fallbackDate: MinoCoreHelpers.todayISO()
            )

            let updatedSession = DocumentSession(
                id: session.id,
                record: updatedRecord,
                analysis: updatedAnalysis,
                pageBlocks: session.pageBlocks,
                fileURL: redactedURL,
                isRedacted: true
            )
            sessionCache[session.id] = updatedSession
            activeSession = updatedSession
            refreshDocuments()
            return updatedSession
        } catch {
            errorMessage = "True Redaction thất bại: \(error.localizedDescription)"
            return nil
        }
    }

    func exportInvoices(format: ExportFormat, customList: [FfiInvoice]? = nil) -> URL? {
        do {
            let invoices: [FfiInvoice]
            if let customList {
                invoices = customList
            } else if let store {
                invoices = try store.listInvoices(currencyFilter: nil).map(\.invoice)
            } else {
                invoices = []
            }
            guard !invoices.isEmpty else {
                errorMessage = "Chưa có hóa đơn nào để xuất bảng."
                return nil
            }

            let bytes: Data
            switch format {
            case .csv:
                bytes = try ffiExportInvoicesCsv(invoices: invoices)
            case .xlsx:
                bytes = try ffiExportInvoicesXlsx(invoices: invoices)
            }

            let outURL = FileManager.default.temporaryDirectory
                .appendingPathComponent("MinoScan_Invoices_\(MinoCoreHelpers.todayISO()).\(format.fileExtension)")
            try bytes.write(to: outURL, options: .atomic)
            return outURL
        } catch {
            errorMessage = "Xuất bảng thất bại: \(error.localizedDescription)"
            return nil
        }
    }

    func deleteDocument(id: String) {
        if let store {
            _ = try? store.deleteDocument(docId: id)
        }
        if let session = sessionCache.removeValue(forKey: id) {
            try? FileManager.default.removeItem(at: session.fileURL)
        }
        refreshSearchOrList()
    }

    private func uniqueFileURL(preferredName: String) -> URL {
        let fm = FileManager.default
        var candidate = scansDirectory.appendingPathComponent(preferredName)
        if !fm.fileExists(atPath: candidate.path) {
            return candidate
        }
        let stem = candidate.deletingPathExtension().lastPathComponent
        let ext = candidate.pathExtension
        var index = 2
        repeat {
            candidate = scansDirectory.appendingPathComponent("\(stem)_\(index).\(ext)")
            index += 1
        } while fm.fileExists(atPath: candidate.path)
        return candidate
    }

    private func renderSyntheticDocumentImage(lines: [String]) -> UIImage {
        let size = CGSize(width: 1240, height: 1754)
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1.0
        format.opaque = true
        let renderer = UIGraphicsImageRenderer(size: size, format: format)
        return renderer.image { ctx in
            UIColor.white.setFill()
            ctx.fill(CGRect(origin: .zero, size: size))

            var y: CGFloat = 110
            for (idx, line) in lines.enumerated() {
                let isTitle = idx == 0
                let attrs: [NSAttributedString.Key: Any] = [
                    .font: UIFont.systemFont(ofSize: isTitle ? 44 : 34, weight: isTitle ? .bold : .regular),
                    .foregroundColor: UIColor.black,
                ]
                let rect = CGRect(x: 90, y: y, width: size.width - 180, height: 70)
                (line as NSString).draw(in: rect, withAttributes: attrs)
                y += isTitle ? 95 : 78
            }
        }
    }
}
