import Foundation

/// The times a snooze can run to, as the Mac's menus offer them (snooze.ts `snoozeChoices`): a few
/// from now, 5 PM while it's an hour off or more, the next morning at nine (still this morning
/// before five), and the Monday morning after it; Pick a time… asks for any other
/// (`SnoozePicker`). A snoozed session stays off Needs you and Your turn on every device until
/// then, and comes back as Your turn.
enum Snooze {
    struct Choice: Identifiable {
        let label: String
        let until: Date
        var id: String { label }
    }

    static func choices(now: Date = .now) -> [Choice] {
        For.allCases.compactMap { $0.choice(now: now) }
    }

    /// Which of the times offered a snooze runs to, kept as which it is rather than when, so a
    /// pick made now is worked out when it's used. In the order the menus offer them.
    enum For: CaseIterable, Hashable {
        case quarter, half, hour, hours, evening, morning, week

        /// The ones picked most, which the caret's menu has in sight, the rest a tap further
        /// (`GoOnCaret`).
        static let common: Set<For> = [.hour, .hours, .morning]

        /// It as the menus offer it now, or nil while they don't: 5 PM, from an hour before it
        /// until the morning.
        func choice(now: Date = .now) -> Choice? {
            switch self {
            case .quarter: return Choice(label: "For 15 minutes", until: now.addingTimeInterval(15 * 60))
            case .half: return Choice(label: "For 30 minutes", until: now.addingTimeInterval(30 * 60))
            case .hour: return Choice(label: "For 1 hour", until: now.addingTimeInterval(3600))
            case .hours: return Choice(label: "For 3 hours", until: now.addingTimeInterval(3 * 3600))
            case .evening: return Snooze.evening(now: now).map { Choice(label: "Until \(words($0, now: now))", until: $0) }
            case .morning: return Snooze.morningChoice(now: now)
            case .week:
                let week = Snooze.week(now: now)
                return Choice(label: "Until \(words(week, now: now))", until: week)
            }
        }

        /// It as a pick made earlier runs now: 5 PM, picked while it was offered, runs to the next
        /// morning once it isn't.
        func picked(now: Date = .now) -> Choice {
            choice(now: now) ?? Snooze.morningChoice(now: now)
        }

        /// It in a word or two, for a button too narrow for its label: "1 hour", "Tomorrow", or
        /// "Morning" in the small hours, when the morning it runs to is still today's.
        func short(now: Date = .now) -> String {
            let choice = picked(now: now)
            if self == .morning { return Calendar.current.isDate(choice.until, inSameDayAs: now) ? "Morning" : "Tomorrow" }
            return choice.label.replacing(#/^(For|Until) /#, with: "")
        }
    }

    private static func morningChoice(now: Date) -> Choice {
        let morning = morning(now: now)
        return Choice(label: "Until \(words(morning, now: now))", until: morning)
    }

    /// Five in the afternoon today, from the morning until it's less than an hour off: before
    /// five in the morning, the next morning comes first.
    private static func evening(now: Date) -> Date? {
        let calendar = Calendar.current
        guard calendar.component(.hour, from: now) >= 5, let evening = calendar.date(bySettingHour: 17, minute: 0, second: 0, of: now), evening.timeIntervalSince(now) >= 3600 else { return nil }
        return evening
    }

    /// Nine the next morning, or this morning's in the small hours.
    private static func morning(now: Date) -> Date {
        let calendar = Calendar.current
        let today = calendar.startOfDay(for: now)
        let day = calendar.component(.hour, from: now) < 5 ? today : calendar.date(byAdding: .day, value: 1, to: today) ?? today
        return calendar.date(bySettingHour: 9, minute: 0, second: 0, of: day) ?? now.addingTimeInterval(12 * 3600)
    }

    /// Nine on the Monday after the next morning: a week on when that morning is a Monday's, so
    /// the two are never the same time.
    private static func week(now: Date) -> Date {
        let calendar = Calendar.current
        let morning = morning(now: now)
        // Weekdays count from Sunday, 1, so Monday is 2.
        let ahead = (2 - calendar.component(.weekday, from: morning) + 7) % 7
        let day = calendar.date(byAdding: .day, value: ahead == 0 ? 7 : ahead, to: calendar.startOfDay(for: morning)) ?? morning
        return calendar.date(bySettingHour: 9, minute: 0, second: 0, of: day) ?? morning.addingTimeInterval(7 * 86400)
    }

    /// The snooze a session's Snooze menu offers first, apart from the rest (snooze.ts
    /// `timesMenu`, the core's `SuggestedSnooze`): "Until 10 PM, when its limit lifts", or "Until
    /// it has room".
    static func suggested(_ s: SuggestedSnooze, now: Date = .now) -> String {
        timed(s.label, until: s.until, now: now)
    }

    /// The core's words for a snooze with its time, `{at:<ms>}`, said as a clock says it (`words`):
    /// only that, the first, which the core writes ahead of anything a reader's title brings, so
    /// the title stays as it's written.
    static func timed(_ text: String, until: Int64, now: Date = .now) -> String {
        guard let token = text.range(of: "{at:\(until)}") else { return text }
        return text.replacingCharacters(in: token, with: words(Date(ms: until), now: now))
    }

    /// When a snooze ends, as its outcome says it (the core's `snooze_ends`, snooze.ts
    /// `snoozedWords`): its time, or what ends it sooner where something does, "it has room",
    /// "CI finishes", its time "or PR activity".
    static func ends(_ until: Date, wake: SnoozeWake?, now: Date = .now) -> String {
        timed(snoozeEnds(until: until.ms, wake: wake), until: until.ms, now: now)
    }

    /// Now, and the times of day the menus' snoozes run to, for the core to pick from (its
    /// `SnoozeClock`): the same evening, morning and Monday the menus offer.
    static func clock(now: Date = .now) -> SnoozeClock {
        SnoozeClock(now: now.ms, hour: UInt32(Calendar.current.component(.hour, from: now)), evening: evening(now: now)?.ms, morning: morning(now: now).ms, week: week(now: now).ms)
    }

    /// Auto snooze's line in a Snooze menu, its time said as a clock says it.
    static func auto(_ a: AutoSnooze, now: Date = .now) -> String {
        timed(a.label, until: a.until, now: now)
    }

    /// A choice as a phrase to go after a verb: "for 1 hour", "until tomorrow 9 AM".
    static func phrase(_ choice: Choice) -> String {
        choice.label.prefix(1).lowercased() + choice.label.dropFirst()
    }

    /// When a snooze ends, as a clock says it (snooze.ts `untilWords`): `3:40 PM` today,
    /// `tomorrow 9 AM`, `Fri 9 AM` within the week, `Oct 3, 9 AM` beyond.
    static func words(_ at: Date, now: Date = .now) -> String {
        let calendar = Calendar.current
        let days = calendar.dateComponents([.day], from: calendar.startOfDay(for: now), to: calendar.startOfDay(for: at)).day ?? 0
        // A plain space before AM or PM, as the Mac writes it, not the narrow one iOS puts there.
        let clock = at.formatted(.dateTime.hour().minute()).replacingOccurrences(of: ":00", with: "").replacingOccurrences(of: "\u{202F}", with: " ")
        if days <= 0 { return clock }
        if days == 1 { return "tomorrow \(clock)" }
        if days < 7 { return "\(at.formatted(.dateTime.weekday(.abbreviated))) \(clock)" }
        return "\(at.formatted(.dateTime.month(.abbreviated).day())), \(clock)"
    }
}
