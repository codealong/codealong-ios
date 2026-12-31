import SwiftUI

/// What Pick a time… in a Snooze menu snoozes: the sheet that asks (`SnoozePicker`) shows for it,
/// and hands `run` the time picked.
struct SnoozePick: Identifiable {
    let id: String
    /// The sheet's title: Snooze for a session, Snooze review for a PR.
    let title: String
    let run: @MainActor (Date) -> Void
}

/// Any day and time to snooze to, as Pick a time… on the Mac asks for one (SnoozeDialog.tsx): it
/// opens on the next morning, the menus' time for tomorrow, and says when it would come back as
/// they do.
struct SnoozePicker: View {
    let pick: SnoozePick
    @Environment(\.dismiss) private var dismiss
    @State private var until = Snooze.For.morning.picked().until

    var body: some View {
        // Each minute again, so a time that passes while it's open says so and can't be sent: one
        // gone by would end the snooze at once, and any it had before.
        TimelineView(.everyMinute) { context in
            NavigationStack {
                Form {
                    Section {
                        DatePicker("Until", selection: $until, in: context.date..., displayedComponents: [.date, .hourAndMinute])
                            .datePickerStyle(.graphical)
                    } footer: {
                        Text(until > context.date ? "Until \(Snooze.words(until, now: context.date))" : "That time has passed.")
                    }
                }
                .navigationTitle(pick.title)
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Cancel") { dismiss() }
                    }
                    ToolbarItem(placement: .confirmationAction) {
                        Button("Snooze") {
                            guard until > .now else { return }
                            pick.run(until)
                            dismiss()
                        }
                        .disabled(until <= context.date)
                    }
                }
            }
        }
    }
}

/// A session's Snooze menu, on its page, its row and its bot's page, for one that can be snoozed
/// (`SessionRow.snoozes`). Auto snooze comes first and apart, as on the Mac (0.38 and later): a time,
/// and what ends it sooner, picked from where it stands. From a Mac before, the time its limit lifts
/// (or until its account has room), or its last reply says the work goes on.
struct SnoozeMenu: View {
    let row: SessionRow
    /// What Auto picks for it now (`Store.autoSnooze`); none where Auto doesn't apply.
    let auto: () -> AutoSnooze?
    /// Snoozes it until then, or with none wakes it.
    let snooze: (Date?, SnoozeWake?) -> Void
    /// Asks for a time.
    let pick: () -> Void

    var body: some View {
        Menu("Snooze", systemImage: "moon.zzz") {
            if let offered = auto() {
                Section {
                    Button {
                        // Picked again as it's pressed, from now, rather than when the menu was drawn.
                        guard let now = auto() else { return }
                        snooze(Date(ms: now.until), now.wake)
                    } label: {
                        Text(Snooze.auto(offered))
                        Text(offered.why)
                    }
                }
            } else if let suggested = row.suggestedSnooze, Date.now.ms < suggested.offeredTill {
                Section {
                    Button(Snooze.suggested(suggested)) { snooze(Date(ms: suggested.until), suggested.why == .room ? .room : nil) }
                }
            }
            ForEach(Snooze.choices()) { c in
                Button(c.label) { snooze(c.until, nil) }
            }
            Button("Pick a time…", systemImage: "calendar", action: pick)
            if row.snoozed {
                Button("Wake now", systemImage: "sun.max") { snooze(nil, nil) }
            }
        }
    }
}
