import Foundation
import MinoCoreKit
import UIKit
import Vision

/// On-device OCR using Apple Vision (`VNRecognizeTextRequest`, accurate, Vietnamese + English).
enum VisionOCRService {
    struct PageOCRResult {
        let scanPage: FfiScanPage
        let blocks: [FfiOcrBlock]
        let combinedText: String
    }

    static func recognize(
        image: UIImage,
        maxEdge: CGFloat = 2200,
        jpegQuality: CGFloat = 0.80
    ) async throws -> PageOCRResult {
        let upright = prepareNormalizedImage(image, maxEdge: maxEdge)
        guard let cgImage = upright.cgImage,
              let jpegData = upright.jpegData(compressionQuality: jpegQuality) else {
            throw NSError(
                domain: "MinoScan.VisionOCR",
                code: -1,
                userInfo: [NSLocalizedDescriptionKey: "Không thể đọc dữ liệu ảnh để chạy OCR."]
            )
        }

        return try await Task.detached(priority: .userInitiated) {
            let request = VNRecognizeTextRequest()
            request.recognitionLevel = .accurate
            request.recognitionLanguages = ["vi-VN", "en-US"]
            request.usesLanguageCorrection = true

            let handler = VNImageRequestHandler(cgImage: cgImage, options: [:])
            try handler.perform([request])

            let observations = request.results ?? []
            var blocks: [FfiOcrBlock] = []
            blocks.reserveCapacity(observations.count)

            for obs in observations {
                guard let candidate = obs.topCandidates(1).first else { continue }
                let text = candidate.string.trimmingCharacters(in: .whitespacesAndNewlines)
                guard !text.isEmpty else { continue }
                let rect = obs.boundingBox
                let bbox = ffiBboxFromVision(
                    x: Float(rect.origin.x),
                    y: Float(rect.origin.y),
                    width: Float(rect.size.width),
                    height: Float(rect.size.height)
                )
                blocks.append(FfiOcrBlock(text: text, bbox: bbox))
            }

            // Sort blocks top-to-bottom, left-to-right for accurate line-level parsing.
            blocks.sort { lhs, rhs in
                let ly = lhs.bbox?.y ?? 0
                let ry = rhs.bbox?.y ?? 0
                if abs(ly - ry) > 0.015 {
                    return ly < ry
                }
                return (lhs.bbox?.x ?? 0) < (rhs.bbox?.x ?? 0)
            }

            let combined = blocks.map(\.text).joined(separator: "\n")
            let scanPage = FfiScanPage(
                imageBytes: jpegData,
                ocrBlocks: blocks
            )
            return PageOCRResult(scanPage: scanPage, blocks: blocks, combinedText: combined)
        }.value
    }

    /// Renders `image` upright (`.up` orientation) at `scale = 1.0`, capped to `maxEdge` pixels,
    /// so Vision OCR coordinates match embedded PDF JPEG pixels exactly on physical iPhones.
    static func prepareNormalizedImage(_ image: UIImage, maxEdge: CGFloat) -> UIImage {
        let origSize = image.size
        guard origSize.width > 0, origSize.height > 0 else { return image }

        let longest = max(origSize.width, origSize.height)
        let ratio = longest > maxEdge ? (maxEdge / longest) : 1.0
        let targetSize = CGSize(
            width: max(1, (origSize.width * ratio).rounded()),
            height: max(1, (origSize.height * ratio).rounded())
        )

        let format = UIGraphicsImageRendererFormat()
        format.scale = 1.0
        format.opaque = true
        let renderer = UIGraphicsImageRenderer(size: targetSize, format: format)
        return renderer.image { ctx in
            UIColor.white.setFill()
            ctx.fill(CGRect(origin: .zero, size: targetSize))
            image.draw(in: CGRect(origin: .zero, size: targetSize))
        }
    }
}
