import SwiftUI
import UIKit

/// Your linked Macs, and linking another with the code it shows.
struct DevicesView: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    @State private var code = ""
    @AppStorage(Sounds.needsYouKey) private var needsYouSound = true
    @AppStorage(Sounds.yourTurnKey) private var yourTurnSound = true
    @AppStorage(LiveStatus.key) private var liveStatus = LiveStatus.shows
    /// A Mac (its short id) whose accounts it opens to, for a check of them (`OPEN=macs:<short>`).
    var opening: String?
    @State private var opened: String?

    var body: some View {
        NavigationStack {
            Form {
                if !store.devices.isEmpty {
                    Section("Macs") {
                        ForEach(store.devices, id: \.key) { device in
                            macRow(device)
                                .swipeActions {
                                    Button("Unlink", role: .destructive) { store.unlink(device) }
                                }
                        }
                    }
                }
                Section {
                    TextField("Link code", text: $code, axis: .vertical)
                        .font(.body.monospaced())
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                    HStack {
                        Button("Paste") { code = UIPasteboard.general.string ?? code }
                        Spacer()
                        if store.linking {
                            ProgressView()
                        } else {
                            Button("Link") {
                                Task {
                                    await store.link(code)
                                    if store.linkError == nil { code = "" }
                                }
                            }
                            .disabled(code.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                        }
                    }
                    .buttonStyle(.borderless)
                    if let error = store.linkError {
                        Text(error).foregroundStyle(.red).font(.footnote)
                    }
                } header: {
                    Text("Link a Mac")
                } footer: {
                    Text("On the Mac, make a link code in Codealong's Settings › Devices, or run `codealong devices code`. It works once, for ten minutes.")
                }
                if PhoneNotices.possible { NoticesSection() }
                Section {
                    Toggle("A session needs you", isOn: $needsYouSound)
                    Toggle("A session’s turn ended", isOn: $yourTurnSound)
                } header: {
                    Text("Sounds")
                } footer: {
                    Text("While Codealong is open, a short sound when a session on one of your Macs starts to wait on you: a pop when it needs you, a lighter tink when its turn ends. None with the phone silenced.")
                }
                // Turned on, it plays, so you know what you'll hear.
                .onChange(of: needsYouSound) { _, on in if on { Sounds.play(.needsYou) } }
                .onChange(of: yourTurnSound) { _, on in if on { Sounds.play(.yourTurn) } }
                Section {
                    Picker("Show", selection: $liveStatus) {
                        Text("When a session needs me").tag(LiveStatus.Shows.needed)
                        Text("Always").tag(LiveStatus.Shows.always)
                        Text("Never").tag(LiveStatus.Shows.never)
                    }
                } header: {
                    Text("On the lock screen")
                } footer: {
                    Text("Your sessions at a glance on the lock screen and in the Dynamic Island: how many need you, whose turn is yours and how many are working. A Loud session keeps it there too, while it works or waits on you. iOS lets it come up only while Codealong is open.")
                }
                .onChange(of: liveStatus) { store.showStatus() }
                if let problem = store.problem {
                    Section { Text(problem).foregroundStyle(.red) }
                }
            }
            .navigationTitle("Macs")
            .navigationBarTitleDisplayMode(.inline)
            .navigationDestination(item: $opened) { short in
                if let device = store.devices.first(where: { $0.short == short }) {
                    MacAccountsView(device: device)
                }
            }
            .task { opened = opening }
            .toolbar {
                ToolbarItem(placement: .topBarLeading) {
                    ImproveButton()
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                }
            }
        }
    }
}

/// Turns on notifications, and says what keeps any from coming.
private struct NoticesSection: View {
    @Environment(Store.self) private var store
    @Environment(\.openURL) private var openURL

    var body: some View {
        let notices = store.notices
        Section {
            Toggle("A session asks you something", isOn: Binding { notices.on } set: { on in Task { await notices.turn(on) } })
            if notices.on {
                if notices.denied {
                    VStack(alignment: .leading, spacing: 6) {
                        Text("iOS doesn’t let Codealong show notifications.")
                        Button("Open Settings") {
                            if let url = URL(string: UIApplication.openNotificationSettingsURLString) { openURL(url) }
                        }
                    }
                } else if let problem = notices.problem {
                    Text("Apple gave this phone no way to be told: \(problem)").foregroundStyle(.secondary)
                } else {
                    ForEach(missing, id: \.key) { mac in
                        VStack(alignment: .leading, spacing: 3) {
                            Text("None from \(mac.name)")
                            Text(LocalizedStringKey(mac.noticesMissing ?? "")).font(.caption).foregroundStyle(.secondary)
                        }
                    }
                }
            }
        } header: {
            Text("Notifications")
        } footer: {
            Text("With Codealong closed too, and each time a Loud session stops. Each Mac sends its own, once it has your Apple push key (`codealong config apns`), sealed so that only this phone can read what it says.")
        }
    }

    private var missing: [DeviceRow] { store.devices.filter { $0.noticesMissing != nil } }
}

extension DevicesView {
    /// A Mac, with its accounts, and signing one in there, a tap away where its feed lists some.
    @ViewBuilder
    func macRow(_ device: DeviceRow) -> some View {
        if device.accounts.isEmpty {
            DeviceRowView(device: device)
        } else {
            NavigationLink {
                MacAccountsView(device: device)
            } label: {
                DeviceRowView(device: device)
            }
        }
    }
}

private struct DeviceRowView: View {
    let device: DeviceRow

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack {
                Circle()
                    .fill(device.online ? Color.green : Color.secondary.opacity(0.5))
                    .frame(width: 8, height: 8)
                Text(device.name).font(.body.weight(.medium))
                Spacer()
                Text("\(device.sessions)")
                    .foregroundStyle(.secondary)
                    .monospacedDigit()
            }
            Text(status)
                .font(.caption)
                .foregroundStyle(.secondary)
        }
    }

    private var status: String {
        var parts: [String] = []
        if device.online {
            parts.append(device.loading ? "Connected, still loading" : "Connected")
        } else if let seen = device.lastSeen {
            parts.append("Last seen \(Clock.ago(seen, now: .now)) ago")
        } else {
            parts.append("Not connected")
        }
        parts.append(device.remoteControl ? "remote control on" : "remote control off")
        // How busy it is, as its card in the Mac's Settings › Devices says it, and its disk once
        // it's filling, which its Mac's load card says apart.
        if let load = device.load {
            parts.append(load.word.lowercased())
            if let disk = load.disk { parts.append(disk.lowercased()) }
        }
        if !device.linkedBack { parts.append("it forgot this phone") }
        // Accounts that want signing in there, which its accounts' page signs in.
        let out = device.accounts.filter(\.signedOut).count
        if out > 0 { parts.append(out == 1 ? "1 account not signed in" : "\(out) accounts not signed in") }
        return parts.joined(separator: " · ")
    }
}
