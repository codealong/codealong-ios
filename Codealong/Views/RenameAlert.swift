import SwiftUI

extension View {
    /// Rename… of a session, or of the bot it's named with (`SessionRow.rename`), asking for the name.
    func asksName(_ ask: RenameAsk?, isPresented: Binding<Bool>, name: Binding<String>, rename: @escaping () -> Void) -> some View {
        alert(ask?.title ?? "Rename", isPresented: isPresented) {
            TextField("Name", text: name)
            Button("Rename", action: rename)
            Button("Cancel", role: .cancel) {}
        } message: {
            Text(ask?.says ?? "")
        }
    }
}
