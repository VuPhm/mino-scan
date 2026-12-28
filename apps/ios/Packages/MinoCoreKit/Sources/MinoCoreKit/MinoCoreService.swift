import Foundation

public extension FfiDocCategory {
    var displayName: String {
        switch self {
        case .invoice: return "Hóa đơn"
        case .receipt: return "Biên lai"
        case .idCard: return "CCCD / ID"
        case .contract: return "Hợp đồng"
        case .note: return "Ghi chú"
        case .document: return "Tài liệu"
        }
    }

    var systemImageName: String {
        switch self {
        case .invoice: return "doc.text.magnifyingglass"
        case .receipt: return "receipt"
        case .idCard: return "person.text.rectangle"
        case .contract: return "signature"
        case .note: return "note.text"
        case .document: return "doc"
        }
    }

    var badgeColorName: String {
        switch self {
        case .invoice: return "indigo"
        case .receipt: return "teal"
        case .idCard: return "orange"
        case .contract: return "purple"
        case .note: return "yellow"
        case .document: return "gray"
        }
    }
}

public extension FfiPiiKind {
    var displayName: String {
        switch self {
        case .vnCccd: return "CCCD"
        case .vnCmnd: return "CMND"
        case .phone: return "SĐT"
        case .bankAccount: return "STK"
        case .creditCard: return "Thẻ"
        case .email: return "Email"
        case .usSsn: return "SSN"
        case .iban: return "IBAN"
        }
    }
}

public extension FfiCurrency {
    var code: String {
        switch self {
        case .vnd: return "VND"
        case .usd: return "USD"
        case .eur: return "EUR"
        case .gbp: return "GBP"
        case .jpy: return "JPY"
        case .unknown: return ""
        }
    }

    func format(_ amount: Double) -> String {
        let formatter = NumberFormatter()
        formatter.numberStyle = .decimal
        switch self {
        case .vnd:
            formatter.groupingSeparator = "."
            formatter.maximumFractionDigits = 0
            return "\(formatter.string(from: NSNumber(value: amount)) ?? String(format: "%.0f", amount)) đ"
        case .usd:
            formatter.groupingSeparator = ","
            formatter.decimalSeparator = "."
            formatter.minimumFractionDigits = 2
            formatter.maximumFractionDigits = 2
            return "$\(formatter.string(from: NSNumber(value: amount)) ?? String(format: "%.2f", amount))"
        case .eur:
            formatter.groupingSeparator = "."
            formatter.decimalSeparator = ","
            formatter.minimumFractionDigits = 2
            formatter.maximumFractionDigits = 2
            return "€\(formatter.string(from: NSNumber(value: amount)) ?? String(format: "%.2f", amount))"
        case .gbp:
            formatter.groupingSeparator = ","
            formatter.decimalSeparator = "."
            formatter.minimumFractionDigits = 2
            formatter.maximumFractionDigits = 2
            return "£\(formatter.string(from: NSNumber(value: amount)) ?? String(format: "%.2f", amount))"
        case .jpy:
            formatter.groupingSeparator = ","
            formatter.maximumFractionDigits = 0
            return "¥\(formatter.string(from: NSNumber(value: amount)) ?? String(format: "%.0f", amount))"
        case .unknown:
            formatter.maximumFractionDigits = 2
            return formatter.string(from: NSNumber(value: amount)) ?? "\(amount)"
        }
    }
}

public enum MinoCoreHelpers {
    public static let defaultPdfOptions = FfiPdfOptions(
        jpegQuality: 78,
        enhancePaper: true,
        maxEdgePx: 2200
    )

    public static func todayISO() -> String {
        let df = DateFormatter()
        df.dateFormat = "yyyy-MM-dd"
        df.locale = Locale(identifier: "en_US_POSIX")
        return df.string(from: Date())
    }

    public static func nowTimestampISO() -> String {
        ISO8601DateFormatter().string(from: Date())
    }
}
