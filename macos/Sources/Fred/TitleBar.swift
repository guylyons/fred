import AppKit
import FredKit

/// Nova's title bar, left of center: Fred's face, then the project folder
/// (its Finder icon, its name in a gradient, the Git branch under it).
/// Clicking the project lists recent folders and Open Folder…. The folders
/// added to the project follow it (a click removes one), then the + that adds one.
/// A right-click on any of them lists that folder's files, to open one.
final class ProjectTitle: NSView {
    private let face = PixelImage()
    private let folder = NSImageView()
    private let name = GradientLabel(labelWithString: "")
    private let branch = NSTextField(labelWithString: "")
    private let project = NSStackView()
    /// The menu to show for a click on the project.
    var projectMenu: () -> NSMenu? = { nil }
    /// The + after the folders: add a folder to the project.
    var addFolder: () -> Void = {}
    /// An added folder's "Remove Folder from Project".
    var removeFolder: (URL) -> Void = { _ in }
    private let added = NSStackView()
    private let add = Pill(title: "")
    private var folders: [URL] = []
    private var root: URL?
    /// The right-click menu of a folder's files; its `open` opens one.
    let files = FolderMenu()
    private var shown: (String?, [URL], String?) = ("-", [], "-")

    init() {
        super.init(frame: .zero)
        face.image = ProjectTitle.faceImage
        face.toolTip = "Fred"
        folder.imageScaling = .scaleProportionallyUpOrDown
        name.font = .systemFont(ofSize: 13, weight: .semibold)
        name.textColor = .labelColor
        name.lineBreakMode = .byTruncatingMiddle
        branch.font = .systemFont(ofSize: 11)
        branch.textColor = .secondaryLabelColor
        branch.lineBreakMode = .byTruncatingTail
        let lines = NSStackView(views: [name, branch])
        lines.orientation = .vertical
        lines.alignment = .leading
        lines.spacing = 0
        project.setViews([folder, lines], in: .leading)
        project.spacing = 6
        added.spacing = 12
        add.image = NSImage(systemSymbolName: "plus", accessibilityDescription: "Add Folder to Project")
        add.toolTip = "Add Folder to Project…"
        add.square = true
        add.pointSize = 14
        add.weight = .bold
        add.onClick = { [unowned self] in self.addFolder() }
        add.setAccessibilityRole(.button)
        add.setAccessibilityLabel("Add Folder to Project")
        let row = NSStackView(views: [face, project, added, add])
        row.spacing = 12
        row.translatesAutoresizingMaskIntoConstraints = false
        addSubview(row)
        NSLayoutConstraint.activate([
            face.widthAnchor.constraint(equalToConstant: 22),
            face.heightAnchor.constraint(equalToConstant: 26),
            folder.widthAnchor.constraint(equalToConstant: 22),
            folder.heightAnchor.constraint(equalToConstant: 22),
            name.widthAnchor.constraint(lessThanOrEqualToConstant: 260),
            row.leadingAnchor.constraint(equalTo: leadingAnchor),
            row.trailingAnchor.constraint(equalTo: trailingAnchor),
            row.centerYAnchor.constraint(equalTo: centerYAnchor),
            heightAnchor.constraint(equalToConstant: 36),
        ])
        update(project: nil, branch: nil)
    }

    required init?(coder: NSCoder) { fatalError() }

    /// The project folder (nil: none open yet), the folders added to it and
    /// the active window's branch.
    func update(project url: URL?, folders: [URL] = [], branch b: String?) {
        guard shown != (url?.path, folders, b) else { return }
        shown = (url?.path, folders, b)
        root = url
        self.folders = folders
        added.setViews(folders.map { f in
            let icon = NSImageView(image: NSWorkspace.shared.icon(forFile: f.path))
            icon.imageScaling = .scaleProportionallyUpOrDown
            icon.widthAnchor.constraint(equalToConstant: 22).isActive = true
            icon.heightAnchor.constraint(equalToConstant: 22).isActive = true
            let label = GradientLabel(labelWithString: f.lastPathComponent)
            label.font = name.font
            label.textColor = .labelColor
            label.lineBreakMode = .byTruncatingMiddle
            label.widthAnchor.constraint(lessThanOrEqualToConstant: 160).isActive = true
            let chip = NSStackView(views: [icon, label])
            chip.spacing = 6
            chip.toolTip = f.path
            return chip
        }, in: .leading)
        added.isHidden = folders.isEmpty
        name.stringValue = url?.lastPathComponent ?? "No Folder Open"
        folder.image = url.map { NSWorkspace.shared.icon(forFile: $0.path) }
            ?? NSImage(systemSymbolName: "folder", accessibilityDescription: nil)
        branch.stringValue = b ?? ""
        branch.isHidden = b == nil
        toolTip = url?.path
    }

