import MinoCoreKit
import PhotosUI
import SwiftUI

struct VaultHomeView: View {
    @EnvironmentObject private var vault: VaultViewModel
    @State private var showScanner = false
    @State private var selectedPhotoItem: PhotosPickerItem?
    @State private var exportedURL: URL?
    @State private var showExportSheet = false
    @State private var showCameraUnavailableAlert = false

    private let categories: [FfiDocCategory?] = [
        nil, .invoice, .idCard, .receipt, .contract, .note, .document,
    ]

    var body: some View {
        NavigationStack {
            ZStack(alignment: .bottomTrailing) {
                VStack(spacing: 0) {
                    categoryFilterBar
                    documentList
                }

                scanActionMenu
                    .padding(.trailing, 20)
                    .padding(.bottom, 20)
            }
            .navigationTitle("MinoScan")
            .searchable(
                text: $vault.searchQuery,
                placement: .navigationBarDrawer(displayMode: .always),
                prompt: "Tìm trong mọi trang PDF (có/không dấu)..."
            )
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Menu {
                        Button {
                            if let url = vault.exportInvoices(format: .xlsx) {
                                exportedURL = url
                                showExportSheet = true
                            }
                        } label: {
                            Label("Xuất tất cả hóa đơn (.xlsx)", systemImage: "tablecells")
                        }
                        Button {
                            if let url = vault.exportInvoices(format: .csv) {
                                exportedURL = url
                                showExportSheet = true
                            }
                        } label: {
                            Label("Xuất tất cả hóa đơn (.csv)", systemImage: "doc.plaintext")
                        }
                    } label: {
                        Image(systemName: "square.and.arrow.up.on.square")
                    }
                }
            }
            .navigationDestination(item: $vault.activeSession) { session in
                DocumentDetailView(session: session)
            }
            .fullScreenCover(isPresented: $showScanner) {
                DocumentScannerView(
                    onScanCompleted: { images in
                        showScanner = false
                        Task { await vault.processScannedImages(images) }
                    },
                    onCancel: { showScanner = false },
                    onError: { error in
                        showScanner = false
                        vault.errorMessage = error.localizedDescription
                    }
                )
                .ignoresSafeArea()
            }
            .sheet(isPresented: $showExportSheet) {
                if let exportedURL {
                    ShareSheet(items: [exportedURL])
                }
            }
            .onChange(of: selectedPhotoItem) { _, item in
                guard let item else { return }
                Task {
                    if let data = try? await item.loadTransferable(type: Data.self),
                       let image = UIImage(data: data) {
                        await vault.processScannedImages([image])
                    }
                    selectedPhotoItem = nil
                }
            }
            .alert("Thông báo", isPresented: Binding(
                get: { vault.errorMessage != nil },
                set: { if !$0 { vault.errorMessage = nil } }
            )) {
                Button("Đóng", role: .cancel) {}
            } message: {
                Text(vault.errorMessage ?? "")
            }
            .alert("Camera không khả dụng", isPresented: $showCameraUnavailableAlert) {
                Button("Thử mẫu Hóa đơn VAT") {
                    Task { await vault.importDemoSample(.vnVatInvoice) }
                }
                Button("Đóng", role: .cancel) {}
            } message: {
                Text("Thiết bị hiện tại không hỗ trợ VisionKit camera. Bạn có thể chọn ảnh từ thư viện hoặc dùng mẫu demo để kiểm thử luồng OCR + True Redaction.")
            }
            .overlay {
                if vault.isProcessing {
                    ZStack {
                        Color.black.opacity(0.25).ignoresSafeArea()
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
        }
    }

    private var categoryFilterBar: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                ForEach(Array(categories.enumerated()), id: \.offset) { _, cat in
                    let isSelected = vault.selectedCategory == cat
                    Button {
                        vault.selectedCategory = cat
                    } label: {
                        Text(cat?.displayName ?? "Tất cả")
                            .font(.subheadline.weight(isSelected ? .semibold : .regular))
                            .padding(.horizontal, 14)
                            .padding(.vertical, 7)
                            .background(isSelected ? Color.accentColor : Color(.secondarySystemBackground))
                            .foregroundStyle(isSelected ? .white : .primary)
                            .clipShape(Capsule())
                    }
                }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 10)
        }
    }

    private var documentList: some View {
        Group {
            if !vault.searchQuery.trimmingCharacters(in: .whitespaces).isEmpty {
                if vault.searchResults.isEmpty {
                    emptyState(
                        title: "Không tìm thấy kết quả",
                        subtitle: "Thử tìm không dấu hoặc nhập số hóa đơn / số tiền."
                    )
                } else {
                    List(vault.searchResults, id: \.docId) { hit in
                        Button {
                            if let session = vault.session(for: hit.docId) {
                                vault.activeSession = session
                            }
                        } label: {
                            VStack(alignment: .leading, spacing: 4) {
                                HStack {
                                    Image(systemName: hit.category.systemImageName)
                                        .foregroundStyle(.secondary)
                                    Text(hit.title)
                                        .font(.headline)
                                        .lineLimit(1)
                                }
                                Text(hit.snippet)
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                                    .lineLimit(2)
                            }
                            .padding(.vertical, 4)
                        }
                        .tint(.primary)
                    }
                    .listStyle(.plain)
                }
            } else if vault.documents.isEmpty {
                emptyState(
                    title: "Kho tài liệu trống",
                    subtitle: "100% xử lý trên máy · Không quảng cáo · Không watermark.\nBấm Quét để tạo Searchable PDF đầu tiên."
                )
            } else {
                List {
                    ForEach(vault.documents, id: \.id) { doc in
                        Button {
                            if let session = vault.session(for: doc.id) {
                                vault.activeSession = session
                            }
                        } label: {
                            HStack(spacing: 12) {
                                Image(systemName: doc.category.systemImageName)
                                    .font(.title3)
                                    .foregroundStyle(.tint)
                                    .frame(width: 34)

                                VStack(alignment: .leading, spacing: 3) {
                                    Text(doc.title)
                                        .font(.subheadline.weight(.semibold))
                                        .lineLimit(1)
                                    HStack(spacing: 8) {
                                        Text(doc.category.displayName)
                                        if let date = doc.documentDate {
                                            Text("• \(date)")
                                        }
                                        Text("• \(doc.pageCount) trang")
                                    }
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                                }
                                Spacer()
                                Image(systemName: "chevron.right")
                                    .font(.caption.weight(.semibold))
                                    .foregroundStyle(.tertiary)
                            }
                            .padding(.vertical, 4)
                        }
                        .tint(.primary)
                        .swipeActions {
                            Button(role: .destructive) {
                                vault.deleteDocument(id: doc.id)
                            } label: {
                                Label("Xóa", systemImage: "trash")
                            }
                        }
                    }
                }
                .listStyle(.plain)
            }
        }
    }

    private func emptyState(title: String, subtitle: String) -> some View {
        ContentUnavailableView {
            Label(title, systemImage: "doc.viewfinder")
        } description: {
            Text(subtitle)
        } actions: {
            Button("Quét tài liệu mới") {
                triggerScanner()
            }
            .buttonStyle(.borderedProminent)
            Menu("Dùng tài liệu mẫu") {
                ForEach(DemoPreset.allCases) { preset in
                    Button(preset.label) {
                        Task { await vault.importDemoSample(preset) }
                    }
                }
            }
        }
    }

    private var scanActionMenu: some View {
        HStack(spacing: 12) {
            Menu {
                ForEach(DemoPreset.allCases) { preset in
                    Button {
                        Task { await vault.importDemoSample(preset) }
                    } label: {
                        Label(preset.label, systemImage: "doc.badge.plus")
                    }
                }
                Divider()
                PhotosPicker(selection: $selectedPhotoItem, matching: .images) {
                    Label("Chọn ảnh từ Thư viện", systemImage: "photo.on.rectangle")
                }
            } label: {
                Image(systemName: "plus")
                    .font(.title3.weight(.semibold))
                    .frame(width: 48, height: 48)
                    .background(.regularMaterial)
                    .clipShape(Circle())
                    .shadow(radius: 4, y: 2)
            }

            Button {
                triggerScanner()
            } label: {
                Label("Quét", systemImage: "camera.viewfinder")
                    .font(.headline)
                    .padding(.horizontal, 20)
                    .padding(.vertical, 14)
                    .background(Color.accentColor)
                    .foregroundStyle(.white)
                    .clipShape(Capsule())
                    .shadow(color: .black.opacity(0.2), radius: 6, y: 3)
            }
        }
    }

    private func triggerScanner() {
        if DocumentScannerView.isSupported {
            showScanner = true
        } else {
            showCameraUnavailableAlert = true
        }
    }
}
