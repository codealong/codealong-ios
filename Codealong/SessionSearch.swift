import CoreSpotlight
import Foundation

/// Your sessions in the phone's own search, by title: one tapped there opens here. The index is on
/// this phone and iOS sends it nowhere.
@MainActor
final class SessionSearch {
    /// Changes closer together than this go as one: titles and headlines change all the time.
    private static let gather: Duration = .seconds(5)
    private static let domain = "sessions"

    /// What each session was last indexed as.
    private var indexed: [String: Entry] = [:]
    /// The index was made afresh since the app started: what's in it from before may be gone.
    private var fresh = false
    private var gathering: Task<Void, Never>?
    /// Something changed since what's being indexed was read.
    private var again = false

    private struct Entry: Equatable {
        var title: String
        var project: String
        var mac: String
    }

    func changed(_ read: @escaping @MainActor () -> [SessionRow]?) {
        guard CSSearchableIndex.isIndexingAvailable() else { return }
        again = true
        guard gathering == nil else { return }
        // One at a time: another begun while iOS is slow to clear the index would clear what the
        // first had just put there.
        gathering = Task { [weak self] in
            while let self, again {
                try? await Task.sleep(for: Self.gather)
                again = false
                if let rows = read() { await index(rows) }
            }
            self?.gathering = nil
        }
    }

    private func index(_ rows: [SessionRow]) async {
        let now = Dictionary(rows.filter { !$0.archived && !$0.unattended }.map { ($0.key, Entry(title: $0.title, project: $0.project, mac: $0.deviceName)) }, uniquingKeysWith: { first, _ in first })
        guard now != indexed || !fresh else { return }
        let index = CSSearchableIndex.default()
        // What's indexed is kept step by step: one that fails is all that's tried again.
        do {
            if !fresh {
                try await index.deleteSearchableItems(withDomainIdentifiers: [Self.domain])
                (indexed, fresh) = ([:], true)
            }
            let gone = indexed.keys.filter { now[$0] == nil }
            if !gone.isEmpty {
                try await index.deleteSearchableItems(withIdentifiers: Array(gone))
                for key in gone { indexed[key] = nil }
            }
            let changed = now.filter { indexed[$0.key] != $0.value }
            guard !changed.isEmpty else { return }
            try await index.indexSearchableItems(changed.map { key, entry in
                let says = CSSearchableItemAttributeSet(contentType: .content)
                says.title = entry.title
                says.contentDescription = [entry.project, entry.mac].filter { !$0.isEmpty }.joined(separator: " · ")
                says.keywords = [entry.project, "session"]
                return CSSearchableItem(uniqueIdentifier: key, domainIdentifier: Self.domain, attributeSet: says)
            })
            indexed = now
        } catch {
            // Tried again with the next change.
        }
    }
}
