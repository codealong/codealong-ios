import Foundation

/// What the Watch app and the app on the iPhone say to each other. A Watch app can't reach a Mac by
/// itself (watchOS keeps apps off the kind of connection Codealong makes), so it asks the iPhone,
/// where iOS runs the app behind for it (`WristDesk`), and that reads and sends for it.
enum WristAsk: Codable, Sendable {
    /// What there is to talk to.
    case list
    /// What one of them says now.
    case read(key: String)
    /// Your words to it, as it was read (`WristTurn.mark`).
    case reply(key: String, text: String, mark: String?)
    /// Answers to what it asks (`WristTurn.asks`), a list for each question in turn.
    case answer(key: String, mark: String?, picks: [[String]])
    /// A new session on these words.
    case start(text: String)
    /// What came of a message its Mac hadn't answered for yet (`WristWent.going`).
    case came(id: String)
    /// Gone on from: a turn that ended is seen.
    case seen(key: String)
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
    /// Where a new session starts: "northwind · claude". None where nothing can start.
    var starts: String?
    /// How things were when a Mac last said, where none answered now.
    var old = false
    /// Why there's nothing: no Mac is linked, say.
    var problem: String?
}

/// What a session or a bot comes to now, in words short enough for a wrist and fit to be read out.
struct WristTurn: Codable, Hashable, Sendable {
    var row: WristRow
    /// What it says, a piece at a time.
    var says: [String]
    /// What it asks, for you to pick from or say.
    var asks: [WristQuestion] = []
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
}

/// What came of what you sent.
enum WristWent: Codable, Hashable, Sendable {
    /// It went, to the session with this key: a new one's, where its Mac said it.
    case sent(key: String?)
    /// Its Mac hasn't said yet: asked again by this ID.
    case going(id: String)
    /// It didn't, or may not have, and why.
    case not(String)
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
