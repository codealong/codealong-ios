import SwiftUI

/// Several questions by their headers, to go between them where they show one at a time, a session's
/// (`QuestionsCard`) or a bot's (`AskCard`), as the Mac's strip has them (QuestionList.tsx
/// `QuestionSteps`): the one showing filled, and a tick on each answered.
struct QuestionStrip: View {
    /// Each question's header, in turn: one without is named by its place.
    let headers: [String?]
    /// Which have an answer.
    let answered: [Bool]
    /// The one showing.
    let shown: Int
    let go: (Int) -> Void

    var body: some View {
        ScrollViewReader { strip in
            ScrollView(.horizontal) {
                HStack(spacing: 6) {
                    ForEach(Array(headers.enumerated()), id: \.offset) { i, header in
                        step(i, name: header ?? "Question \(i + 1)").id(i)
                    }
                }
            }
            .scrollIndicators(.hidden)
            // A pick goes on by itself, to one that may be off its end, and ticks the one it leaves. A
            // moment later, once the tick has its room: measured before that, the last was cut at the edge.
            // Not as it first shows: a page opening behind it lost its own place then.
            .onChange(of: answered.map { $0 ? 1 : 0 } + [shown]) { _, _ in
                Task {
                    try? await Task.sleep(for: .milliseconds(80))
                    withAnimation(.snappy) { strip.scrollTo(shown, anchor: .center) }
                }
            }
            .onAppear { strip.scrollTo(shown, anchor: .center) }
        }
    }

    private func step(_ i: Int, name: String) -> some View {
        let on = i == shown
        let done = answered.indices.contains(i) && answered[i]
        return Button { go(i) } label: {
            HStack(spacing: 4) {
                if done {
                    Image(systemName: "checkmark").font(.caption2.weight(.bold))
                }
                Text(name).font(.caption.weight(.semibold)).lineLimit(1)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 5)
            .foregroundStyle(on ? AnyShapeStyle(.white) : AnyShapeStyle(.primary))
            .background(on ? AnyShapeStyle(Color.accentColor) : AnyShapeStyle(.background), in: .capsule)
            .contentShape(.capsule)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(name)
        .accessibilityValue(done ? "Answered" : "")
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}
