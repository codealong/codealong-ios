import UIKit

/// Checks the corrections iOS makes as you type against the words of your work, which it doesn't
/// know (the core's `Vocabulary`): one of those typed right stays, and a slip of one becomes it,
/// rather than "kubectl" becoming "June to". Anything else iOS corrects as it does everywhere.
@MainActor
final class Corrections {
    var vocabulary: Vocabulary?
    /// Keeps a word as typed from now on.
    var keep: (String) -> Void = { _ in }
    /// The words kept since the vocabulary was read, in lower case.
    private var kept: Set<String> = []
    /// The last word changed, by iOS or here, until it's put back or another is.
    private var last: Change?

    private struct Change {
        let typed: String
        let put: String
        /// Where it starts.
        let at: Int
        /// More was written after it.
        var wroteOn = false
    }

    /// What goes in place of `offered`, with which iOS is about to replace `typed`; nil when what
    /// it offers does. `language` is the keyboard's.
    func instead(of offered: String, for typed: String, at: Int, language: String?) -> String? {
        // A suggestion may come with the space after it.
        let word = offered.trimmingCharacters(in: .whitespaces)
        let space = String(offered.reversed().prefix { $0 == " " })
        if kept.contains(typed.lowercased()) { return typed + space }
        if let last, last.at == at {
            // The word as it was, picked from what iOS offers for one it changed.
            if typed == last.put, word == last.typed {
                yours(last.typed, language: language)
                return nil
            }
            // Gone back over and written the same again.
            if typed == last.typed, yours(typed, language: language) { return typed + space }
        }
        // An ordinary word is changed for what's around it, or by you, picking another.
        if ordinary(typed, language: language) { return nil }
        let found = vocabulary?.instead(typed: typed, offered: word, ordinary: ordinary(word, language: language))
            .first { !ordinary($0.word, language: language) }
        let put = found?.text ?? word
        if put != typed { last = Change(typed: typed, put: put, at: at) }
        return put == word ? nil : put + space
    }

    /// What's written from here on is something else: the same slip again isn't one you meant.
    func startAgain() { last = nil }

    /// The text changed: `undoing`, a change may have gone back to the word as it was typed.
    func changed(_ text: String, undoing: Bool, language: String?) {
        guard let last else { return }
        let text = text as NSString
        guard text.length > last.at else {
            // Deleted with what came after it, what's written next is something else; deleted by
            // itself, the same word again is one you meant.
            if last.wroteOn { startAgain() }
            return
        }
        if text.length > last.at + (last.put as NSString).length + 1 { self.last?.wroteOn = true }
        let here = text.substring(from: last.at)
        // Either can begin the other: "worktre" into "worktree", "kubectll" into "kubectl".
        if undoing, here.hasPrefix(last.typed), last.typed.hasPrefix(last.put) || !here.hasPrefix(last.put) {
            yours(last.typed, language: language)
        }
    }

    /// Keeps a word you put back, unless it's an ordinary one: "its" put back once is right there,
    /// not everywhere. Says whether it was.
    @discardableResult
    private func yours(_ word: String, language: String?) -> Bool {
        last = nil
        guard !ordinary(word, language: language) else { return false }
        kept.insert(word.lowercased())
        keep(word)
        return true
    }

    /// Whether iOS's dictionary has a word, in the keyboard's language or in English, which agents
    /// mostly write: those it corrects best itself. One you taught it yourself isn't ordinary, and
    /// any is where it has no dictionary to tell by.
    private func ordinary(_ word: String, language: String?) -> Bool {
        if UITextChecker.hasLearnedWord(word) { return false }
        let all = NSRange(location: 0, length: (word as NSString).length)
        let has = UITextChecker.availableLanguages
        let keyboard = (language ?? "").replacingOccurrences(of: "-", with: "_")
        guard let yours = has.first(where: { $0 == keyboard }) ?? has.first(where: { $0.prefix(2) == keyboard.prefix(2) }) else { return true }
        return [yours, "en_US"].contains {
            checker.rangeOfMisspelledWord(in: word, range: all, startingAt: 0, wrap: false, language: $0).location == NSNotFound
        }
    }

    private let checker = UITextChecker()
}
