import UserNotifications

/// iOS hands it each notification a Mac sent before it shows, which says only that a session asks
/// something: this puts in the words the Mac sealed for this phone. Where they don't open (a Mac
/// unlinked since, or a phone not unlocked since it started), the general ones stay.
@objc(NotifyService)
final class NotifyService: UNNotificationServiceExtension {
    override func didReceive(_ request: UNNotificationRequest, withContentHandler show: @escaping (UNNotificationContent) -> Void) {
        let info = request.content.userInfo
        guard let mac = info["mac"] as? String, let sealed = info["sealed"] as? String, let key = NoticeKeys.find(mac), let notice = PushNotice.open(sealed, with: key),
              let content = request.content.mutableCopy() as? UNMutableNotificationContent else { return show(request.content) }
        (content.title, content.body) = (notice.title, notice.body)
        content.userInfo = ["mac": mac, "link": notice.link]
        // A Focus that narrows Queue to some projects silences the others' (`QueueFocus`), which it
        // knows by the Mac and its own name for each (the core's `NoticeProject`).
        content.filterCriteria = notice.project.map { "\(mac) \($0)" }
        show(content)
    }
}
