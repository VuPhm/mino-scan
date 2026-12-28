import SwiftUI

@main
struct MinoScanApp: App {
    @StateObject private var vault = VaultViewModel()

    var body: some Scene {
        WindowGroup {
            VaultHomeView()
                .environmentObject(vault)
        }
    }
}
