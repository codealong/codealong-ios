/// The account and the place a new session starts on where there's no picking them (the share sheet,
/// the Watch), as the start bar has them: the last you used, where it can still be used there.
extension StartChoices {
    func account(last: ShareKit.Last) -> StartAccount? {
        let usable = accounts.filter { $0.unavailable == nil }
        return usable.first { $0.name == last.account } ?? usable.first { $0.preferred } ?? usable.first
    }
}

extension StartAccount {
    func place(last: ShareKit.Last) -> StartPlace? {
        places.first { $0.id == last.place } ?? places.first { $0.id == place } ?? places.first
    }
}