    override func mouseDown(with e: NSEvent) {
        let p = added.convert(e.locationInWindow, from: nil)
        if let i = added.arrangedSubviews.firstIndex(where: { $0.frame.insetBy(dx: -4, dy: -4).contains(p) }) {
            let m = NSMenu()
            let item = m.addItem(withTitle: "Remove Folder from Project", action: #selector(remove(_:)), keyEquivalent: "")
            item.target = self
            item.representedObject = folders[i]
            let at = added.arrangedSubviews[i].frame
            m.popUp(positioning: nil, at: NSPoint(x: at.minX, y: at.minY - 4), in: added)
            return
        }
        guard project.frame.insetBy(dx: -4, dy: -4).contains(convert(e.locationInWindow, from: nil)),
              let m = projectMenu() else { return super.mouseDown(with: e) }
        m.popUp(positioning: nil, at: NSPoint(x: project.frame.minX, y: project.frame.minY - 4), in: self)
    }

    /// A right-click (or Control-click) on a folder: its files, as menus.
    override func menu(for e: NSEvent) -> NSMenu? {
        let p = added.convert(e.locationInWindow, from: nil)
        let i = added.arrangedSubviews.firstIndex(where: { $0.frame.insetBy(dx: -4, dy: -4).contains(p) })
        let onProject = project.frame.insetBy(dx: -4, dy: -4).contains(convert(e.locationInWindow, from: nil))
        guard let dir = i.map({ folders[$0] }) ?? (onProject ? root : nil) else { return nil }
        let m = files.menu(dir: dir.path)
        m.addItem(.separator())
        for (title, action) in [("Reveal in Finder", #selector(reveal(_:)))] + (i == nil ? [] : [("Remove Folder from Project", #selector(remove(_:)))]) {
            let item = m.addItem(withTitle: title, action: action, keyEquivalent: "")
            item.target = self
            item.representedObject = dir
        }
        return m
    }

    @objc private func reveal(_ item: NSMenuItem) {
        if let url = item.representedObject as? URL { NSWorkspace.shared.activateFileViewerSelecting([url]) }
    }

    @objc private func remove(_ item: NSMenuItem) {
        if let url = item.representedObject as? URL { removeFolder(url) }
    }

    /// `dr-fred-head.png`: in the app's Resources, else the checkout's docs
    /// (a `swift run` build); else the app icon.
    static let faceImage: NSImage? = {
        let dev = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .appendingPathComponent("../../../docs/dr-fred-head.png").standardizedFileURL
        let url = Bundle.main.url(forResource: "dr-fred-head", withExtension: "png") ?? dev
        return NSImage(contentsOf: url) ?? NSApp.applicationIconImage
    }()
}

/// A label whose glyphs are filled with a pink → violet → sky gradient.
/// The text is drawn normally (so truncation and layout are NSTextField's),
/// then the gradient is composited `sourceIn`, keeping only the glyphs.
private final class GradientLabel: NSTextField {
    static let gradient = NSGradient(colors: [
        NSColor(srgbRed: 1.00, green: 0.43, blue: 0.70, alpha: 1),
        NSColor(srgbRed: 0.66, green: 0.55, blue: 0.98, alpha: 1),
        NSColor(srgbRed: 0.38, green: 0.78, blue: 0.98, alpha: 1),
    ])!

    override func draw(_ r: NSRect) {
        guard let cg = NSGraphicsContext.current?.cgContext else { return super.draw(r) }
        cg.beginTransparencyLayer(auxiliaryInfo: nil)
        super.draw(r)
        cg.setBlendMode(.sourceIn)
        // Span the gradient over the text itself, not the (wider) field.
        let w = min(bounds.width, attributedStringValue.size().width + 4)
        GradientLabel.gradient.draw(in: NSRect(x: 0, y: 0, width: max(w, 1), height: bounds.height),
                                    angle: 0)
        cg.endTransparencyLayer()
    }
}

/// Pixel art, scaled up without smoothing and kept in proportion.
private final class PixelImage: NSView {
    var image: NSImage? { didSet { needsDisplay = true } }
    override func draw(_ r: NSRect) {
        guard let image, image.size.width > 0, image.size.height > 0 else { return }
        let s = min(bounds.width / image.size.width, bounds.height / image.size.height)
        let size = NSSize(width: image.size.width * s, height: image.size.height * s)
        NSGraphicsContext.current?.imageInterpolation = .none
        image.draw(in: NSRect(x: bounds.midX - size.width / 2, y: bounds.midY - size.height / 2,
                              width: size.width, height: size.height))
    }
}
