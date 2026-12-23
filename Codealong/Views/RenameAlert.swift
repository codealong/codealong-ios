import SwiftUI

/// Rename… of a session, or of the bot it's named with, being asked: what it was called as it was
/// asked, so a name its Mac gives it meanwhile isn't undone by leaving this one as it is.
struct Renaming {
    let ask: RenameAsk
    var name: String

    init(_ ask: RenameAsk) {
        self.ask = ask
        name = ask.called
    }

    /// The name to give it: none for one left as it was, or empty.
    var changed: String? {
        let name = name.trimmingCharacters(in: .whitespacesAndNewlines)
        return name.isEmpty || name == ask.called ? nil : name
    }
}

extension View {
    /// Asks for the name of what `renaming` is of (`SessionRow.rename`), and gives it to `rename`
    /// where it's another, with what was asked.
    func asksName(_ renaming: Binding<Renaming?>, rename: @escaping (String, RenameAsk) -> Void) -> some View {
        alert(
            renaming.wrappedValue?.ask.title ?? "Rename",
            isPresented: Binding(get: { renaming.wrappedValue != nil }, set: { if !$0 { renaming.wrappedValue = nil } })
        ) {
            TextField("Name", text: Binding(get: { renaming.wrappedValue?.name ?? "" }, set: { renaming.wrappedValue?.name = $0 }))
            Button("Rename") {
                if let it = renaming.wrappedValue, let name = it.changed { rename(name, it.ask) }
            }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text(renaming.wrappedValue?.ask.says ?? "")
        }
    }
}
