import CoreSpotlight
import SwiftUI

@main
struct CodealongApp: App {
    @UIApplicationDelegateAdaptor(AppDelegate.self) private var delegate
    @State private var store = Store.shared
    @Environment(\.scenePhase) private var scenePhase

    var body: some Scene {
        WindowGroup {
            QuickView()
                .modifier(MeasuresHomeStrip())
                .environment(store)
                .onOpenURL { store.open($0) }
                // A session tapped in the phone's own search.
                .onContinueUserActivity(CSSearchableItemActionType) { found in
                    store.openWhenListed = found.userInfo?[CSSearchableItemActivityIdentifier] as? String
                }
        }
        // Connected while the app is open and for a little while after (`Store.leave`): iOS
        // suspends it in the background anyway, and a reconnect is quick, with the last feeds on
        // screen meanwhile.
        .onChange(of: scenePhase) { _, phase in
            switch phase {
            case .active: store.start()
            case .background: store.leave()
            default: break
            }
        }
    }
}
