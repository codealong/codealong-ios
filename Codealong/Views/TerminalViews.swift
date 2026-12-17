import SwiftUI
import UIKit

/// A session's terminals of Codealong's own on its Mac, as this phone watches them (the core's
/// terminals.rs): the card over the box and the Terminal sheet share one, so the sheet closing
/// doesn't stop the card's terminal. Its Mac sends a watched terminal's screen as what changed,
/// which the core keeps; this reads it again whenever the core says a frame came, and says it
/// still watches every few seconds, as its Mac stops after `WATCH_FOR` (20 seconds) without.
@MainActor @Observable
final class TerminalFeed {
    private(set) var conversation: Conversation?
    private(set) var tabs: [TerminalTab] = []
    /// Whole screens, for the sheet, and the last rows of each, for the card, by terminal.
    private(set) var screens: [String: TerminalScreen] = [:]
    private(set) var tails: [String: TerminalScreen] = [:]
    /// Why its terminals couldn't be read or watched, in its Mac's or the core's words: an older
    /// Mac's says to update it.
    private(set) var unread: String?
    /// Why what was typed, pasted or asked for didn't go.
    var told: String?
    /// A paste its Mac held back, as its shell would run its lines as they're pasted, for the
    /// sheet to ask about: into the terminal it was for, whichever shows by then.
    var heldPaste: HeldPaste?

    /// How many views watch each terminal, whole or its last rows.
    private var wholes: [String: Int] = [:]
    private var tailsWanted: [String: Int] = [:]
    private var revs: [String: UInt64] = [:]
    private var saidAt: [String: Date] = [:]
    private var loop: Task<Void, Never>?
    private var typed: [(id: String, what: Typed, era: Int)] = []
    private var typing = false
    /// The card and the sheet read the tabs each on their own: a read takes effect only when no
    /// read that started after it has, nor a shell opened since it started.
    private var readsStarted = 0
    private var readTaken = 0
    /// Goes up as the sheet closes: a paste its Mac holds back after that isn't asked about in
    /// a later sheet.
    private(set) var pasteEra = 0

    /// What goes to a terminal, in the order it was typed: a paste waits for the keys before it,
    /// and the keys after it wait for it, as its Mac takes each request as it comes.
    private enum Typed {
        case presses([TerminalPress])
        case paste(String, force: Bool)
    }

    /// How often a watch is said again, well inside its Mac's 20 seconds.
    private static let sayAgain: TimeInterval = 8

    func use(_ conversation: Conversation?) {
        guard self.conversation !== conversation else { return }
        for id in Set(wholes.keys).union(tailsWanted.keys) { letGo(id) }
        (wholes, tailsWanted, screens, tails, tabs, unread) = ([:], [:], [:], [:], [], nil)
        loop?.cancel()
        loop = nil
        self.conversation = conversation
    }

    /// Its Mac answers about its terminals, as far as its connection says.
    var known: Bool { conversation?.knowsTerminals() ?? false }

    func readTabs() async {
        guard let conv = conversation else { return }
        readsStarted += 1
        let mine = readsStarted
        do {
            let read = try await Task.detached { try conv.terminals() }.value
            guard mine > readTaken else { return }
            (tabs, unread, readTaken) = (read, nil, mine)
        } catch {
            guard mine > readTaken else { return }
            unread = words(error)
        }
    }

    /// The sheet closed: what it was asking about goes with it.
    func sheetClosed() {
        pasteEra += 1
        (heldPaste, told) = (nil, nil)
    }

    func watch(_ id: String, tail: Bool) {
        if wholes[id] == nil && tailsWanted[id] == nil { conversation?.terminalHold(id: id) }
        if tail { tailsWanted[id, default: 0] += 1 } else { wholes[id, default: 0] += 1 }
        // Read for the view that came, even with no frame since.
        revs[id] = nil
        guard loop == nil else { return }
        loop = Task { [weak self] in
            while !Task.isCancelled {
                guard let self else { return }
                self.tick()
                try? await Task.sleep(for: .milliseconds(50))
            }
        }
    }

    /// Watches terminal `id` until the task it's called from is cancelled: as long as a view
    /// shows it, and no longer once it shows another.
    func watching(_ id: String, tail: Bool) async {
        watch(id, tail: tail)
        while !Task.isCancelled { try? await Task.sleep(for: .seconds(3600)) }
        unwatch(id, tail: tail)
    }

    func unwatch(_ id: String, tail: Bool) {
        if tail {
            tailsWanted[id, default: 1] -= 1
            if tailsWanted[id] ?? 0 <= 0 { (tailsWanted[id], tails[id]) = (nil, nil) }
        } else {
            wholes[id, default: 1] -= 1
            if wholes[id] ?? 0 <= 0 { (wholes[id], screens[id]) = (nil, nil) }
        }
        if wholes[id] == nil && tailsWanted[id] == nil { letGo(id) }
        if wholes.isEmpty && tailsWanted.isEmpty {
            loop?.cancel()
            loop = nil
        }
    }

