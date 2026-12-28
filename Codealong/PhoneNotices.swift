import Foundation
import os
import UIKit
import UserNotifications

/// Notifications for what asks you something, with the app closed too. Each Mac sends them itself
/// through Apple's push service (the main repo's phonepush.rs), so what's here is the asking: iOS for
/// leave to show them, Apple for this app's token, and the Macs, through the core, to send there.
@MainActor @Observable
final class PhoneNotices {
    /// Whether this build can have any (push.yml).
    static let possible = Bundle.main.object(forInfoDictionaryKey: "CodealongPush") as? Bool ?? false
    private static let key = "notices"

    /// Turned on here, whether iOS lets it or not.
    private(set) var on = UserDefaults.standard.bool(forKey: key)
    /// iOS doesn't let Codealong show any: it's turned on in iOS's Settings.
    private(set) var denied = false
    /// Why Apple gave no token.
    private(set) var problem: String?
    /// What the core asks for each Mac.
    @ObservationIgnored let place = NoticesPlace()
    /// Tells the connected Macs again.
    @ObservationIgnored var changed: () -> Void = {}
    /// Some may be up still in Notification Center.
    @ObservationIgnored private var mayBeUp = true
    /// They're being looked at (`tidy`), and are to be again.
    @ObservationIgnored private var tidying = false
    @ObservationIgnored private var again = false

    /// Turned on or off here.
    func turn(_ on: Bool) async {
        self.on = on
        UserDefaults.standard.set(on, forKey: Self.key)
        await look()
    }

    /// The app came to the front: iOS's own switch may have changed meanwhile, and Apple's token too,
    /// which it's asked for at each launch.
    func cameToFront() {
        mayBeUp = true
        guard Self.possible else { return }
        Task { await look() }
    }

    private func look() async {
        // Never turned on, there's nothing to ask iOS or tell the Macs. Read again: launched in the
        // background before the phone was first unlocked, the app couldn't read it.
        guard let kept = UserDefaults.standard.object(forKey: Self.key) as? Bool else { return }
        on = kept
        let center = UNUserNotificationCenter.current()
        // iOS asks you the first time only: on this phone, for one set up from another's backup.
        if on { _ = try? await center.requestAuthorization(options: [.alert, .sound]) }
        let status = await center.notificationSettings().authorizationStatus
        denied = status == .denied
        guard on, status == .authorized else {
            if !on { UIApplication.shared.unregisterForRemoteNotifications() }
            return say(.nowhere)
        }
        UIApplication.shared.registerForRemoteNotifications()
    }

    /// Apple's token for this app on this phone.
    func took(_ token: Data) {
        problem = nil
        if on { say(.at(token)) }
    }

    func failed(_ error: Error) {
        problem = error.localizedDescription
    }

    private func say(_ now: NoticesPlace.Now) {
        if place.now != now {
            place.now = now
            changed()
        }
    }

    /// What a Mac's push calls a Loud session's stop (the main repo's phonepush.rs).
    static let stopped = "stopped"

    /// One may have come up since they were last looked at.
    func cameUp() { mayBeUp = true }

    /// Takes down the ones that are over, their sessions no longer needing you (the core's
    /// `noticesOver`).
    func tidy(_ core: Core) {
        // Asked meanwhile, it looks once more when it's done, by what the Macs have said since.
        if tidying { again = true }
        guard mayBeUp, !tidying else { return }
        (tidying, again, mayBeUp) = (true, false, false)
        Task {
            let center = UNUserNotificationCenter.current()
            let up = await center.deliveredNotifications().map { note in
                let info = note.request.content.userInfo
                return NoticeUp(id: note.request.identifier, mac: info["mac"] as? String ?? "", link: info["link"] as? String ?? "", stopped: note.request.content.categoryIdentifier == Self.stopped)
            }
            let over = up.isEmpty ? [] : await Task.detached { core.noticesOver(up: up) }.value
            if !over.isEmpty { center.removeDeliveredNotifications(withIdentifiers: over) }
            // The rest go as their sessions are answered.
            if over.count < up.count { mayBeUp = true }
            tidying = false
            if again { tidy(core) }
        }
    }
}

