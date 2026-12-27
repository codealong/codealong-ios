// Checks that a Mac's sealed notification opens here: scripts/check-push.sh.
import Foundation

@main
struct CheckPush {
    static func main() {
        let key = Data(0..<32)
        let sealed = "BwcHBwcHBwcHBwcH3XbpxkdeOraGs6LAcsu7gj2d5p+FawTEU8lJWvfny/0eoLZ2J+CTooExDerPJIquYkvVWzU5r3J4nd6MBVWjY4iP9oX02tyrXvv/33D07E+SvHxevfrKdSN0zB8yXrFRPOAoU2TP8LFjy0NVUXI45J8jhmU="
        let notice = PushNotice.open(sealed, with: key)
        check(notice?.title == "Fix the login" && notice?.body == "Shall I land it?" && notice?.link == "codealong://queue" && notice?.project == "Northwind", "what a Mac sealed opens")
        check(PushNotice.open(sealed, with: Data(1..<33)) == nil, "not with another Mac's key")
        check(PushNotice.open(String(sealed.reversed()), with: key) == nil && PushNotice.open("", with: key) == nil, "nor once it's been changed")
        exit(failed ? 1 : 0)
    }

    nonisolated(unsafe) private static var failed = false

    private static func check(_ ok: Bool, _ what: String) {
        print(ok ? "ok   " : "FAIL ", what)
        if !ok { failed = true }
    }
}