    /// Nothing here shows it: its Mac stops sending it once no other view on this phone does.
    private func letGo(_ id: String) {
        (saidAt[id], revs[id]) = (nil, nil)
        guard let conv = conversation else { return }
        Task.detached { conv.terminalRelease(id: id) }
    }

    private func tick() {
        guard let conv = conversation else { return }
        for id in Set(wholes.keys).union(tailsWanted.keys) {
            if saidAt[id].map({ Date.now.timeIntervalSince($0) >= Self.sayAgain }) ?? true {
                saidAt[id] = .now
                Task { [weak self] in
                    do {
                        try await Task.detached { try conv.terminalWatch(id: id, on: true) }.value
                        self?.unread = nil
                    } catch {
                        self?.unread = words(error)
                        // Tried again sooner than a watch that went, as its Mac may be back soon.
                        self?.saidAt[id] = Date.now.addingTimeInterval(3 - Self.sayAgain)
                    }
                }
            }
            let rev = conv.terminalRev(id: id)
            guard rev != revs[id] else { continue }
            revs[id] = rev
            if wholes[id] != nil { screens[id] = conv.terminalScreen(id: id) }
            if tailsWanted[id] != nil { tails[id] = conv.terminalTail(id: id) }
        }
    }

    /// Types into terminal `id`, after what was typed before it, as few requests as it takes.
    func type(_ id: String, _ presses: [TerminalPress]) {
        send(id, .presses(presses))
    }

    /// Pastes into terminal `id`, after what was typed before it. One its Mac holds back, as its
    /// shell would run its lines as they're pasted, is `heldPaste` until asked about, which
    /// `force` pastes anyway; what was typed after it is dropped, so a Return doesn't go first.
    func paste(_ id: String, _ text: String, force: Bool) {
        send(id, .paste(text, force: force))
    }

    private func send(_ id: String, _ what: Typed) {
        guard let conv = conversation else { return }
        typed.append((id, what, pasteEra))
        guard !typing else { return }
        typing = true
        Task {
            while !typed.isEmpty {
                let first = typed.removeFirst()
                do {
                    switch first.what {
                    case .presses(var presses):
                        // Keys typed in another sheet go on their own, so a failure drops only its own.
                        while let next = typed.first, next.id == first.id, next.era == first.era, case .presses(let more) = next.what {
                            presses += more
                            typed.removeFirst()
                        }
                        let batch = presses
                        try await Task.detached { try conv.terminalPress(id: first.id, presses: batch) }.value
                    case .paste(let text, let force):
                        let pasted = try await Task.detached { try conv.terminalPaste(id: first.id, text: text, force: force) }.value
                        if !pasted {
                            if first.era == pasteEra { heldPaste = HeldPaste(terminal: first.id, text: text) }
                            // What came after it while the same sheet showed waits on the answer;
                            // what's typed in a later one is its own.
                            typed.removeAll { $0.id == first.id && $0.era == first.era }
                        }
                    }
                    told = nil
                } catch {
                    // What was typed for that terminal goes, not what was for another or later.
                    told = words(error)
                    typed.removeAll { $0.id == first.id && $0.era == first.era }
                }
            }
            typing = false
        }
    }

    func wheel(_ id: String, rows: Double) {
        guard let conv = conversation else { return }
        Task.detached { try? conv.terminalWheel(id: id, rows: rows) }
    }

    func toBottom(_ id: String) {
        guard let conv = conversation else { return }
        Task.detached { try? conv.terminalToBottom(id: id) }
    }

    /// A new shell under the session, `cols` by `rows`.
    func open(cols: UInt16, rows: UInt16) async -> TerminalTab? {
        guard let conv = conversation else { return nil }
        do {
            let tab = try await Task.detached { try conv.terminalOpen(cols: cols, rows: rows) }.value
            // Reads that started before it may not list it.
            readTaken = readsStarted
            if !tabs.contains(where: { $0.id == tab.id }) { tabs.append(tab) }
            return tab
        } catch {
            told = words(error)
            return nil
        }
    }

    func resize(_ id: String, cols: UInt16, rows: UInt16) async {
        guard let conv = conversation else { return }
        do {
            try await Task.detached { try conv.terminalResize(id: id, cols: cols, rows: rows) }.value
        } catch {
            told = words(error)
        }
    }

    /// Closes terminal `id` on its Mac, hanging up on what runs in it, as the × on its tab in the
    /// Mac's drawer does: not one the session runs in, whose end is Mark as done's. Its tab goes
    /// here at once; a Mac that didn't close it says why.
    /// Says whether it closed.
    func close(_ id: String) async -> Bool {
        guard let conv = conversation else { return false }
        do {
            try await Task.detached { try conv.terminalClose(id: id) }.value
            // Reads that started before may still list it.
            readTaken = readsStarted
            tabs.removeAll { $0.id == id }
            return true
        } catch {
            told = words(error)
            return false
        }
    }
}

/// A terminal's columns and rows.
struct TerminalSize: Equatable {
    let cols: UInt16
    let rows: UInt16
}

