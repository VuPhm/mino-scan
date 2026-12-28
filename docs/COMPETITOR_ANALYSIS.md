# Báo Cáo Đối Thủ & Chiến Lược Sản Phẩm: MinoScan (2026)

Thị trường ứng dụng quét và xử lý PDF năm 2026 đang chứng kiến sự phân cực rõ rệt: **nhóm ứng dụng di động truyền thống bị cồng kềnh hóa ("bloatware") và lạm dụng paywall**, trong khi **nhóm công cụ AI trên Web lại tách rời khỏi trải nghiệm chụp quét di động**. Đặc biệt, việc **Microsoft Lens chính thức ngừng hoạt động đầu năm 2026** đã để lại một khoảng trống lớn cho nhóm người dùng cần một ứng dụng gọn, sạch và thông minh.

---

## 1. Bức Tranh Đối Thủ Trên Di Động (iOS & Android)

| Đối thủ | Thế mạnh cốt lõi | Tính năng AI hiện có | Điểm yếu / Nỗi đau người dùng (Pain Points) | Mô hình giá |
| :--- | :--- | :--- | :--- | :--- |
| **Adobe Scan** | Chất lượng xử lý ảnh chuẩn mực, tích hợp hệ sinh thái Acrobat. | Tự động bắt cạnh, xóa bóng/ngón tay, OCR tự động, Acrobat AI Chat. | Ép đăng nhập Adobe ID, khóa chặt vào Adobe Cloud, upsell dày đặc, phí hủy gói sớm gây bức xúc. | Freemium / ~\$9.99–\$12.99/tháng |
| **CamScanner** | Bộ công cụ văn phòng "tất cả trong một", chuyển đổi đa định dạng. | Làm nét chữ, dịch trực tiếp trên bản quét, nhận diện chữ viết tay, trích xuất bảng. | **Nặng nề, quá nhiều quảng cáo xâm lấn**, dính watermark bản free, bẫy gia hạn dùng thử, lo ngại quyền riêng tư. | Freemium / ~\$4.99/tháng (~\$49.99/năm) |
| **Genius Scan** | Cực gọn, nhanh, ưu tiên quyền riêng tư (xử lý local), không quảng cáo. | Tự động nhận diện & chụp hàng loạt (batch scan), khử méo phối cảnh. | Khóa các tính năng thiết yếu (OCR tìm kiếm, đồng bộ) ở gói trả phí; **thiếu AI thế hệ mới (LLM/Agent)**. | Freemium / ~\$7.99–\$39.99/năm |
| **vFlat Scan** | Vua quét sách và tài liệu dày nhờ làm phẳng trang cong cực tốt. | AI khử độ cong trang sách 3D, xóa ngón tay giữ sách, TTS đọc sách. | Giới hạn lượt bản miễn phí, thiên về đọc sách hơn workflow giấy tờ/chi tiêu. | Freemium / ~\$4.99–\$9.99/tháng |
| **Apple Notes / Files & Google Drive** | Có sẵn trên máy, miễn phí 100%, không quảng cáo, tốc độ mở tức thì. | Bắt cạnh tài liệu, lọc màu cơ bản, OCR tìm kiếm cơ bản trên hệ thống. | Chỉ dừng ở mức "chụp thành file ảnh/PDF"; không tự đặt tên, không bóc hóa đơn ra Excel, không có True Redaction. | Miễn phí (ăn theo iCloud/Drive) |

> [!IMPORTANT]
> **Khoảng trống hậu Microsoft Lens (2026):** Hàng chục triệu sinh viên, nhân viên văn phòng và freelancer từng dùng Microsoft Lens vì sự **gọn nhẹ + miễn phí + đẩy thẳng vào công việc** đang phải dạt sang Apple Notes/Google Drive (quá sơ sài) hoặc CamScanner/Adobe (quá nặng và phiền phức).

---

## 2. Bức Tranh Đối Thủ Trên Nền Tảng Web

| Phân khúc Web | Đại diện tiêu biểu | Điểm mạnh công nghệ mới | Khoảng trống để cạnh tranh |
| :--- | :--- | :--- | :--- |
| **Web PDF Utilities** | **iLovePDF, Smallpdf** | Trợ lý AI tóm tắt/chat PDF; nén/gộp/chỉnh sửa trực tiếp trên trình duyệt. | Phải upload file nhạy cảm lên server bên thứ ba; trải nghiệm rời rạc kiểu "công cụ lẻ", thiếu tự động hóa sâu cho hóa đơn & PII Việt Nam. |
| **Open-Source & Self-Hosted** | **Stirling-PDF, Paperless-ngx (v3)** | Tự động gắn thẻ, đặt tên, chat với kho lưu trữ qua LLM/Ollama, hỗ trợ MCP. | Đòi hỏi kỹ thuật tự host (Docker/Server), không phù hợp người dùng phổ thông hoặc SME không chuyên IT. |
| **AI Document-to-Data** | **Lido.app, Docsumo, Nanonets** | Dùng VLM bóc tách hóa đơn, sao kê thẳng ra Excel/CSV không cần tạo template. | Giá B2B cao, thiếu trải nghiệm PWA/Mobile gọn nhẹ để chụp & xử lý tức thì tại chỗ. |

---

## 3. Ba Lợi Thế Cạnh Tranh Cốt Tử Của MinoScan (PWA-First → Native)

1. **Zero-Install & Đa nền tảng tức thì (PWA Local-First):** Mở link là dùng ngay trên cả iPhone, Android lẫn máy tính Mac/Windows mà không cần tải app hay đăng ký tài khoản; file xử lý ngay trên thiết bị qua **Rust WebAssembly**, không upload giấy tờ nhạy cảm lên server.
2. **Giao diện gọn ngang Apple Notes, thông minh ngang AI Agent:** Chụp hoặc kéo thả ảnh là tự làm sạch nền giấy, tự nhúng lớp chữ Searchable PDF, tự đặt tên chuẩn `YYYY-MM-DD_Loai_Ten.pdf` và nảy đúng 1–2 nút hành động ngữ cảnh (*Proactive Action Chips*).
3. **True Privacy Redaction & Đặc thù Việt Nam + Quốc tế:**
   - Đốt cháy trực tiếp vùng pixel ảnh **và** cắt bỏ hoàn toàn node chữ ẩn trong cấu trúc PDF cho CCCD 12 số, STK ngân hàng, SĐT, SSN/IBAN trước khi chia sẻ qua Zalo/Email.
   - Xử lý chuẩn hóa đơn GTGT Việt Nam (`1.250.000 đ`, phân biệt MST doanh nghiệp với PII cá nhân) lẫn hóa đơn USD/EUR và gom xuất thẳng ra `.xlsx` / `.csv`.
