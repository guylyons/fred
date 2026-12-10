import AppKit
import FredKit
import SwiftUI

/// Fred ▸ Settings…: the theme, background and editor font, live. The app
/// owns the values; it fills this in (`quiet`, so nothing echoes back) and
/// hears each change through `hooks`.
@MainActor
final class SettingsModel: ObservableObject {
    struct Hooks {
        var glass: (Bool) -> Void = { _ in }
        var minimap: (Bool) -> Void = { _ in }
        /// A UserDefaults key and its value; `done` when the slider is let go.
        var background: (String, Double, _ done: Bool) -> Void = { _, _, _ in }
        var chooseImage: () -> Void = {}
        var removeImage: () -> Void = {}
        var font: (String, CGFloat) -> Void = { _, _ in }
        var moreFonts: () -> Void = {}
    }

    var hooks = Hooks()
    private var quiet = false

    @Published var glass = false { didSet { if !quiet, glass != oldValue { hooks.glass(glass) } } }
    @Published var minimap = false { didSet { if !quiet, minimap != oldValue { hooks.minimap(minimap) } } }
    @Published var image: NSImage?
    @Published var opacity = 0.75
    @Published var blur = 0.0
    @Published var brightness = 0.0
    /// `Glitch.Kinds` allowed in a burst; 0 is off.
    @Published var glitch = 0 { didSet { if !quiet, glitch != oldValue { hooks.background("FredGlitchKinds", Double(glitch), true) } } }
    @Published var glitchInterval = 11.0
    @Published var glitchIntensity = 100.0
    /// The CRT: 0 off, 1 the background image, 2 the whole window.
    @Published var crt = 0 { didSet { if !quiet, crt != oldValue { hooks.background("FredCRT", Double(crt), true) } } }
    /// 0 CRT-Royale, 1 CRT-Lottes, 2 NewPixie.
    @Published var crtLook = 0 { didSet { if !quiet, crtLook != oldValue { hooks.background("FredCRTLook", Double(crtLook), true) } } }
    /// 0 aperture grille, 1 slot, 2 shadow.
    @Published var crtMask = 1 { didSet { if !quiet, crtMask != oldValue { hooks.background("FredCRTMask", Double(crtMask), true) } } }
    @Published var crtIntensity = 100.0
    @Published var crtScanline = 4.0
    @Published var crtCurve = 0.0
    @Published var family = "" {
        didSet {
            guard !quiet, family != oldValue else { return }
            styles = SettingsModel.styles(of: family)
            fontName = (styles.first { $0.style == "Regular" } ?? styles.first)?.name ?? fontName
        }
    }
    @Published var fontName = "" { didSet { if !quiet, fontName != oldValue { hooks.font(fontName, fontSize) } } }
    @Published var fontSize = 15.0 { didSet { if !quiet, fontSize != oldValue { hooks.font(fontName, fontSize) } } }
    @Published var styles: [Style] = []

    struct Style: Hashable { var name: String; var style: String }

    /// Fixed-pitch families, for the editor.
    let families: [String] = {
        let names = NSFontManager.shared.availableFontNames(with: .fixedPitchFontMask) ?? []
        return Set(names.compactMap { NSFont(name: $0, size: 12)?.familyName }).sorted()
    }()

    static func styles(of family: String) -> [Style] {
        (NSFontManager.shared.availableMembers(ofFontFamily: family) ?? []).compactMap { m in
            guard let name = m.first as? String, let style = m.dropFirst().first as? String else { return nil }
            return Style(name: name, style: style)
        }
    }