/// A paste its Mac held back, and the terminal it was for.
struct HeldPaste: Identifiable {
    let id = UUID()
    let terminal: String
    let text: String
}

extension TerminalPress {
    static func key(_ key: TerminalKey, ctrl: Bool = false) -> TerminalPress {
        TerminalPress(key: key, text: "", ctrl: ctrl, alt: false, shift: false)
    }

    static func text(_ text: String, ctrl: Bool = false) -> TerminalPress {
        TerminalPress(key: nil, text: text, ctrl: ctrl, alt: false, shift: false)
    }
}

/// The size of a cell of a terminal drawn at a font size.
struct TerminalCell {
    let size: CGFloat
    let width: CGFloat
    let height: CGFloat

    init(size: CGFloat) {
        let font = UIFont.monospacedSystemFont(ofSize: size, weight: .regular)
        self.size = size
        width = ("M" as NSString).size(withAttributes: [.font: font]).width
        height = ceil(font.lineHeight)
    }

    /// How many cells fit in `area`.
    func cells(in area: CGSize) -> (cols: UInt16, rows: UInt16) {
        (UInt16(clamping: max(20, Int(area.width / width))), UInt16(clamping: max(5, Int(area.height / height))))
    }
}

extension Color {
    /// A terminal's color, as 0xRRGGBB.
    init(rgb: UInt32) {
        self.init(red: Double((rgb >> 16) & 0xff) / 255, green: Double((rgb >> 8) & 0xff) / 255, blue: Double(rgb & 0xff) / 255)
    }
}

/// A terminal's screen as its Mac draws it: each span of cells in its colors, and the cursor.
struct TerminalCanvas: View {
    let screen: TerminalScreen
    let cell: TerminalCell

    var body: some View {
        Canvas { ctx, size in
            ctx.fill(Path(CGRect(origin: .zero, size: size)), with: .color(Color(rgb: screen.bg)))
            for (y, row) in screen.lines.enumerated() {
                for span in row.spans {
                    if let bg = span.bg { ctx.fill(Path(rect(span.x, y, span.width)), with: .color(Color(rgb: bg))) }
                }
            }
            for (y, row) in screen.lines.enumerated() {
                for span in row.spans where !span.text.allSatisfy(\.isWhitespace) {
                    var text = Text(span.text).font(.system(size: cell.size, weight: span.bold ? .bold : .regular, design: .monospaced))
                    if span.italic { text = text.italic() }
                    if span.underline { text = text.underline() }
                    if span.strike { text = text.strikethrough() }
                    ctx.opacity = span.faint ? 0.6 : 1
                    ctx.draw(text.foregroundColor(Color(rgb: span.fg ?? screen.fg)), at: CGPoint(x: CGFloat(span.x) * cell.width, y: CGFloat(y) * cell.height), anchor: .topLeading)
                }
            }
            ctx.opacity = 1
            if let c = screen.cursor {
                let at = rect(c.x, Int(c.y), 1)
                let color = Color(rgb: c.color ?? screen.fg)
                switch c.shape {
                case .block: ctx.fill(Path(at), with: .color(color.opacity(0.5)))
                case .bar: ctx.fill(Path(CGRect(x: at.minX, y: at.minY, width: 2, height: at.height)), with: .color(color))
                case .underline: ctx.fill(Path(CGRect(x: at.minX, y: at.maxY - 2, width: at.width, height: 2)), with: .color(color))
                case .hollow: ctx.stroke(Path(at.insetBy(dx: 0.5, dy: 0.5)), with: .color(color), lineWidth: 1)
                }
            }
        }
        .frame(width: CGFloat(screen.cols) * cell.width, height: CGFloat(screen.lines.count) * cell.height)
        .accessibilityElement()
        .accessibilityLabel(screen.lines.map { $0.spans.map(\.text).joined() }.joined(separator: "\n"))
    }

    private func rect(_ x: UInt16, _ y: Int, _ width: UInt16) -> CGRect {
        CGRect(x: CGFloat(x) * cell.width, y: CGFloat(y) * cell.height, width: CGFloat(width) * cell.width, height: cell.height)
    }
}

/// The keys the card offers for what a waiting command asks: a pager's `:` wants q or Space, a
/// question y or n, rather than a line and Return.
private let cardKeys: [(label: String, press: TerminalPress)] = [
    ("Return", .key(.enter)), ("Space", .key(.space)), ("q", .text("q")), ("y", .text("y")), ("n", .text("n")),
    ("Esc", .key(.escape)), ("⌃C", .text("c", ctrl: true)), ("↑", .key(.up)), ("↓", .key(.down)),
]

/// What a command the session ran waits for you to type, over its box: the note its Mac writes,
/// and where its Mac can show that terminal, a card with its last rows, keys and a line to type
/// (`TerminalCard`).
struct TerminalAsk: View {
    let feed: TerminalFeed
    /// The note, as its Mac writes it.
    let asked: String
    let mac: String
    let online: Bool
    let canAct: Bool
    let why: String?
    let open: (String) -> Void

