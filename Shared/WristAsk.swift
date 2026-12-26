import Foundation

/// What the Watch app and the app on the iPhone say to each other. A Watch app can't reach a Mac by
/// itself (watchOS keeps apps off the kind of connection Codealong makes), so it asks the iPhone,
/// where iOS runs the app behind for it (`WristDesk`), and that reads and sends for it.
enum WristAsk: Codable, Sendable {
    /// What there is to talk to.
    case list
    /// What one of them says now.
    case read(key: String)
    /// Your words to it, as it was read (`WristTurn.mark`). Each thing you send has an ID of its own:
    /// asked again with the same one, the answer having been lost on its way, it goes only once.
    case reply(id: String, key: String, text: String, mark: String?)
    /// Answers to what it asked (`WristTurn.asking`), one for each question in turn.
    case answer(id: String, key: String, asking: String, picks: [WristPick])
    /// A new session on these words, where the Watch said it would start.
    case start(id: String, text: String, at: WristStart)
    /// What came of one whose Mac hadn't answered yet (`WristWent.going`).
    case came(id: String)
    /// Gone on from, as it was read: a turn that ended is seen.
    case seen(key: String, mark: String?)
    /// An emblem's picture, by its name (`WristRow.picture`).
    case picture(name: String)
}

enum WristAnswer: Codable, Sendable {
    case list(WristList)
    case turn(WristTurn)
    case went(WristWent)
    case picture(Data)
    case done
    /// It couldn't, and why, in a sentence.
    case no(String)
}

/// One to talk to: a session, or a bot.
struct WristRow: Codable, Hashable, Identifiable, Sendable {
    enum State: String, Codable, Sendable { case needs, error, turn, working, idle }

    /// A session's key on the iPhone, or `bot:` and a bot's.
    var key: String
    var title: String
    var emoji: String?
    /// A picture drawn for it, by its file name: asked for by itself (`WristAsk.picture`).
    var picture: String?
    var state: State
    /// Where it stands, in a few words, for one that says so itself: a bot.
    var stands: String?
    /// Since when it's so.
    var since: Date?

    var id: String { key }
}

struct WristList: Codable, Hashable, Sendable {
    /// What waits on you, in Queue's order, then your bots, then the last active of the rest.
    var waiting: [WristRow] = []
    var bots: [WristRow] = []
    var recent: [WristRow] = []
    /// Where a new session starts. None where nothing can.
    var starts: WristStart?
    /// How things were when a Mac last said, where none answered now.
    var old = false
    /// Why there's nothing: no Mac is linked, say.
    var problem: String?
}

/// Where a new session starts: which Mac, checkout, account and place, by their IDs there.
struct WristStart: Codable, Hashable, Sendable {
    /// "northwind · claude", and the Mac's name where there are several.
    var words: String
    var mac: String
    var worktree: String
    var account: String
    var place: String
}

/// What a session or a bot comes to now, in words short enough for a wrist and fit to be read out.
struct WristTurn: Codable, Hashable, Sendable {
    var row: WristRow
    /// What it says, a piece at a time.
    var says: [String]
    /// What it asks, for you to pick from or say.
    var asks: [WristQuestion] = []
    /// Which asking of them it is: an answer to these isn't one to what it asks next.
    var asking = ""
    /// What it wants needs the iPhone: a command to allow, a plan to read.
    var look = false
    /// The last thing in it as it was read: words meant for this don't go to it once it's past it.
    var mark: String?
    /// Why it can't be read or written to now.
    var cannot: String?
}

struct WristQuestion: Codable, Hashable, Sendable {
    struct Choice: Codable, Hashable, Sendable {
        var label: String
        var about: String?
    }

    var question: String
    var choices: [Choice]
    var many: Bool
    /// It takes nothing but its choices.
    var onlyChoices: Bool
    /// The rest can't go without an answer to it.
    var needed: Bool
}

/// What you picked of a question's choices, by their places, and words of your own.
struct WristPick: Codable, Hashable, Sendable {
    var choices: [Int] = []
    var own: String?
    var isEmpty: Bool { choices.isEmpty && own == nil }
}

/// What came of what you sent.
enum WristWent: Codable, Hashable, Sendable {
    /// It went, to the session with this key: a new one's, where its Mac said it. With what that Mac
    /// says of it where there's something to know: that a bot took it elsewhere, or that it waits in
    /// a box there.
    case sent(key: String?, said: String?)
    /// Its Mac hasn't said yet: asked again (`WristAsk.came`).
    case going
    /// It didn't: the session has moved on from what was read, to this.
    case moved(WristTurn)
    /// It didn't, and why.
    case not(String)
    /// It may have, and why that isn't known: to be looked at, never sent again unseen.
    case unsure(String)
}

/// How they go from one to the other.
enum WristWire {
    static func write(_ value: some Encodable) -> Data { (try? PropertyListEncoder.binary.encode(value)) ?? Data() }
    static func read<T: Decodable>(_ type: T.Type, _ data: Data) -> T? { try? PropertyListDecoder().decode(type, from: data) }
}

private extension PropertyListEncoder {
    static var binary: PropertyListEncoder {
        let encoder = PropertyListEncoder()
        encoder.outputFormat = .binary
        return encoder
    }
}
