import ImageIO
import SwiftUI
import UIKit

/// A picture or another file you attached to a reply, kept on the session's Mac as soon as it's
/// picked, so it's ready when you send (`Store.attach`): the reply refers to it as a paste into the
/// Mac's box does (`![image](images/<hash>.jpg)`, `[run.log](files/<hash>/run.log)`), and the Mac
/// turns that into the agent's way to the file. One for a new session's prompt is held here until it
/// starts (`Store.keep`), since the Mac it starts on can change until then.
struct Attachment: Identifiable, Equatable {
    let id = UUID()
    /// What's drawn for it: changed as it's read, for a picture kept on its Mac already
    /// (`Store.draftForCopy`).
    var shows: Shows
    var state: State

    enum Shows: Equatable {
        /// A picture, by its thumbnail.
        case picture(UIImage)
        /// Any other file, by its name and how big it is.
        case file(String, bytes: Int)
    }

    enum State: Equatable {
        /// On the phone, as it's sent, until the session it goes with starts.
        case held(Data)
        case keeping
        /// How the reply refers to it.
        case kept(reference: String)
    }

    var reference: String? {
        if case .kept(let reference) = state { reference } else { nil }
    }

    /// What it's called, where it's said rather than drawn.
    var name: String {
        switch shows {
        case .picture: "image"
        case .file(let name, _): name
        }
    }

    /// One held for a new session's prompt; nil for a picture that isn't one.
    static func held(_ picked: Picked) -> Attachment? {
        switch picked {
        case .picture(let data):
            guard let prepared = ImagePrep.jpeg(data) else { return nil }
            return Attachment(shows: .picture(ImagePrep.thumb(prepared.image)), state: .held(prepared.data))
        case .file(let name, let data):
            return Attachment(shows: .file(name, bytes: data.count), state: .held(data))
        }
    }
}

/// The images Macs keep for prompts, as read from them: by path, which is named by the image's
/// bytes, so one never changes. Kept on disk in Caches, which iOS may clear, and in memory while
/// the app runs at no more than `ImageCache.shown` pixels on a side, however big the image: a
/// screenshot from a big screen is tens of megabytes decoded whole.
@MainActor
final class ImageCache {
    /// The longest side an image is kept at in memory: enough to read one whole on a phone.
    static let shown = 1400
    private let memory = NSCache<NSString, UIImage>()
    private let folder: URL? = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first?.appendingPathComponent("images", isDirectory: true)
    /// Reads under way, so two views of one image ask its Mac once.
    private var reading: [String: Task<UIImage?, Never>] = [:]

    func put(_ data: Data, at path: String) {
        guard let name = Self.name(path), let image = Self.decoded(data) else { return }
        memory.setObject(image, forKey: name as NSString)
        if let folder {
            try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            try? data.write(to: folder.appendingPathComponent(name))
        }
    }

    /// The image at `path` on its Mac, from here when it's been read before.
    func image(_ path: String, read: @escaping @Sendable () async throws -> Data) async -> UIImage? {
        guard let name = Self.name(path) else { return nil }
        if let image = memory.object(forKey: name as NSString) { return image }
        if let folder, let data = try? Data(contentsOf: folder.appendingPathComponent(name)), let image = Self.decoded(data) {
            memory.setObject(image, forKey: name as NSString)
            return image
        }
        if let task = reading[name] { return await task.value }
        let task = Task<UIImage?, Never> {
            guard let data = try? await read() else { return nil }
            put(data, at: path)
            return memory.object(forKey: name as NSString) ?? Self.decoded(data)
        }
        reading[name] = task
        let image = await task.value
        reading[name] = nil
        return image
    }

    /// An image decoded at no more than `shown` pixels on its longer side.
    private static func decoded(_ data: Data) -> UIImage? {
        guard let source = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: shown,
        ]
        guard let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary) else { return nil }
        return UIImage(cgImage: image)
    }

    /// A file name for a path, only for the ones Codealong makes: `<16 hex>.<ext>`.
    private static func name(_ path: String) -> String? {
        guard path.hasPrefix("images/") else { return nil }
        let name = String(path.dropFirst("images/".count))
        let parts = name.split(separator: ".")
        guard parts.count == 2, parts[0].count == 16, parts[0].allSatisfy(\.isHexDigit), ["png", "jpg", "gif", "webp"].contains(String(parts[1])) else { return nil }
        return name
    }
}

extension EnvironmentValues {
    /// The Mac a conversation's prompts keep their images on.
    @Entry var imageMac: String?
    /// The repo a session's conversation is about, whose PRs and commits its messages name by number
    /// and hash (the core's refs.rs); none elsewhere, where those are only words.
    @Entry var repoHere: RepoHere?
}

/// An image a prompt refers to, read from its Mac: a thumbnail that opens it whole.
struct KeptImage: View {
    let mac: String
    let path: String
    var side: CGFloat = 120
    @Environment(Store.self) private var store
    /// What it shows: a thumbnail, so a long conversation of images holds little.
    @State private var image: UIImage?
    @State private var failed = false
    /// The image whole, read again from the cache when it's tapped.
    @State private var whole: UIImage?