    var body: some View {
        let tab = feed.tabs.first { $0.waits && $0.running }
        Group {
            if let tab, feed.known {
                TerminalCard(feed: feed, tab: tab, mac: mac, canAct: canAct, why: why) { open(tab.id) }
                    // Another terminal's question is another card, with nothing typed in it yet.
                    .id(tab.id)
            } else {
                VStack(alignment: .leading, spacing: 4) {
                    SessionNote(words: asked, symbol: "keyboard", tint: .orange, code: true)
                    if online && !feed.known {
                        Text("Update Codealong on \(mac) to answer it from here.")
                            .font(.footnote)
                            .foregroundStyle(.secondary)
                    }
                }
            }
        }
        // Read as it shows, and again every few seconds: which terminal waits changes when one
        // is answered elsewhere and another asks the same.
        .task(id: "\(asked)\(online)\(feed.known)") {
            guard online && feed.known else { return }
            while !Task.isCancelled {
                await feed.readTabs()
                try? await Task.sleep(for: .seconds(4))
            }
        }
    }
}

/// A terminal's question over the box: the last rows of its screen, which open the whole of it,
/// a row of keys, and a line to type and send with Return.
private struct TerminalCard: View {
    let feed: TerminalFeed
    let tab: TerminalTab
    let mac: String
    let canAct: Bool
    let why: String?
    let open: () -> Void
    @State private var expanded = true
    @State private var line = ""
    /// What's typed in the line was typed while it was to be hidden: kept so until it's sent or
    /// cleared, though its terminal shows its cursor again.
    @State private var secret = false

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Button(action: toggle) {
                HStack(spacing: 8) {
                    Image(systemName: "keyboard").foregroundStyle(.orange)
                    Text("Terminal needs input").font(.subheadline.weight(.medium)).layoutPriority(1)
                    Spacer(minLength: 0)
                    Text(mac).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                    Image(systemName: expanded ? "chevron.down" : "chevron.right")
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(.secondary)
                }
                .padding(.vertical, 14)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Terminal needs input on \(mac)")
            .accessibilityValue(expanded ? "Open" : "Folded")
            .accessibilityHint(expanded ? "Hides the terminal controls" : "Shows the terminal controls")
            if expanded {
                controls.padding(.bottom, 14)
            }
        }
        .padding(.horizontal, 14)
        .modifier(WaitingCard(padding: 0))
    }

    private func toggle() {
        withAnimation(.snappy) { expanded.toggle() }
    }

    private var controls: some View {
        let tail = feed.tails[tab.id]
        return VStack(alignment: .leading, spacing: 10) {
            Button(action: open) { screen(tail) }
                .buttonStyle(.plain)
                .accessibilityHint("Opens its terminal")
            if canAct && tab.takesInput {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 6) {
                        ForEach(cardKeys, id: \.label) { key in
                            Button(key.label) { feed.type(tab.id, [key.press]) }
                                .buttonStyle(.bordered)
                                .controlSize(.small)
                        }
                    }
                }
                HStack(spacing: 8) {
                    // A password its terminal doesn't show isn't shown here either, nor what's typed
                    // where its screen can't say; before its screen comes, nothing's typed yet.
                    Group {
                        if tail?.password == true {
                            SecureField("Type the password", text: hidden)
                        } else if secret || tail?.hidesTyping == true {
                            SecureField("Type into its terminal", text: hidden)
                        } else {
                            TextField("Type into its terminal", text: $line)
                        }
                    }
                    .font(.callout.monospaced())
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .submitLabel(.send)
                    .onSubmit(send)
                    .disabled(tail == nil)
                    // Only a draft is kept hidden: an empty line goes by what its screen says now.
                    .onChange(of: tail?.hidesTyping) { _, hides in
                        if hides == true && !line.isEmpty { secret = true }
                    }
                    .onChange(of: line) { _, now in
                        secret = !now.isEmpty && (secret || tail?.hidesTyping == true)
                    }
                    Button("Send", systemImage: "return", action: send)
                        .labelStyle(.iconOnly)
                        .buttonStyle(.borderedProminent)
                        .controlSize(.small)
                        .accessibilityHint("Types it and Return")
                }
                if let told = feed.told {
                    Text(told).font(.footnote).foregroundStyle(.red)
                }
            } else if let why {
                Text(why).font(.footnote).foregroundStyle(.secondary)
            }
        }
        .task(id: tab.id) { await feed.watching(tab.id, tail: true) }
    }

    @ViewBuilder
    private func screen(_ tail: TerminalScreen?) -> some View {
        if let tail, !tail.scrolledBack {
            // Drawn as wide as the Mac's terminal and cut at the card's edge (a frame from no width
            // to any takes the card's, not the canvas's): the rest is in the sheet.
            TerminalCanvas(screen: tail, cell: TerminalCell(size: 11))
                .frame(minWidth: 0, maxWidth: .infinity, alignment: .leading)
                .clipped()
                .padding(8)
                .background(Color(rgb: tail.bg))
                .clipShape(.rect(cornerRadius: 10))
        } else {
            // Before its screen comes, or while it's scrolled back to what it printed before:
            // what it asks, rather than rows that aren't the question.
            VStack(alignment: .leading, spacing: 4) {
                HStack {
                    Text(tab.asks ?? "").font(.callout.monospaced())
                    Spacer()
                    if tail == nil { ProgressView() }
                }
                if tail?.scrolledBack == true {
                    Text("Its terminal is scrolled back to what it printed before.")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
            .padding(8)
            .background(Color.primary.opacity(0.06), in: .rect(cornerRadius: 10))
        }
    }

    /// The line as a hidden field edits it: what's typed there stays hidden however the next
    /// frame comes, since it's kept as it was typed.
    private var hidden: Binding<String> {
        Binding(get: { line }, set: { now in
            line = now
            if !now.isEmpty { secret = true }
        })
    }

    private func send() {
        guard !line.isEmpty else { return }
        feed.type(tab.id, [.text(line), .key(.enter)])
        line = ""
    }
}

/// A session's terminals, from the card or its menu: each as a tab, live while it shows, drawn at
/// its Mac's size (drag sideways for the rest, or pinch to fit its width). Where the Mac takes
/// what's typed from here, the phone's keyboard types into it, with a bar of the keys it lacks;
/// ＋ opens a shell in the session's folder, and Fit to this phone sizes it to the screen here
/// until the sheet closes.
struct TerminalSheet: View {
    let feed: TerminalFeed
    let mac: String
    let canAct: Bool
    let why: String?
    @State var picked: String?
    @Environment(\.dismiss) private var dismiss
    @State private var fitWidth = false
    @State private var keyboard = false
    @State private var ctrl = false
    /// The sizes of terminals fitted to this phone before they were, to go back to.
    @State private var fitted: [String: (cols: UInt16, rows: UInt16)] = [:]
    /// Shells opened from here, at this phone's size.
    @State private var opened: Set<String> = []
    @State private var area: CGSize = .zero
    @State private var wheeled: CGFloat = 0
    /// The last resize asked for, which the next waits on: a terminal's sizes go in order.
    @State private var resizing: Task<Void, Never>?
    /// The size asked of each terminal while that's under way, so the same isn't asked twice.
    @State private var asked: [String: (size: TerminalSize, ask: Int)] = [:]
    @State private var asks = 0

    private static let reading = TerminalCell(size: 12)

    var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                tabBar
                Divider()
                if let told = feed.told {
                    Text(told)
                        .font(.footnote)
                        .foregroundStyle(.red)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal)
                        .padding(.vertical, 6)
                }
                screenArea
                if canAct && tab != nil { keyBar }
            }
            .navigationTitle("Terminal")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { toolbar }
        }
        .task {
            // Its tabs come and go, and their titles change, while it shows.
            while !Task.isCancelled {
                await feed.readTabs()
                pickAgain()
                try? await Task.sleep(for: .seconds(4))
            }
        }
        .task(id: picked) {
            if let picked { await feed.watching(picked, tail: false) }
        }
        // One sized to this phone follows it, as the keyboard comes and goes or the phone turns.
        .task(id: "\(picked ?? "")\(Int(area.width))x\(Int(area.height))") {
            try? await Task.sleep(for: .milliseconds(300))
            // Still sized to the phone after the wait: Fit may have been turned off meanwhile.
            guard !Task.isCancelled, let picked, fitted[picked] != nil || opened.contains(picked), area != .zero else { return }
            // Only the same size on its way already is skipped: the screen here may be one frame
            // behind a resize the Mac has taken, so it's no guide.
            let size = Self.reading.cells(in: area)
            if asked[picked]?.size == TerminalSize(cols: size.cols, rows: size.rows) { return }
            await resize(picked, size.cols, size.rows)
        }
        // A paste held back is asked about over the terminal it was for, shown.
        .onChange(of: feed.heldPaste?.id) {
            // As when a terminal closes: what's being typed doesn't go on to the one shown now.
            if let held = feed.heldPaste, picked != held.terminal { (picked, keyboard, ctrl) = (held.terminal, false, false) }
        }
        .onChange(of: typable) { _, can in
            if !can { (keyboard, ctrl) = (false, false) }
        }
        .onDisappear {
            // What was fitted to this phone goes back to its Mac's size, after any resize under
            // way, and what's scrolled back to the bottom, for the card's rows.
            let (before, restore, feed) = (resizing, fitted, feed)
            Task {
                await before?.value
                for (id, size) in restore { await feed.resize(id, cols: size.cols, rows: size.rows) }
            }
            if controllable, let picked, feed.screens[picked]?.scrolledBack == true { feed.toBottom(picked) }
            feed.sheetClosed()
        }
        .confirmationDialog(Text(pasteTitle), isPresented: .init(get: { feed.heldPaste != nil }, set: { if !$0 { feed.heldPaste = nil } }), titleVisibility: .visible, presenting: feed.heldPaste) { held in
            Button("Paste") { feed.paste(held.terminal, held.text, force: true) }
        } message: { _ in
            Text("What you copied has more than one line, so its shell would run each as it's pasted.")
        }
    }

    private var tab: TerminalTab? { feed.tabs.first { $0.id == picked } }

    /// What's typed here reaches the terminal shown: its Mac takes it from here, and it takes it.
    private var typable: Bool { canAct && tab?.takesInput == true }

    /// The terminal shown can be scrolled and sized from here: one Codealong runs commands in
    /// can between them, though it drops what's typed.
    private var controllable: Bool { canAct && tab?.running == true }

    private var pasteTitle: String {
        let name = feed.heldPaste.flatMap { held in feed.tabs.first { $0.id == held.terminal }?.name } ?? "its terminal"
        return "Paste lines into \(name) that run as they're pasted?"
    }

    /// The terminal it shows went (one opened from here closes as its shell ends), or none was
    /// picked yet: the one the session waits on, else the last. What was typed for the one that
    /// went doesn't go on to another: the keyboard goes down and Control lets go.
    private func pickAgain() {
        guard feed.unread == nil, picked == nil || !feed.tabs.contains(where: { $0.id == picked }) else { return }
        if picked != nil { (keyboard, ctrl) = (false, false) }
        picked = feed.tabs.first { $0.waits }?.id ?? feed.tabs.last?.id
    }

    /// Closes terminal `id`, after any resize of it under way, and shows another. One its Mac
    /// didn't close keeps the size it goes back to as the sheet closes.
    private func close(_ id: String) async {
        await resizing?.value
        guard await feed.close(id) else { return }
        fitted[id] = nil
        opened.remove(id)
        pickAgain()
    }

    /// Sizes terminal `id`, after the resizes asked for before it.
    private func resize(_ id: String, _ cols: UInt16, _ rows: UInt16) async {
        asks += 1
        let ask = asks
        asked[id] = (TerminalSize(cols: cols, rows: rows), ask)
        defer { if asked[id]?.ask == ask { asked[id] = nil } }
        let (before, feed) = (resizing, feed)
        let next = Task {
            await before?.value
            await feed.resize(id, cols: cols, rows: rows)
        }
        resizing = next
        await next.value
    }

    @ToolbarContentBuilder
    private var toolbar: some ToolbarContent {
        ToolbarItem(placement: .confirmationAction) {
            Button("Done") { dismiss() }
        }
        ToolbarItem(placement: .principal) {
            HStack(spacing: 8) {
                Text("Terminal").font(.headline)
                if let picked, feed.screens[picked] != nil, tab?.running == true {
                    Label("Live", systemImage: "circle.fill")
                        .labelStyle(.titleAndIcon)
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.green)
                        .imageScale(.small)
                        .accessibilityLabel("Live: as it is on \(mac)")
                }
            }
        }
        if canAct {
            ToolbarItem(placement: .topBarLeading) {
                Button("New shell", systemImage: "plus") { Task { await newShell() } }
            }
            if let picked, let tab, controllable || !tab.hosts {
                ToolbarItem(placement: .topBarLeading) {
                    Menu("More", systemImage: "ellipsis.circle") {
                        if controllable {
                            Button("Paste", systemImage: "doc.on.clipboard") { paste(into: picked) }
                                .disabled(!typable || !UIPasteboard.general.hasStrings)
                            if !opened.contains(picked) {
                                Toggle(isOn: .init(get: { fitted[picked] != nil }, set: { on in Task { await fit(picked, on) } })) {
                                    Label("Fit to this phone", systemImage: "arrow.down.right.and.arrow.up.left")
                                }
                            }
                        }
                        // As the × on its tab in the Mac's drawer: not the one the session runs
                        // in, which Mark as done ends.
                        if !tab.hosts {
                            Button(tab.running ? "Close terminal" : "Close", systemImage: "xmark", role: .destructive) { Task { await close(picked) } }
                        }
                    }
                }
            }
        }
    }

    private var tabBar: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 6) {
                ForEach(feed.tabs, id: \.id) { t in
                    Button { picked = t.id } label: {
                        HStack(spacing: 4) {
                            if t.waits { Image(systemName: "keyboard").foregroundStyle(.orange) }
                            // A tab named for a long command is cut short, as the Mac's drawer cuts it.
                            Text(t.name).lineLimit(1).truncationMode(.tail).frame(maxWidth: 220)
                        }
                        .font(.footnote.weight(t.id == picked ? .semibold : .regular))
                        .foregroundStyle(t.running ? .primary : .secondary)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 6)
                        .background(Capsule().fill(Color.primary.opacity(t.id == picked ? 0.12 : 0.04)))
                    }
                    .buttonStyle(.plain)
                    .accessibilityAddTraits(t.id == picked ? .isSelected : [])
                }
            }
            .padding(.horizontal)
            .padding(.vertical, 8)
        }
    }

    @ViewBuilder
    private var screenArea: some View {
        GeometryReader { geo in
            Group {
                if let picked, let screen = feed.screens[picked] {
                    let cell = fitWidth ? TerminalCell(size: max(4, Self.reading.size * geo.size.width / (CGFloat(screen.cols) * Self.reading.width))) : Self.reading
                    let fits = CGFloat(screen.lines.count) * cell.height <= geo.size.height
                    ScrollView(fits ? [.horizontal] : [.horizontal, .vertical]) {
                        TerminalCanvas(screen: screen, cell: cell)
                            .contentShape(.rect)
                            .onTapGesture { if typable { keyboard.toggle() } }
                    }
                    .defaultScrollAnchor(.bottomLeading)
                    // The whole area is the terminal's, below its last row too.
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                    .background(Color(rgb: screen.bg))
                    // Drawn whole, a drag up or down goes back in what it printed, as the wheel,
                    // which its Mac takes as typing.
                    .simultaneousGesture(DragGesture(minimumDistance: 12).onChanged { drag in
                        guard controllable, fits, abs(drag.translation.height) > abs(drag.translation.width) else { return }
                        let rows = ((drag.translation.height - wheeled) / cell.height).rounded(.towardZero)
                        guard rows != 0 else { return }
                        wheeled += rows * cell.height
                        feed.wheel(picked, rows: -Double(rows))
                    }.onEnded { _ in wheeled = 0 })
                    .gesture(MagnifyGesture().onEnded { pinch in
                        withAnimation { fitWidth = pinch.magnification < 1 }
                    })
                    .overlay(alignment: .bottomTrailing) {
                        if screen.scrolledBack && controllable {
                            Button("Back to the bottom", systemImage: "arrow.down.to.line") { feed.toBottom(picked) }
                                .buttonStyle(.borderedProminent)
                                .controlSize(.small)
                                .padding(10)
                        }
                    }
                    .overlay(alignment: .topTrailing) {
                        if screen.password {
                            Label("Typing a password", systemImage: "lock.fill")
                                .font(.caption)
                                .padding(6)
                                .background(.thinMaterial, in: .capsule)
                                .padding(8)
                        }
                    }
                } else if let unread = feed.unread {
                    ContentUnavailableView("Its terminals can't be read", systemImage: "terminal", description: Text(unread))
                } else if feed.tabs.isEmpty && picked == nil {
                    ContentUnavailableView("No terminals", systemImage: "terminal", description: Text(canAct ? "Open a shell in the folder it works in with New shell." : "It has no terminals of Codealong's own on \(mac)."))
                } else {
                    ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
                }
            }
            .onAppear { area = geo.size }
            .onChange(of: geo.size) { _, size in area = size }
        }
        .background {
            TerminalKeyboard(active: $keyboard, secure: picked.flatMap { feed.screens[$0]?.password } ?? false) { presses in
                guard typable, let picked else { return }
                let held = ctrl
                ctrl = false
                feed.type(picked, held ? presses.map { TerminalPress(key: $0.key, text: $0.text, ctrl: true, alt: $0.alt, shift: $0.shift) } : presses)
            }
            .frame(width: 1, height: 1)
            .opacity(0)
        }
    }

    /// The keys a phone's keyboard lacks, over it.
    private var keyBar: some View {
        VStack(spacing: 4) {
            if tab?.running == true && !typable {
                // Codealong runs commands in it, and drops what's typed between them.
                Text("It takes typing while a command runs in it.")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal)
            }
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    barKey("esc") { send(.key(.escape)) }
                    barKey("tab") { send(.key(.tab)) }
                    Button("ctrl") { ctrl.toggle() }
                        .buttonStyle(.bordered)
                        .tint(ctrl ? .accentColor : .secondary)
                        .accessibilityHint("Holds Control for the next key")
                    barKey("←") { send(.key(.left)) }
                    barKey("↑") { send(.key(.up)) }
                    barKey("↓") { send(.key(.down)) }
                    barKey("→") { send(.key(.right)) }
                    barKey("|") { send(.text("|")) }
                    barKey("~") { send(.text("~")) }
                    barKey("/") { send(.text("/")) }
                    barKey("-") { send(.text("-")) }
                    Button(keyboard ? "Hide keyboard" : "Keyboard", systemImage: keyboard ? "keyboard.chevron.compact.down" : "keyboard") { keyboard.toggle() }
                        .labelStyle(.iconOnly)
                        .buttonStyle(.bordered)
                }
                .controlSize(.small)
                .padding(.horizontal)
            }
            .disabled(!typable)
        }
        .padding(.vertical, 6)
        .background(.bar)
    }

    private func barKey(_ label: String, _ action: @escaping () -> Void) -> some View {
        Button(label, action: action).buttonStyle(.bordered).tint(.secondary)
    }

    private func send(_ press: TerminalPress) {
        guard typable, let picked else { return }
        let held = ctrl
        ctrl = false
        feed.type(picked, [held ? TerminalPress(key: press.key, text: press.text, ctrl: true, alt: false, shift: false) : press])
    }

    /// A shell at this phone's size, with the keyboard up, as it's typed into once it's open.
    private func newShell() async {
        let size = Self.reading.cells(in: area)
        if let tab = await feed.open(cols: size.cols, rows: size.rows) {
            opened.insert(tab.id)
            picked = tab.id
            keyboard = true
        }
    }

    private func paste(into id: String) {
        guard let text = UIPasteboard.general.string, !text.isEmpty else { return }
        feed.paste(id, text, force: false)
    }

    /// Sizes the terminal to this phone's screen, or back to the size it had.
    private func fit(_ id: String, _ on: Bool) async {
        if on, let screen = feed.screens[id] {
            fitted[id] = (screen.cols, screen.rows)
            let size = Self.reading.cells(in: area)
            fitWidth = false
            await resize(id, size.cols, size.rows)
        } else if let size = fitted.removeValue(forKey: id) {
            await resize(id, size.cols, size.rows)
        }
    }
}