/// Where this phone's Macs are to send, for the core to ask from any thread (`Notices`).
final class NoticesPlace: Notices, Sendable {
    enum Now: Equatable {
        /// Never turned on, or Apple's token isn't here yet.
        case unsaid
        /// Turned off, here or in iOS's Settings.
        case nowhere
        case at(Data)
    }

    private let kept = OSAllocatedUnfairLock(initialState: Now.unsaid)
    var now: Now {
        get { kept.withLock { $0 } }
        set { kept.withLock { $0 = newValue } }
    }

    func at(mac: String) -> NoticesAt? {
        switch now {
        case .unsaid: return nil
        case .nowhere: return NoticesAt(token: Data(), app: "", team: "", sandbox: false, seal: Data())
        case .at(let token):
            // By its short id, which is what a notification names its Mac by.
            guard let seal = NoticeKeys.findOrMake(String(mac.prefix(10))) else { return nil }
            return NoticesAt(token: token, app: Bundle.main.bundleIdentifier ?? "", team: Bundle.main.object(forInfoDictionaryKey: "CodealongTeam") as? String ?? "", sandbox: Self.sandbox, seal: seal)
        }
    }

    /// Whether this build's token is for Apple's sandbox servers: one signed for development, as
    /// Xcode and install-device.sh make it, says so in the provisioning profile inside it. The App
    /// Store takes that out, and its servers are the production ones.
    static let sandbox: Bool = {
        #if targetEnvironment(simulator)
        return true
        #else
        // The profile is a signed envelope around a property list, which is in it as it is.
        guard let file = Bundle.main.url(forResource: "embedded", withExtension: "mobileprovision"), let data = try? Data(contentsOf: file),
              let start = data.range(of: Data("<plist".utf8))?.lowerBound, let end = data.range(of: Data("</plist>".utf8), in: start..<data.endIndex)?.upperBound,
              let profile = try? PropertyListSerialization.propertyList(from: data[start..<end], format: nil) as? [String: Any],
              let entitlements = profile["Entitlements"] as? [String: Any] else { return false }
        return entitlements["aps-environment"] as? String == "development"
        #endif
    }()
}

/// What iOS tells the app itself: its token, and what's done with its notifications.
final class AppDelegate: NSObject, UIApplicationDelegate {
    func application(_ application: UIApplication, didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]? = nil) -> Bool {
        let center = UNUserNotificationCenter.current()
        // Before the launch is over, or a tap that opened the app is lost.
        center.delegate = self
        // What shows in place of the words where iOS hides them on a locked screen.
        // One for each that the main repo's phonepush.rs says (`general`).
        let hidden = ["asks": "A session asks you something.", PhoneNotices.stopped: "A Loud session stopped."]
        center.setNotificationCategories(Set(hidden.map { UNNotificationCategory(identifier: $0, actions: [], intentIdentifiers: [], hiddenPreviewsBodyPlaceholder: $1, options: []) }))
        return true
    }

    func application(_ application: UIApplication, didRegisterForRemoteNotificationsWithDeviceToken token: Data) {
        Store.shared.notices.took(token)
    }

    func application(_ application: UIApplication, didFailToRegisterForRemoteNotificationsWithError error: Error) {
        Store.shared.notices.failed(error)
    }
}

extension AppDelegate: @preconcurrency UNUserNotificationCenterDelegate {
    /// Tapped: the session it's about, or Queue.
    func userNotificationCenter(_ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse, withCompletionHandler done: @escaping () -> Void) {
        let link = (response.notification.request.content.userInfo["link"] as? String).flatMap { URL(string: $0) }
        if let queue = link ?? URL(string: "codealong://queue") { Store.shared.open(queue) }
        done()
    }

    /// While the app is open and connected to the Mac it's from, the app has said so already, with its
    /// sound and in Queue.
    func userNotificationCenter(_ center: UNUserNotificationCenter, willPresent notification: UNNotification, withCompletionHandler show: @escaping (UNNotificationPresentationOptions) -> Void) {
        Store.shared.notices.cameUp()
        let mac = notification.request.content.userInfo["mac"] as? String
        show(Store.shared.devices.contains { $0.short == mac && $0.online } ? [] : [.banner, .list, .sound])
    }
}