    private var online: Bool { store.devices.contains { $0.key == mac && $0.online } }

    var body: some View {
        Group {
            if let image {
                Button {
                    Task { whole = await store.image(mac: mac, path: path) }
                } label: {
                    Image(uiImage: image)
                        .resizable()
                        .scaledToFill()
                        .frame(width: side, height: side)
                        .clipShape(.rect(cornerRadius: 10))
                        .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Image")
                .accessibilityHint("Shows it whole")
            } else {
                RoundedRectangle(cornerRadius: 10)
                    .fill(.quaternary)
                    .frame(width: side, height: side)
                    .overlay {
                        if failed {
                            Image(systemName: "photo").foregroundStyle(.secondary)
                        } else {
                            ProgressView()
                        }
                    }
                    .accessibilityLabel(failed ? "An image its Mac couldn't send" : "An image, loading")
            }
        }
        // Again once its Mac connects: one shown before, from what the phone kept, couldn't be read.
        .task(id: "\(path) \(online)") {
            guard image == nil else { return }
            let read = await store.image(mac: mac, path: path)
            image = read?.preparingThumbnail(of: CGSize(width: side * 3, height: side * 3)) ?? read
            failed = image == nil
        }
        .fullScreenCover(isPresented: Binding(get: { whole != nil }, set: { if !$0 { whole = nil } })) {
            if let whole {
                ImageViewer(image: whole)
            }
        }
    }
}

/// An image whole, on black: pinch to zoom, tap Done to close, share it from the corner.
private struct ImageViewer: View {
    let image: UIImage
    @Environment(\.dismiss) private var dismiss
    @State private var zoom: CGFloat = 1
    @GestureState private var pinch: CGFloat = 1

    var body: some View {
        NavigationStack {
            Image(uiImage: image)
                .resizable()
                .scaledToFit()
                .scaleEffect(zoom * pinch)
                .gesture(
                    MagnifyGesture()
                        .updating($pinch) { value, state, _ in state = value.magnification }
                        .onEnded { value in zoom = min(6, max(1, zoom * value.magnification)) }
                )
                .onTapGesture(count: 2) { withAnimation(.snappy) { zoom = zoom > 1 ? 1 : 2.5 } }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(.black)
                .toolbar {
                    ToolbarItem(placement: .confirmationAction) {
                        Button("Done") { dismiss() }
                    }
                    ToolbarItem(placement: .topBarLeading) {
                        ShareLink(item: Image(uiImage: image), preview: SharePreview("Image", image: Image(uiImage: image)))
                    }
                }
                .toolbarBackground(.black, for: .navigationBar)
        }
        .preferredColorScheme(.dark)
    }
}

/// What's attached to a reply, or to a new session's prompt, over what's written: each with a way to
/// take it off, and a spinner while it's kept on its Mac. A picture is its thumbnail, any other file
/// its name.
struct AttachedRow: View {
    let attachments: [Attachment]
    let remove: (UUID) -> Void

    var body: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 10) {
                ForEach(attachments) { a in
                    shown(a)
                        .overlay {
                            if a.state == .keeping {
                                RoundedRectangle(cornerRadius: 10).fill(.black.opacity(0.35))
                                ProgressView().tint(.white)
                            }
                        }
                        .accessibilityElement(children: .ignore)
                        .accessibilityLabel(a.name.prefix(1).uppercased() + a.name.dropFirst() + (a.state == .keeping ? ", sending to its Mac" : ""))
                        .overlay(alignment: .topTrailing) {
                            Button {
                                remove(a.id)
                            } label: {
                                Image(systemName: "xmark.circle.fill")
                                    .font(.system(size: 20))
                                    .symbolRenderingMode(.palette)
                                    .foregroundStyle(.white, .black.opacity(0.65))
                            }
                            .buttonStyle(.plain)
                            .offset(x: 7, y: -7)
                            .accessibilityLabel("Take \(a.name) off")
                        }
                }
            }
            .padding(.top, 8)
            .padding(.trailing, 8)
        }
        .scrollIndicators(.hidden)
    }

    @ViewBuilder
    private func shown(_ a: Attachment) -> some View {
        switch a.shows {
        case .picture(let thumb):
            Image(uiImage: thumb)
                .resizable()
                .scaledToFill()
                .frame(width: 56, height: 56)
                .clipShape(.rect(cornerRadius: 10))
        case .file(let name, let bytes):
            HStack(spacing: 8) {
                Image(systemName: "doc").font(.title3).foregroundStyle(.secondary)
                VStack(alignment: .leading, spacing: 1) {
                    // Its end says what kind of file it is.
                    Text(name).font(.footnote.weight(.medium)).truncationMode(.middle)
                    Text(sizeWords(bytes: UInt64(bytes))).font(.caption).foregroundStyle(.secondary)
                }
                .lineLimit(1)
            }
            .padding(.horizontal, 10)
            .frame(height: 56)
            .frame(maxWidth: 200)
            .fixedSize(horizontal: true, vertical: false)
            .background(.quaternary.opacity(0.6), in: .rect(cornerRadius: 10))
        }
    }
}