/// The terminal sheet is up, on a terminal to show first.
struct TerminalShown: Identifiable {
    let id = UUID()
    var first: String?
}

/// The phone's keyboard, for a terminal: a view that takes the keyboard while `active`, typing
/// what's typed as presses, a hardware keyboard's arrows, Escape, Tab and Control chords too.
/// Option is left to the keyboard, which types the character it makes, as a Mac's does.
private struct TerminalKeyboard: UIViewRepresentable {
    @Binding var active: Bool
    /// A password is being typed: the keyboard neither suggests nor learns it.
    let secure: Bool
    let type: ([TerminalPress]) -> Void

    func makeUIView(context: Context) -> KeyCatcher {
        let view = KeyCatcher()
        view.type = type
        return view
    }

    func updateUIView(_ view: KeyCatcher, context: Context) {
        view.type = type
        view.resigned = { active = false }
        if view.isSecureTextEntry != secure {
            view.isSecureTextEntry = secure
            if view.isFirstResponder { view.reloadInputViews() }
        }
        if active && !view.isFirstResponder {
            DispatchQueue.main.async { _ = view.becomeFirstResponder() }
        } else if !active && view.isFirstResponder {
            DispatchQueue.main.async { _ = view.resignFirstResponder() }
        }
    }

    final class KeyCatcher: UIView, UIKeyInput {
        var type: ([TerminalPress]) -> Void = { _ in }
        var resigned: () -> Void = {}

