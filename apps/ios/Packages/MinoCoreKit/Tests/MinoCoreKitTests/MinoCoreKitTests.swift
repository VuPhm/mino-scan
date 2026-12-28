import Foundation
import XCTest
@testable import MinoCoreKit

final class MinoCoreKitTests: XCTestCase {
    private func makeSyntheticPngData(width: Int = 400, height: Int = 600) -> Data {
        // Minimal valid 24-bit BMP converted or generated raw PNG using CGImage via CoreGraphics on Apple platforms.
        #if canImport(CoreGraphics) && canImport(ImageIO) && canImport(UniformTypeIdentifiers)
        import_cg_png(width: width, height: height)
        #else
        Data()
        #endif
    }

    func testVietnameseVatInvoiceAnalysisAndExport() throws {
        let vatText = """
        HÓA ĐƠN GIÁ TRỊ GIA TĂNG (VAT INVOICE)
        Ngày 15 tháng 12 năm 2026
        Đơn vị bán hàng: CÔNG TY CỔ PHẦN VIỄN THÔNG FPT
        Mã số thuế: 0101778163
        Cộng tiền hàng: 1.136.364 đ
        Tiền thuế GTGT (10%): 113.636 đ
        Tổng cộng tiền thanh toán: 1.250.000đ
        """

        let analysis = ffiAnalyzeDocument(
            blocks: [FfiOcrBlock(text: vatText, bbox: nil)],
            fallbackDate: "2026-12-28"
        )

        XCTAssertEqual(analysis.category, .invoice)
        XCTAssertTrue(analysis.suggestedFilename.hasPrefix("2026-12-15_Invoice_"))
        XCTAssertTrue(analysis.suggestedFilename.hasSuffix(".pdf"))

        let inv = try XCTUnwrap(analysis.invoice)
        XCTAssertEqual(inv.totalAmount, 1_250_000.0)
        XCTAssertEqual(inv.subtotal, 1_136_364.0)
        XCTAssertEqual(inv.vatAmount, 113_636.0)
        XCTAssertEqual(inv.currency, .vnd)
        XCTAssertEqual(inv.currency.format(1_250_000.0), "1.250.000 đ")

        let csvBytes = Data(try ffiExportInvoicesCsv(invoices: [inv]))
        XCTAssertEqual(Array(csvBytes.prefix(3)), [0xEF, 0xBB, 0xBF])
        let csvString = String(decoding: csvBytes.dropFirst(3), as: UTF8.self)
        XCTAssertTrue(csvString.contains("CÔNG TY CỔ PHẦN VIỄN THÔNG FPT"))
        XCTAssertTrue(csvString.contains("1250000"))

        let xlsxBytes = Data(try ffiExportInvoicesXlsx(invoices: [inv]))
        XCTAssertEqual(Array(xlsxBytes.prefix(4)), [0x50, 0x4B, 0x03, 0x04])
    }

    func testCccdSearchablePdfAndTrueRedactionThroughUniFFI() throws {
        let headerBox = FfiBBox(x: 0.10, y: 0.08, width: 0.70, height: 0.06)
        let cccdBox = FfiBBox(x: 0.12, y: 0.25, width: 0.55, height: 0.06)

        let blocks = [
            FfiOcrBlock(text: "CĂN CƯỚC CÔNG DÂN", bbox: headerBox),
            FfiOcrBlock(text: "Số: 079095012345", bbox: cccdBox),
        ]

        let pii = ffiDetectPii(blocks: blocks)
        let cccdMatch = try XCTUnwrap(pii.first(where: { $0.kind == .vnCccd }))
        XCTAssertEqual(cccdMatch.value, "079095012345")
        let redactBox = try XCTUnwrap(cccdMatch.redactionBbox)

        let imgBytes = makeSyntheticPngData()
        XCTAssertFalse(imgBytes.isEmpty)

        let pdfBytes = try ffiBuildSearchablePdf(
            pages: [FfiScanPage(imageBytes: imgBytes, ocrBlocks: blocks)],
            options: MinoCoreHelpers.defaultPdfOptions
        )

        let textBefore = try ffiExtractPdfPageText(pdfBytes: pdfBytes, pageNumber: 1)
        XCTAssertTrue(textBefore.contains("CĂN CƯỚC CÔNG DÂN"))
        XCTAssertTrue(textBefore.contains("079095012345"))

        let redactedPdf = try ffiRedactPdf(
            pdfBytes: pdfBytes,
            redactions: [FfiPageRedaction(pageNumber: 1, boxes: [redactBox])]
        )

        let textAfter = try ffiExtractPdfPageText(pdfBytes: redactedPdf, pageNumber: 1)
        XCTAssertTrue(textAfter.contains("CĂN CƯỚC CÔNG DÂN"))
        XCTAssertFalse(textAfter.contains("079095012345"))
    }

    func testFts5StoreUnaccentedVietnameseSearch() throws {
        let store = try FfiMinoStore.openInMemory()
        let vnText = """
        Hóa đơn điện lực tháng 12
        Tổng cộng: 1.250.000 đ
        """
        let inv = ffiParseInvoice(ocrText: vnText)

        try store.upsertDocument(
            doc: FfiDocumentRecord(
                id: "swift-doc-1",
                title: "2026-12-15_Invoice_Dien_Luc.pdf",
                category: .invoice,
                filePath: "/local/dien_luc.pdf",
                pageCount: 1,
                documentDate: "2026-12-15",
                ocrText: vnText,
                createdAt: "2026-12-15T09:00:00Z",
                updatedAt: "2026-12-15T09:00:00Z"
            ),
            invoice: inv
        )

        let hits = try store.search(query: "hoa don dien luc", limit: 10)
        XCTAssertEqual(hits.count, 1)
        XCTAssertEqual(hits.first?.docId, "swift-doc-1")

        let docs = try store.listDocuments(categoryFilter: .invoice, limit: 10)
        XCTAssertEqual(docs.count, 1)
    }
}

#if canImport(CoreGraphics) && canImport(ImageIO) && canImport(UniformTypeIdentifiers)
import CoreGraphics
import ImageIO
import UniformTypeIdentifiers

private func import_cg_png(width: Int, height: Int) -> Data {
    let colorSpace = CGColorSpaceCreateDeviceRGB()
    guard let ctx = CGContext(
        data: nil,
        width: width,
        height: height,
        bitsPerComponent: 8,
        bytesPerRow: width * 4,
        space: colorSpace,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
    ) else {
        return Data()
    }
    ctx.setFillColor(red: 1, green: 1, blue: 1, alpha: 1)
    ctx.fill(CGRect(x: 0, y: 0, width: width, height: height))
    ctx.setFillColor(red: 0.1, green: 0.1, blue: 0.2, alpha: 1)
    ctx.fill(CGRect(x: 48, y: 400, width: 220, height: 32))

    guard let cgImage = ctx.makeImage() else {
        return Data()
    }
    let data = NSMutableData()
    guard let dest = CGImageDestinationCreateWithData(
        data,
        UTType.png.identifier as CFString,
        1,
        nil
    ) else {
        return Data()
    }
    CGImageDestinationAddImage(dest, cgImage, nil)
    guard CGImageDestinationFinalize(dest) else {
        return Data()
    }
    return data as Data
}
#endif
