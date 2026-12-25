import QuickLook
import SwiftUI
import UniformTypeIdentifiers
import WebKit

/// File cards and links in a reply open the same preview. Quick Look plays a movie on
/// its own, but doesn't run an HTML page's controls or ask the Mac for what it embeds, and
/// shows most source files as nothing but their size (`TextFile`).
@MainActor
@Observable
final class FilePreview {
    fileprivate var quickLook: URL?
    fileprivate var page: Page?
    fileprivate var between: [URL] = []
    fileprivate var text: TextFile?
    var url: URL? { page?.url ?? text?.url ?? quickLook }

    fileprivate struct Page: Identifiable {
        let id = UUID()
        let url: URL
        let assets: HtmlAssets?
    }

    /// Opens `file`, which is at `url` here; a text at `line`, where what named it points at one.
    func open(_ url: URL, file: SentFile, at line: UInt32? = nil, key: String, store: Store, pictures: [URL] = []) {
        guard self.url == nil, store.sentFiles.open == nil else { return }
        store.sentFiles.preview = self
        if file.kind == .html {
            page = Page(url: url, assets: store.conversation(key)?.htmlAssets(file: file))
        } else if let text = TextFile(url, at: line) {
            self.text = text
        } else {
            between = pictures.contains(url) ? pictures : [url]
            quickLook = url
        }
    }
}

extension View {
    func filePreview(_ preview: FilePreview) -> some View {
        @Bindable var preview = preview
        return quickLookPreview($preview.quickLook, in: preview.between)
            .fullScreenCover(item: $preview.page) { page in
                HtmlPreview(page: page)
            }
            .fullScreenCover(item: $preview.text) { TextPreview(file: $0) }
    }
}

private struct HtmlPreview: View {
    let page: FilePreview.Page
    @Environment(\.dismiss) private var dismiss
    @State private var problem: String?

    var body: some View {
        NavigationStack {
            PageView(page: page) { problem = $0 }
                .safeAreaInset(edge: .bottom) {
                    if let problem {
                        Text(problem).font(.footnote).padding().frame(maxWidth: .infinity).background(.bar)
                    }
                }
                .navigationTitle(page.url.deletingPathExtension().lastPathComponent)
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .topBarLeading) { ShareLink(item: page.url) }
                    ToolbarItem(placement: .confirmationAction) { Button(role: .close) { dismiss() } }
                }
        }
    }
}

private struct PageView: UIViewRepresentable {
    let page: FilePreview.Page
    let failed: (String) -> Void

    func makeCoordinator() -> PageLoader { PageLoader(page: page, failed: failed) }

    func makeUIView(context: Context) -> WKWebView {
        let loader = context.coordinator
        let config = WKWebViewConfiguration()
        config.allowsInlineMediaPlayback = true
        config.websiteDataStore = .nonPersistent()
        config.setURLSchemeHandler(loader, forURLScheme: PageLoader.scheme)
        let view = WKWebView(frame: .zero, configuration: config)
        view.navigationDelegate = loader
        view.load(URLRequest(url: loader.document))
        return view
    }

    func updateUIView(_ view: WKWebView, context: Context) {}

    static func dismantleUIView(_ view: WKWebView, coordinator: PageLoader) {
        coordinator.cancel()
        view.stopLoading()
    }
}

/// Many images can start loading at once. Wait off the main thread, and let a
/// request that went away in the meantime leave without asking the Mac.
private actor PageReads {
    func read(_ assets: HtmlAssets, name: String, range: String?, sent: UInt64) throws -> HtmlPart {
        try Task.checkCancellation()
        return try assets.read(name: name, range: range, sent: sent)
    }
}

/// A private origin per preview, with no access to the phone's files and no bridge
/// from JavaScript to the app. Only the document itself may navigate this view.
@MainActor
private final class PageLoader: NSObject, WKURLSchemeHandler, WKNavigationDelegate {
    static let scheme = "codealong-preview"
    let document: URL
    private let page: FilePreview.Page
    private let failed: (String) -> Void
    private let reads = PageReads()
    private var loads: [ObjectIdentifier: Task<Void, Never>] = [:]

    init(page: FilePreview.Page, failed: @escaping (String) -> Void) {
        self.page = page
        self.failed = failed
        document = URL(string: "\(Self.scheme)://\(page.id.uuidString.lowercased())\(htmlPagePath())")!
    }

    private func isDocument(_ url: URL) -> Bool {
        url.scheme == Self.scheme && url.host == document.host && url.path == document.path
    }

    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction) async -> WKNavigationActionPolicy {
        guard action.targetFrame?.isMainFrame == true, let url = action.request.url, isDocument(url) else { return .cancel }
        return .allow
    }

    func webView(_ webView: WKWebView, start task: any WKURLSchemeTask) {
        let id = ObjectIdentifier(task)
        loads[id] = Task {
            defer { loads[id] = nil }
            do {
                try Task.checkCancellation()
                try await serve(task)
                if !Task.isCancelled { task.didFinish() }
            } catch {
                // WebKit forbids any further callbacks after stop, even on a failed read.
                if Task.isCancelled { return }
                task.didFailWithError(error)
                failed(words(error))
            }
        }
    }

    func webView(_ webView: WKWebView, stop task: any WKURLSchemeTask) {
        loads[ObjectIdentifier(task)]?.cancel()
    }

    func cancel() {
        for load in loads.values { load.cancel() }
    }

    private func serve(_ task: any WKURLSchemeTask) async throws {
        guard let url = task.request.url, url.host == document.host, task.request.httpMethod == "GET" else {
            throw URLError(.unsupportedURL)
        }
        if isDocument(url) {
            let file = page.url
            let data = try await Task.detached { try Data(contentsOf: file, options: .mappedIfSafe) }.value
            try Task.checkCancellation()
            let headers = [
                "Content-Type": "text/html; charset=utf-8",
                "Content-Length": String(data.count),
                "Content-Security-Policy": "default-src 'none'; script-src \(Self.scheme): 'unsafe-inline'; style-src \(Self.scheme): 'unsafe-inline'; img-src \(Self.scheme): data: blob:; media-src \(Self.scheme): data: blob:; font-src \(Self.scheme): data:; base-uri 'none'; form-action 'none'",
            ]
            task.didReceive(HTTPURLResponse(url: url, statusCode: 200, httpVersion: nil, headerFields: headers)!)
            if !Task.isCancelled { task.didReceive(data) }
            return
        }
        guard let assets = page.assets else {
            throw CoreError.Failed(message: "Codealong couldn't open the conversation on the Mac to load this page's files.")
        }
        guard let name = htmlAssetName(path: url.path(percentEncoded: false)) else { throw URLError(.unsupportedURL) }
        let range = task.request.value(forHTTPHeaderField: "Range")
        var sent: UInt64 = 0
        while true {
            try Task.checkCancellation()
            let part = try await reads.read(assets, name: name, range: range, sent: sent)
            try Task.checkCancellation()
            if sent == 0 {
                let mime = UTType(filenameExtension: url.pathExtension)?.preferredMIMEType ?? "application/octet-stream"
                var headers = ["Content-Type": mime, "Accept-Ranges": "bytes", "Content-Length": String(part.end - part.start)]
                if range != nil { headers["Content-Range"] = "bytes \(part.start)-\(part.end - 1)/\(part.size)" }
                task.didReceive(HTTPURLResponse(url: url, statusCode: range == nil ? 200 : 206, httpVersion: nil, headerFields: headers)!)
            }
            try Task.checkCancellation()
            task.didReceive(part.bytes)
            sent += UInt64(part.bytes.count)
            if sent == part.end - part.start { return }
        }
    }
}