        override var canBecomeFirstResponder: Bool { true }
        // Always something to delete, so Backspace reaches the terminal.
        var hasText: Bool { true }
        // A terminal takes what's typed as it is: nothing corrected, capitalized or curled.
        var autocorrectionType: UITextAutocorrectionType = .no
        var autocapitalizationType: UITextAutocapitalizationType = .none
        var spellCheckingType: UITextSpellCheckingType = .no
        var smartQuotesType: UITextSmartQuotesType = .no
        var smartDashesType: UITextSmartDashesType = .no
        var smartInsertDeleteType: UITextSmartInsertDeleteType = .no
        var keyboardType: UIKeyboardType = .asciiCapable
        var returnKeyType: UIReturnKeyType = .default
        var isSecureTextEntry = false

        func insertText(_ text: String) {
            if text == "\n" {
                type([.key(.enter)])
            } else {
                type([.text(text)])
            }
        }

        func deleteBackward() { type([.key(.backspace)]) }

        override func resignFirstResponder() -> Bool {
            let did = super.resignFirstResponder()
            if did { resigned() }
            return did
        }

        override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
            var typed: [TerminalPress] = []
            var rest = Set<UIPress>()
            for press in presses {
                if let key = press.key, let p = Self.press(key) { typed.append(p) } else { rest.insert(press) }
            }
            if !typed.isEmpty { type(typed) }
            if !rest.isEmpty { super.pressesBegan(rest, with: event) }
        }

        /// A hardware key the keyboard's text wouldn't carry: one with no character of its own,
        /// or a character with Control held.
        private static func press(_ key: UIKey) -> TerminalPress? {
            let mods = key.modifierFlags
            let named: [UIKeyboardHIDUsage: TerminalKey] = [
                .keyboardEscape: .escape, .keyboardTab: .tab, .keyboardUpArrow: .up, .keyboardDownArrow: .down,
                .keyboardLeftArrow: .left, .keyboardRightArrow: .right, .keyboardHome: .home, .keyboardEnd: .end,
                .keyboardPageUp: .pageUp, .keyboardPageDown: .pageDown, .keyboardDeleteForward: .delete,
            ]
            if let k = named[key.keyCode] {
                return TerminalPress(key: k, text: "", ctrl: mods.contains(.control), alt: mods.contains(.alternate), shift: mods.contains(.shift))
            }
            if mods.contains(.control), !mods.contains(.command), !key.charactersIgnoringModifiers.isEmpty {
                return TerminalPress(key: nil, text: key.charactersIgnoringModifiers, ctrl: true, alt: mods.contains(.alternate), shift: mods.contains(.shift))
            }
            return nil
        }
    }
}
