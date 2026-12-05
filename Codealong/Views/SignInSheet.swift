import SwiftUI
import UIKit

/// One of your Macs' accounts, and how each stands there (the core's `MacAccount`), as the Mac's
/// Settings › Accounts says it of another Mac (AccountDevices.tsx): Sign in… beside one that wants
/// signing in, which that Mac does with you at the provider's page here.
struct MacAccountsView: View {
    let device: DeviceRow
    @State private var signing: MacAccount?

    var body: some View {
        Form {
            Section {
                ForEach(device.accounts, id: \.name) { account in
                    HStack(alignment: .firstTextBaseline) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(account.name)
                            Text(account.kind)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                            if let says = account.says {
                                Text(says)
                                    .font(.caption)
                                    .foregroundStyle(account.signedOut ? .red : .secondary)
                            }
                        }
                        Spacer()
                        if account.signsIn {
                            Button("Sign in…") { signing = account }
                                .buttonStyle(.borderless)
                                .disabled(device.signInBlocked != nil)
                        }
                    }
                }
            } header: {
                Text("Accounts")
            } footer: {
                // Why Sign in… can't be used now, where one is offered.
                if let blocked = device.signInBlocked, device.accounts.contains(where: \.signsIn) {
                    Text(blocked)
                } else {
                    Text("Each Mac signs in to its accounts for itself. One that wants signing in can be, from here: \(device.name) runs its sign-in, and you sign in on the provider’s page.")
                }
            }
        }
        .navigationTitle(device.name)
        .navigationBarTitleDisplayMode(.inline)
        .sheet(item: $signing) { account in
            SignInSheet(device: device, account: account)
        }
    }
}

extension MacAccount: Identifiable {
    public var id: String { name }
}

/// Signing one of a Mac's accounts in from here (the Mac's SignInElsewhere.tsx): the Mac runs the
/// account's own sign-in out of sight, and this shows what it gave for a browser anywhere: the
/// provider's page, which opens in the browser here, and a code to enter there or a box for the
/// one the page gives, which goes back to the Mac. The sign-in is made and kept there; nothing of
/// it is kept here. It asks how the sign-in stands every couple of seconds while it waits, and
/// stops one closed before it's done.
struct SignInSheet: View {
    let device: DeviceRow
    let account: MacAccount
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL
    @State private var run: SignInRun?
    @State private var error: String?
    /// Why the code handed back didn't reach the Mac: said under its box, which stays, so it can
    /// go again once the phone's back in touch, in the same sign-in.
    @State private var sendError: String?
    /// Why the last ask how it stands didn't reach the Mac, while it keeps asking: the phone is out
    /// of touch for a while after the browser had you away (`Store.leave`).
    @State private var outOfTouch: String?
    @State private var code = ""
    @State private var busy = false
    /// Counts the starts, so Try again starts afresh.
    @State private var tries = 0