    /// The app's current values, without calling back.
    func sync(glass: Bool, minimap: Bool, image: NSImage?, font: NSFont) {
        quiet = true
        defer { quiet = false }
        let d = UserDefaults.standard
        self.glass = glass
        self.minimap = minimap
        self.image = image
        opacity = d.double(forKey: "FredOpacity")
        blur = d.double(forKey: "FredImageBlur")
        brightness = d.double(forKey: "FredImageBrightness")
        glitch = d.integer(forKey: "FredGlitchKinds")
        glitchInterval = d.double(forKey: "FredGlitchInterval")
        glitchIntensity = d.double(forKey: "FredGlitchIntensity")
        crt = d.integer(forKey: "FredCRT")
        crtLook = d.integer(forKey: "FredCRTLook")
        crtMask = d.integer(forKey: "FredCRTMask")
        crtIntensity = d.double(forKey: "FredCRTIntensity")
        crtScanline = d.double(forKey: "FredCRTScanline")
        crtCurve = d.double(forKey: "FredCRTCurve")
        family = font.familyName ?? ""
        styles = SettingsModel.styles(of: family)
        fontName = font.fontName
        fontSize = font.pointSize
    }
}

struct SettingsView: View {
    @ObservedObject var m: SettingsModel

    var body: some View {
        TabView {
            appearance.tabItem { Label("Appearance", systemImage: "paintpalette") }
            effects.tabItem { Label("Effects", systemImage: "sparkles.tv") }
            editor.tabItem { Label("Editor", systemImage: "textformat") }
        }
        .padding(.top, 8)
        .frame(width: 540, height: 560)
    }

    private var appearance: some View {
        Form {
            Section("Theme") {
                Picker("Theme", selection: $m.glass) {
                    Text("Deep Ocean").tag(false)
                    Text("Glass").tag(true)
                }
                .pickerStyle(.segmented)
                Toggle("Show minimap", isOn: $m.minimap)
            }

            Section {
                HStack(spacing: 16) {
                    thumbnail
                    VStack(alignment: .leading, spacing: 8) {
                        Button("Choose Image…") { m.hooks.chooseImage() }
                        Button("Remove", role: .destructive) { m.hooks.removeImage() }
                            .disabled(m.image == nil)
                    }
                    Spacer()
                }
                .padding(.vertical, 4)
                slider("Opacity", $m.opacity, 0...1, key: "FredOpacity") { "\(Int(($0 * 100).rounded()))%" }
                    .disabled(!m.glass && m.image == nil)
                slider("Blur", $m.blur, 0...60, key: "FredImageBlur") { "\(Int($0.rounded()))" }
                    .disabled(m.image == nil)
                slider("Brightness", $m.brightness, -0.5...0.5, key: "FredImageBrightness") { String(format: "%+.0f%%", $0 * 100) }
                    .disabled(m.image == nil)
            } header: {
                Text("Background")
            } footer: {
                Text("The picture sits behind the panes. Opacity is how much of the theme covers it, or the desktop in Glass.")
                    .font(.footnote).foregroundStyle(.secondary)
            }
        }
        .formStyle(.grouped)
    }

    /// emacs-tuned's `ns-background-glitch`: its styles, interval and intensity.
    private var effects: some View {
        Form {
            Section {
                kind("Drift out of focus", .drift)
                kind("Break up like damaged video", .hard)
                kind("Zoom in on a point", .zoom)
                kind("Whip off to the right and round", .scroll)
                slider("Every", $m.glitchInterval, 1...60, key: "FredGlitchInterval") { "\(Int($0.rounded())) s" }
                slider("Intensity", $m.glitchIntensity, 0...200, key: "FredGlitchIntensity") { "\(Int($0.rounded()))%" }
            } header: {
                Text("Background Glitch")
            } footer: {
                Text(m.image == nil
                     ? "Choose a background image in Appearance first: the glitch plays on it."
                     : "Now and then the background image glitches, mixing the kinds turned on. A change here plays one. None while Reduce Motion is on.")
                    .font(.footnote).foregroundStyle(.secondary)
            }
            .disabled(m.image == nil)
            // emacs-tuned's `ns-crt`: its target, look, mask, intensity, scanline and curvature.
            Section {
                Picker("Show", selection: $m.crt) {
                    Text("Off").tag(0)
                    Text("Background Image").tag(1)
                    Text("Whole Window").tag(2)
                }
                Group {
                    Picker("Look", selection: $m.crtLook) {
                        Text("CRT-Royale").tag(0)
                        Text("CRT-Lottes").tag(1)
                        Text("NewPixie").tag(2)
                    }
                    Picker("Mask", selection: $m.crtMask) {
                        Text("Aperture Grille").tag(0)
                        Text("Slot").tag(1)
                        Text("Shadow").tag(2)
                    }
                    slider("Intensity", $m.crtIntensity, 0...100, key: "FredCRTIntensity") { "\(Int($0.rounded()))%" }
                    slider("Scanline", $m.crtScanline, 1...16, key: "FredCRTScanline") { "\(Int($0.rounded())) pt" }
                    slider("Curvature", $m.crtCurve, 0...100, key: "FredCRTCurve") { "\(Int($0.rounded()))%" }
                        .disabled(m.crt != 1)
                }
                .disabled(m.crt == 0)
            } header: {
                Text("CRT")
            } footer: {
                Text("Scanlines and a phosphor mask, on the background image (which can bulge) or over the whole window. NewPixie's scanline rolls. The background image needs one chosen in Appearance.")
                    .font(.footnote).foregroundStyle(.secondary)
            }
        }
        .formStyle(.grouped)
    }

    private func kind(_ label: String, _ k: Glitch.Kinds) -> some View {
        Toggle(label, isOn: Binding(get: { m.glitch & k.rawValue != 0 },
                                    set: { m.glitch = $0 ? m.glitch | k.rawValue : m.glitch & ~k.rawValue }))
    }

    private var thumbnail: some View {
        RoundedRectangle(cornerRadius: 8)
            .fill(Color(nsColor: .quaternaryLabelColor))
            .overlay {
                if let image = m.image {
                    Image(nsImage: image).resizable().aspectRatio(contentMode: .fill)
                } else {
                    Image(systemName: "photo").font(.title2).foregroundStyle(.secondary)
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: 8))
            .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(.separator))
            .frame(width: 128, height: 80)
    }

    private func slider(_ label: String, _ value: Binding<Double>, _ range: ClosedRange<Double>, key: String,
                        _ text: @escaping (Double) -> String) -> some View {
        LabeledContent(label) {
            HStack {
                Slider(value: value, in: range) { editing in
                    if !editing { m.hooks.background(key, value.wrappedValue, true) }
                }
                .onChange(of: value.wrappedValue) { _, v in m.hooks.background(key, v, false) }
                Text(text(value.wrappedValue)).monospacedDigit().foregroundStyle(.secondary).frame(width: 48, alignment: .trailing)
            }
        }
    }

    private var editor: some View {
        Form {
            Section {
                Picker("Family", selection: $m.family) {
                    ForEach(m.families.contains(m.family) ? m.families : [m.family] + m.families, id: \.self) { Text($0).tag($0) }
                }
                Picker("Style", selection: $m.fontName) {
                    ForEach(m.styles, id: \.name) { Text($0.style).tag($0.name) }
                }
                LabeledContent("Size") {
                    HStack {
                        Slider(value: $m.fontSize, in: 9...36, step: 1)
                        Stepper("", value: $m.fontSize, in: 6...72, step: 1).labelsHidden()
                        Text("\(Int(m.fontSize)) pt").monospacedDigit().foregroundStyle(.secondary).frame(width: 48, alignment: .trailing)
                    }
                }
                HStack {
                    Spacer()
                    Button("More Fonts…") { m.hooks.moreFonts() }
                }
            } header: {
                Text("Font")
            } footer: {
                Text("Saved to ~/.config/fred/config.toml as font and font_size.")
                    .font(.footnote).foregroundStyle(.secondary)
            }

            Section("Preview") {
                Text("fn main() {\n    let fred = \"ed, grown up\"; // 0O 1lI {}[] => !=\n    println!(\"{fred}\");\n}")
                    .font(.custom(m.fontName, size: m.fontSize))
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(10)
                    .background(RoundedRectangle(cornerRadius: 6).fill(Color(red: 0.06, green: 0.08, blue: 0.13)))
                    .foregroundStyle(Color(red: 0.79, green: 0.81, blue: 0.86))
            }
        }
        .formStyle(.grouped)
    }
}