    /// How often a sign-in that's waiting is asked how it stands.
    private static let every: Duration = .seconds(2)

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    steps
                    if let outOfTouch, error == nil {
                        Label(outOfTouch, systemImage: "wifi.exclamationmark")
                            .font(.caption)
                            .foregroundStyle(.orange)
                    }
                } footer: {
                    Text("\(device.name) runs \(account.harness)’s own sign-in. You sign in on the provider’s page in your browser here, and the sign-in is made and kept on \(device.name).")
                }
            }
            .navigationTitle("Sign in \(account.name)")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    if run?.step != .done {
                        Button(ended ? "Close" : "Cancel") { dismiss() }
                    }
                }
                ToolbarItem(placement: .confirmationAction) {
                    if run?.step == .done {
                        Button("Done") { dismiss() }
                    } else if ended {
                        Button("Try again") { tries += 1 }
                    } else if pasting {
                        Button("Sign in") { Task { await send() } }
                            .disabled(busy || code.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    }
                }
            }
        }
        .task(id: tries) { await follow() }
        // One closed before it's done is stopped there, rather than left waiting for a code.
        .onDisappear {
            if let run, run.step != .done, run.step != .failed {
                store.signInCancel(device: device.key, id: run.id)
            }
        }
    }

    private var pasting: Bool { run?.step == .waiting && run?.paste == true }
    private var ended: Bool { error != nil || run?.step == .failed }

    @ViewBuilder
    private var steps: some View {
        if let error {
            Text(error).foregroundStyle(.red)
        } else if let run {
            switch run.step {
            case .starting:
                waiting("Waiting for \(device.name) to give its sign-in page…")
            case .signingIn:
                waiting("Signing in on \(device.name)…")
            case .done:
                Label("\(account.name) is signed in on \(device.name).", systemImage: "checkmark.circle.fill")
                    .foregroundStyle(.green)
            case .failed:
                Text(run.said ?? "The sign-in ended before it was done.").foregroundStyle(.red)
            case .waiting:
                page(run)
            }
        } else {
            waiting("Waiting for \(device.name) to give its sign-in page…")
        }
    }

    private func waiting(_ words: String) -> some View {
        HStack(spacing: 10) {
            ProgressView()
            Text(words).foregroundStyle(.secondary)
        }
    }

    /// The page to sign in on, and the code to enter there or the box for the one it gives.
    @ViewBuilder
    private func page(_ run: SignInRun) -> some View {
        if let url = URL(string: run.url) {
            Button("Open the sign-in page", systemImage: "safari") { openURL(url) }
        }
        Text(run.url)
            .font(.caption)
            .foregroundStyle(.secondary)
            .lineLimit(2)
            .truncationMode(.middle)
            .textSelection(.enabled)
        if let given = run.code {
            VStack(alignment: .leading, spacing: 6) {
                Text("Enter this code there:")
                HStack {
                    Text(given)
                        .font(.title3.monospaced().weight(.semibold))
                        .textSelection(.enabled)
                    Spacer()
                    Button("Copy", systemImage: "doc.on.doc") { UIPasteboard.general.string = given }
                        .labelStyle(.iconOnly)
                        .buttonStyle(.borderless)
                }
                Text("\(device.name) signs in by itself once you have.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }
        if run.paste {
            VStack(alignment: .leading, spacing: 6) {
                TextField("Paste the code the page gives you", text: $code)
                    .font(.body.monospaced())
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .submitLabel(.go)
                    .onSubmit { Task { await send() } }
                if let said = sendError ?? run.said {
                    Text(said).font(.caption).foregroundStyle(.red)
                }
            }
        }
    }

    /// Starts the sign-in, then asks how it stands while it waits on you or its harness.
    private func follow() async {
        // Try again starts afresh: one still going on the Mac is stopped first.
        if let old = run, old.step != .done, old.step != .failed {
            store.signInCancel(device: device.key, id: old.id)
        }
        run = nil
        error = nil
        sendError = nil
        outOfTouch = nil
        code = ""
        do {
            let started = try await store.signIn(device: device.key, account: account.name)
            // Closed while the Mac was starting it, it's stopped there, as one closed after is.
            if Task.isCancelled {
                store.signInCancel(device: device.key, id: started.id)
                return
            }
            run = started
        } catch {
            if !Task.isCancelled { self.error = words(error) }
            return
        }
        // Asking can fail for a while after the browser had you away, until the phone's connection
        // to the Mac is back (`Store.leave`): it keeps asking, in the same sign-in, and says so,
        // until the Mac answers or you cancel.
        while !Task.isCancelled {
            try? await Task.sleep(for: Self.every)
            guard let id = run?.id, let step = run?.step, step != .done, step != .failed, !Task.isCancelled else { return }
            do {
                let now = try await store.signInState(device: device.key, id: id)
                outOfTouch = nil
                // A code handed back meanwhile has its own answer.
                if !busy {
                    // What the Mac says now is newer than a code's failure to reach it.
                    if now.said != run?.said { sendError = nil }
                    run = now
                }
            } catch {
                if !Task.isCancelled { outOfTouch = words(error) }
            }
        }
    }

    private func send() async {
        guard let id = run?.id, !code.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty, !busy else { return }
        busy = true
        sendError = nil
        defer { busy = false }
        do {
            run = try await store.signInCode(device: device.key, id: id, code: code)
        } catch {
            sendError = words(error)
        }
    }
}
