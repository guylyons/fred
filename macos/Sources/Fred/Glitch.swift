import AppKit
import FredKit
import MetalKit

/// emacs-tuned's effects on the background picture: glitch bursts
/// (`ns-background-glitch`: now and then it drifts out of focus, breaks up
/// like damaged video, pushes in on a point, or whips off to the right and
/// round) and a CRT (`ns-crt`: scanlines, a phosphor mask, curvature).
/// Hidden while neither shows, when the still picture under it does.
/// Fred ▸ Settings… ▸ Effects sets them.
final class GlitchView: NSView {
    /// The picture as `EditorBackground` draws it under this view.
    var image: NSImage? { didSet { texture = nil; refresh() } }

    /// The CRT's glass over the whole window (`ns-crt`'s `:target frame`):
    /// no picture, only what to multiply the window by.
    private let pane: Bool
    private let metal = CAMetalLayer()
    private let device = MTLCreateSystemDefaultDevice()
    private lazy var queue = device?.makeCommandQueue()
    private lazy var pipeline: MTLRenderPipelineState? = {
        guard let device, let lib = try? device.makeLibrary(source: Self.shader, options: nil) else { return nil }
        let d = MTLRenderPipelineDescriptor()
        d.vertexFunction = lib.makeFunction(name: "vmain")
        d.fragmentFunction = lib.makeFunction(name: pane ? "fglass" : "fmain")
        d.colorAttachments[0].pixelFormat = metal.pixelFormat
        return try? device.makeRenderPipelineState(descriptor: d)
    }()
    private var texture: MTLTexture?
    /// The glitch: the rest before a burst, then its frames.
    private var timer: Timer?
    /// NewPixie's scanline rolls.
    private var roll: Timer?
    private var burst: Glitch.Burst?
    private var began = 0.0
    /// The CRT at rest; `crt` 0 without one.
    private var look = Glitch.Uniforms()

    init(pane: Bool = false) {
        self.pane = pane
        super.init(frame: .zero)
        metal.device = device
        metal.pixelFormat = .bgra8Unorm
        metal.isOpaque = false
        if pane { metal.compositingFilter = "multiplyBlendMode" }
        layer = metal
        wantsLayer = true
        isHidden = true
    }

    required init?(coder: NSCoder) { fatalError() }

    override func hitTest(_ p: NSPoint) -> NSView? { nil }

    private var kinds: Glitch.Kinds { pane ? [] : Glitch.Kinds(rawValue: UserDefaults.standard.integer(forKey: "FredGlitchKinds")) }
    /// A CRT stays up, where a glitch shows only during its bursts.
    private var steady: Bool { look.crt > 0 && (pane || image != nil) }
    /// Nothing moves with Reduce Motion on, or while the window can't be seen.
    private var still: Bool {
        window?.occlusionState.contains(.visible) != true || NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
    }

    private func every(_ seconds: Double, repeats: Bool = true, _ run: @escaping @MainActor (GlitchView) -> Void) -> Timer {
        let t = Timer(timeInterval: seconds, repeats: repeats) { [weak self] _ in
            MainActor.assumeIsolated { if let self { run(self) } }
        }
        RunLoop.main.add(t, forMode: .common) // they go on while a slider or menu tracks
        return t
    }

    /// The picture or a CRT setting changed: the look at rest, redrawn.
    func refresh() {
        let d = UserDefaults.standard
        look = Glitch.Uniforms()
        if d.integer(forKey: "FredCRT") == (pane ? 2 : 1) {
            look.crt = Float(d.double(forKey: "FredCRTIntensity") / 100)
            look.pitch = Float(max(1, d.double(forKey: "FredCRTScanline")))
            look.mask = Float(d.integer(forKey: "FredCRTMask"))
            // The picture bulges; the window's text stays where the mouse finds it.
            look.curve = pane ? 0 : Float(d.double(forKey: "FredCRTCurve") / 200)
            look.kind = Float(d.integer(forKey: "FredCRTLook"))
        }
        roll?.invalidate()
        roll = steady && look.kind == 2 ? every(1.0 / 30) { if $0.burst == nil, !$0.still { $0.draw() } } : nil
        schedule()
    }

    /// Back to the look at rest until the next burst: the interval, unevenly.
    private func schedule() {
        timer?.invalidate()
        timer = nil
        burst = nil
        isHidden = !(steady && draw())
        guard !pane, image != nil, !kinds.isEmpty else { return }
        let interval = max(1, UserDefaults.standard.double(forKey: "FredGlitchInterval"))
        timer = every(interval * (0.45 + .random(in: 0..<1) * 1.1), repeats: false) { $0.play() }
    }

    /// A burst, now (Settings plays one as a setting is let go).
    func play() {
        guard !pane, image != nil, !kinds.isEmpty, !still else { return schedule() }
        burst = Glitch.Burst(kinds: kinds, intensity: UserDefaults.standard.double(forKey: "FredGlitchIntensity") / 100)
        began = CACurrentMediaTime()
        timer?.invalidate()
        timer = every(1.0 / 60) { $0.tick() }
    }

    private func tick() {
        // The last frames have settled back to the look at rest: no clean frame is needed.
        guard let b = burst, CACurrentMediaTime() - began < b.end, !still, draw() else { return schedule() }
        isHidden = false
    }

    override func setFrameSize(_ size: NSSize) {
        super.setFrameSize(size)
        if steady { isHidden = !draw() }
    }

    override func viewDidMoveToWindow() { if steady { isHidden = !draw() } }
    override func viewDidChangeBackingProperties() { if steady { isHidden = !draw() } }

    /// One frame: the look at rest, with the burst's frame if one plays.
    @discardableResult
    private func draw() -> Bool {
        guard let window, bounds.width >= 1, bounds.height >= 1, let pipeline, pane || load() else { return false }
        let scale = window.backingScaleFactor
        let size = CGSize(width: (bounds.width * scale).rounded(), height: (bounds.height * scale).rounded())
        metal.contentsScale = scale
        if metal.drawableSize != size { metal.drawableSize = size }
        var u = look
        u.size = SIMD2(Float(size.width), Float(size.height))
        u.pitch *= Float(scale)
        u.time = Float(fmod(CACurrentMediaTime(), 4096))
        if let texture {
            // The picture fills the view, cropped: `EditorBackground.draw`.
            let fill = max(size.width / CGFloat(texture.width), size.height / CGFloat(texture.height))
            u.scale = SIMD2(Float(size.width / (CGFloat(texture.width) * fill)), Float(size.height / (CGFloat(texture.height) * fill)))
            // The mip level whose texels are a pixel wide, or for a CRT half a
            // scanline, since a scanline shows one row of the picture.
            u.lod = Float(max(0, log2((u.crt > 0 && u.kind != 2 ? CGFloat(u.pitch) : 1) / fill)))
        }
        if var b = burst {
            b.frame(at: CACurrentMediaTime() - began, &u)
            burst = b
        }
        guard let drawable = metal.nextDrawable(), let commands = queue?.makeCommandBuffer() else { return false }
        let pass = MTLRenderPassDescriptor()
        pass.colorAttachments[0].texture = drawable.texture
        pass.colorAttachments[0].loadAction = .dontCare
        pass.colorAttachments[0].storeAction = .store
        guard let e = commands.makeRenderCommandEncoder(descriptor: pass) else { return false }
        e.setRenderPipelineState(pipeline)
        e.setFragmentBytes(&u, length: MemoryLayout<Glitch.Uniforms>.stride, index: 0)
        if let texture { e.setFragmentTexture(texture, index: 0) }
        e.drawPrimitives(type: .triangle, vertexStart: 0, vertexCount: 3)
        e.endEncoding()
        commands.present(drawable)
        commands.commit()
        return true
    }

    /// The picture as a mipmapped texture, made for the first frame after it changes.
    private func load() -> Bool {
        if texture != nil { return true }
        guard let device, let cg = image?.cgImage(forProposedRect: nil, context: nil, hints: nil) else { return false }
        // Not sRGB-decoded: the layer takes the picture's color space and its values as they are.
        texture = try? MTKTextureLoader(device: device).newTexture(cgImage: cg, options: [.generateMipmaps: true, .SRGB: false])
        metal.colorspace = cg.colorSpace
        return texture != nil
    }

    /// emacs-tuned's `effect_shader` (src/nsterm.m) as it stands, less the
    /// snow and scramble: `picture` is the glitch; `fmain` shows it as
    /// CRT-Royale, `lottes` or `newpixie` would; `fglass` is the CRT's pane.
    private static let shader = """
    #include <metal_stdlib>
    using namespace metal;
    struct V { float4 pos [[position]]; float2 uv; };
    struct U { float2 size, scale;
               float time, seed, focus, split, tear, blocks, noise, lod;
               float crt, pitch, mask, curve, zoom, scroll, kind, pad;
               float2 centre; };
    constexpr sampler s (filter::linear, mip_filter::linear,
                         s_address::repeat, t_address::clamp_to_edge);
    static float hash (float a, float b, float c)
    {
      uint3 v = uint3 (int3 (float3 (a, b, c))) * 1664525u + 1013904223u;
      v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y;
      v ^= v >> 16u;
      v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y;
      return float (v.x) / 4294967296.0;
    }
    vertex V vmain (uint id [[vertex_id]])
    {
      float2 p = float2 ((id << 1) & 2, id & 2);
      V v;
      v.pos = float4 (p * 2.0 - 1.0, 0.0, 1.0);
      v.uv = float2 (p.x, 1.0 - p.y);
      return v;
    }
    static float4 picture (float2 uv0, constant U &u, texture2d<float> tex)
    {
      float2 px = uv0 * u.size;
      float2 uv = u.centre + (uv0 - u.centre) / (1.0 + u.zoom);
      float band = floor (uv.y * mix (6.0, 40.0, hash (u.seed, 1, 0))
                          + hash (u.seed, 2, 0));
      if (hash (band, u.seed, 3) < u.tear * 0.4)
        uv.x += (hash (band, u.seed, 4) - 0.5) * 0.2 * u.tear;
      float line = floor (px.y / 3.0);
      if (hash (line, u.seed, 5) < u.tear * 0.03)
        uv.x += (hash (line, u.seed, 6) - 0.5) * 0.5;
      bool slip = uv0.y > hash (u.seed, 7, 0)
                  && hash (u.seed, 8, 0) < u.blocks * 0.6;
      if (slip)
        uv.x += (hash (u.seed, 9, 0) - 0.5) * 0.3;
      float2 blk = floor (px / floor (mix (16.0, 64.0, hash (u.seed, 10, 0))));
      float br = hash (blk.x, blk.y, u.seed);
      bool corrupt = br < u.blocks * 0.15;
      if (corrupt)
        {
          uv += (float2 (hash (blk.x, blk.y, u.seed + 1),
                         hash (blk.x, blk.y, u.seed + 2)) - 0.5) * 0.4;
          if (br < u.blocks * 0.07)
            uv = (floor (uv * u.size / 8.0) + 0.5) * 8.0 / u.size;
        }
      float2 tuv = (uv - 0.5) * u.scale + 0.5, texel = u.scale / u.size;
      tuv.x -= u.scroll;
      float2 ca = (float2 (1.0, 0.2) * 12.0 * texel
                   + (uv - 0.5) * 0.015 * u.scale) * u.split;
      float radius = u.focus * 16.0;
      float3 c = 0.0;
      float a = 0.0;
      if (radius < 0.5)
        {
          float4 g = tex.sample (s, tuv, level (u.lod));
          c = float3 (tex.sample (s, tuv + ca, level (u.lod)).r, g.g,
                      tex.sample (s, tuv - ca, level (u.lod)).b);
          a = g.a;
        }
      else
        {
          float lod = u.lod + log2 (radius / 4.0 + 1.0), w = 0.0;
          float rot = hash (px.x, px.y, 11) * 6.2832;
          for (int i = 0; i < 16; i++)
            {
              float th = i * 2.39996 + rot;
              float2 o = float2 (cos (th), sin (th))
                         * sqrt ((i + 0.5) / 16.0) * radius * texel;
              float4 g = tex.sample (s, tuv + o, level (lod));
              float3 t = float3 (tex.sample (s, tuv + o + ca, level (lod)).r, g.g,
                                 tex.sample (s, tuv + o - ca, level (lod)).b);
              float k = 1.0 + pow (dot (t, float3 (0.299, 0.587, 0.114)), 4.0)
                              * 6.0 * u.focus;
              c += t * k;
              a += g.a * k;
              w += k;
            }
          c /= w;
          a /= w;
        }
      if (corrupt && br < u.blocks * 0.1)
        c = floor (c * 4.0 + 0.5) / 4.0;
      if (corrupt && br < u.blocks * 0.04)
        c = c.gbr;
      if (slip)
        c = c.bgr;
      c *= 1.0 - u.noise * (fmod (floor (px.y), 3.0) < 1.0 ? 0.1 : 0.0);
      c += (hash (px.x, px.y, floor (u.time * 60.0)) - 0.5) * u.noise * 0.1;
      return float4 (clamp (c, 0.0, a), a);
    }
    static float3 beam (float dist, float3 col, float ph)
    {
      float3 sigma = 0.02 + 0.28 * pow (col, float3 (1.0 / 3.0));
      float3 beta = 2.0 + 2.0 * pow (col, float3 (0.25));
      float3 alpha = 1.41421356 * sigma, x = 1.0 / beta, w = 0.0;
      float3 g = 1.0 + x * (-0.5748646 + x * (0.9512363 + x * (-0.6998588
                 + x * (0.4245549 - x * 0.1010678))));
      for (int i = -1; i <= 1; i++)
        w += exp (-pow (abs (dist + i * ph / 3.0) / alpha, beta));
      return col * 0.5 / (alpha * g) * w / 3.0;
    }
    static float3 mask (float2 px, constant U &u)
    {
      float w = max (1.0, floor (u.pitch / 4.5 + 0.5));
      float x = px.x, row = floor (px.y / w);
      if (u.mask == 2.0)
        x += fmod (floor (row / 2.0), 2.0) * 1.5 * w;
      float col = floor (x / w);
      float3 m = select (float3 (0.1), float3 (1.0),
                         float3 (fmod (col, 3.0)) == float3 (0.0, 1.0, 2.0));
      if (u.mask == 1.0
          && fmod (row + 3.0 * fmod (floor (col / 3.0), 2.0), 6.0) < 1.0)
        m *= 0.1;
      return m;
    }
    static float border (float2 uv, constant U &u)
    {
      float2 e = min (uv, 1.0 - uv) * u.size / min (u.size.x, u.size.y);
      float pen = length (max (0.015 - e, 0.0)) / 0.015;
      return min (pow (max (1.0 - pen, 0.0), 2.0) * 2.5, 1.0);
    }
    static float3 lfetch (float2 pos, float2 off, float2 src, constant U &u,
                          texture2d<float> tex)
    {
      float3 c = picture ((floor (pos * src + off) + 0.5) / src, u, tex).rgb;
      return select (pow ((c + 0.055) / 1.055, 2.4), c / 12.92, c <= 0.04045);
    }
    static float lgaus (float x, float scale) { return exp2 (scale * x * x); }
    static float3 lhorz (float2 pos, float row, int n, float hard, float2 src,
                         constant U &u, texture2d<float> tex)
    {
      float dst = 0.5 - fract (pos.x * src.x), w = 0.0;
      float3 c = 0.0;
      for (int i = -n; i <= n; i++)
        {
          float k = lgaus (dst + i, hard);
          c += lfetch (pos, float2 (i, row), src, u, tex) * k;
          w += k;
        }
      return c / w;
    }
    static float3 lmask (float2 px, float type)
    {
      float x = px.x;
      if (type == 3.0)
        x += px.y * 3.0;
      float t = fract (x / (type == 3.0 ? 6.0 : 3.0));
      float3 m = 0.5;
      m[t < 0.333 ? 0 : t < 0.666 ? 1 : 2] = 1.5;
      if (type == 1.0)
        m *= fract ((px.y + (fract (px.x / 6.0) < 0.5 ? 1.0 : 0.0)) * 0.5) < 0.5
             ? 0.5 : 1.5;
      return m;
    }
    static float lmasktype (constant U &u)
    {
      return u.mask == 0.0 ? 2.0 : u.mask == 2.0 ? 3.0 : 1.0;
    }
    static float4 lottes (float2 uv0, constant U &u, texture2d<float> tex)
    {
      float2 p = uv0 * 2.0 - 1.0;
      p *= 1.0 + p.yx * p.yx * float2 (0.031, 0.041) * u.curve * 8.0;
      float2 pos = p * 0.5 + 0.5;
      if (any (pos != saturate (pos)))
        return float4 (0.0, 0.0, 0.0, 1.0);
      float2 src = u.size / u.pitch;
      float dy = 0.5 - fract (pos.y * src.y);
      float3 c = 0.0, b = 0.0;
      for (int j = -1; j <= 1; j++)
        c += lhorz (pos, j, j ? 1 : 2, -3.0, src, u, tex) * lgaus (dy + j, -8.0);
      for (int j = -2; j <= 2; j++)
        b += lhorz (pos, j, abs (j) == 2 ? 2 : 3, abs (j) == 2 ? -3.0 : -1.5,
                    src, u, tex) * lgaus (dy + j, -2.0);
      c = (c + b * 0.15) * lmask (uv0 * u.size, lmasktype (u));
      float4 flat = picture (pos, u, tex);
      c = select (1.055 * pow (c, 0.41666) - 0.055, c * 12.92, c < 0.0031308);
      c = mix (flat.rgb, c, u.crt);
      return float4 (clamp (c, 0.0, flat.a), flat.a);
    }
    static float3 psample (float2 tc, constant U &u, texture2d<float> tex)
    {
      tc = tc * float2 (1.025, 0.92) + float2 (-0.0125, 0.04);
      return pow (picture (float2 (tc.x, 1.0 - tc.y), u, tex).rgb, 2.2) * 1.25;
    }
    static float3 pghost (float2 tc, constant U &u, texture2d<float> tex)
    {
      tc = tc * float2 (1.025, 0.92) + float2 (-0.0125, 0.04);
      tc = (float2 (tc.x, 1.0 - tc.y) - 0.5) * u.scale + 0.5;
      return pow (tex.sample (s, tc, level (u.lod + 3.0)).rgb, 2.2) * 1.25;
    }
    static float2 pcurve (float2 uv, float k)
    {
      uv = (uv - 0.5) * float2 (0.925, 1.095) * k;
      uv.x *= 1.0 + pow (abs (uv.y) / 4.0, 2.0);
      uv.y *= 1.0 + pow (abs (uv.x) / 3.0, 2.0);
      return (uv / k + 0.5) * 0.92 + 0.04;
    }
    static float prand (float2 co)
    {
      return fract (sin (dot (co, float2 (12.9898, 78.233))) * 43758.5453);
    }
    static float4 newpixie (float2 uv0, constant U &u, texture2d<float> tex)
    {
      float2 uv = float2 (uv0.x, 1.0 - uv0.y), px = uv * u.size;
      float fr = fmod (floor (u.time * 60.0), 640.0), f = 6.2832 / u.pitch;
      float2 cu = mix (pcurve (uv, max (u.curve * 8.0, 0.0001)), uv, 0.4);
      float2 sc = cu * 1.101 - 0.0505 + float2 (0.003, -0.001);
      float x = sin (px.y * f) / u.size.x * 0.25;
      float3 col = float3 (psample (float2 (x + sc.x + 0.0009, sc.y + 0.0009), u, tex).r,
                           psample (float2 (x + sc.x, sc.y - 0.0011), u, tex).g,
                           psample (float2 (x + sc.x - 0.0015, sc.y), u, tex).b)
                   + 0.02;
      float i = saturate (dot (col, float3 (0.299, 0.587, 0.114)));
      i = i * i * 0.85 + 0.15;
      float3 r = pghost (float2 (x - 0.014, -0.027) * 0.85
                         + 0.007 * float2 (0.35 * sin (1.0 / 7.0 + 15.0 * cu.y + 0.9 * fr),
                                           0.35 * sin (2.0 / 7.0 + 10.0 * cu.y + 1.37 * fr))
                         + sc + 0.001, u, tex) * float3 (0.5, 0.25, 0.25);
      float3 g = pghost (float2 (x - 0.019, -0.020) * 0.85
                         + 0.007 * float2 (0.35 * cos (1.0 / 9.0 + 15.0 * cu.y + 0.5 * fr),
                                           0.35 * sin (2.0 / 9.0 + 10.0 * cu.y + 1.5 * fr))
                         + sc + float2 (0.0, -0.002), u, tex) * float3 (0.25, 0.5, 0.25);
      float3 b = pghost (float2 (x - 0.017, -0.003) * 0.85
                         + 0.007 * float2 (0.35 * sin (2.0 / 3.0 + 15.0 * cu.y + 0.7 * fr),
                                           0.35 * cos (2.0 / 3.0 + 10.0 * cu.y + 1.63 * fr))
                         + sc + float2 (-0.002, 0.0), u, tex) * float3 (0.25, 0.25, 0.5);
      col += 0.15 * (1.0 - 0.299) * pow (saturate (3.0 * r), 2.0) * i;
      col += 0.15 * (1.0 - 0.587) * pow (saturate (3.0 * g), 2.0) * i;
      col += 0.15 * (1.0 - 0.114) * pow (saturate (3.0 * b), 2.0) * i;
      col *= float3 (0.95, 1.05, 0.95);
      col = clamp (col * 1.3 + 0.75 * col * col + 1.25 * pow (col, 5.0), 0.0, 10.0);
      col *= 1.3 * sqrt (0.01 + 16.0 * cu.x * cu.y * (1.0 - cu.x) * (1.0 - cu.y));
      col *= pow (saturate (0.35 + 0.18 * sin (-16.99 * u.time - cu.y * u.size.y * f)),
                  0.9);
      col *= 1.0 - 0.23 * saturate (fmod (px.x, 3.0) / 2.0);
      float3 xx = max (col - 0.004, 0.0);
      col = xx * (6.2 * xx + 0.5) / (xx * (6.2 * xx + 1.7) + 0.06);
      float2 seed = cu * u.size;
      col -= 0.015 * pow (float3 (prand (seed + fr), prand (seed + fr * 2.0),
                                  prand (seed + fr * 3.0)), 1.5);
      col *= 1.0 - 0.004 * (sin (-15.93 * u.time + cu.y * 2.0) * 0.5 + 0.5);
      float4 flat = picture (uv0, u, tex);
      col = mix (flat.rgb, col, u.crt);
      return float4 (clamp (col, 0.0, flat.a), flat.a);
    }
    fragment float4 fmain (V in [[stage_in]], constant U &u [[buffer (0)]],
                           texture2d<float> tex [[texture (0)]])
    {
      if (u.crt <= 0.0)
        return picture (in.uv, u, tex);
      if (u.kind == 1.0)
        return lottes (in.uv, u, tex);
      if (u.kind == 2.0)
        return newpixie (in.uv, u, tex);
      float2 d = in.uv - 0.5;
      float2 uv = 0.5 + d * (1.0 + u.curve * dot (d, d)) / (1.0 + u.curve * 0.25);
      if (any (uv != saturate (uv)))
        return float4 (0.0, 0.0, 0.0, 1.0);
      float rows = u.size.y / u.pitch, y = uv.y * rows - 0.5, k = floor (y);
      float ph = 1.0 / u.pitch;
      float4 p0 = picture (float2 (uv.x, (k + 0.5) / rows), u, tex);
      float4 p1 = picture (float2 (uv.x, (k + 1.5) / rows), u, tex);
      float3 c0 = pow (p0.rgb, float3 (2.5)), c1 = pow (p1.rgb, float3 (2.5));
      float3 c = mix (mix (c0, c1, y - k),
                      beam (y - k, c0, ph) + beam (y - k - 1.0, c1, ph), u.crt);
      float lit = u.mask == 1.0 ? 5.0 / 18.0 : 1.0 / 3.0;
      float n = u.mask == 1.0 ? 0.34 : 0.4;
      float hi = mix (1.0, 1.0 / n, u.crt), lo = mix (1.0, 0.1 / n, u.crt);
      float3 bloom = 0.0;
      for (int i = 0; i < 4; i++)
        {
          float t = (i + 0.5) / 4.0;
          float3 b = mix (mix (c0, c1, t),
                          beam (t, c0, ph) + beam (t - 1.0, c1, ph), u.crt);
          bloom += (lit * max (b * hi - 1.0, 0.0)
                    + (1.0 - lit) * max (b * lo - 1.0, 0.0)) / 4.0;
        }
      c *= mix (float3 (1.0), mask (in.uv * u.size, u) / n, u.crt);
      c = min (c, 1.0) + bloom;
      float3 glow = tex.sample (s, (uv - 0.5) * u.scale + 0.5,
                                level (u.lod + 4.0)).rgb;
      c = mix (c, pow (glow, float3 (2.5)), 0.075 * u.crt);
      c *= border (uv, u);
      float a = max (p0.a, p1.a);
      c = pow (c, float3 (1.0 / mix (2.5, 2.2, u.crt)));
      return float4 (clamp (c, 0.0, a), a);
    }
    fragment float4 fglass (V in [[stage_in]], constant U &u [[buffer (0)]])
    {
      float2 px = in.uv * u.size;
      if (u.kind == 1.0)
        {
          float dy = 0.5 - fract (px.y / u.pitch), line = 0.0;
          for (int j = -1; j <= 1; j++)
            line += lgaus (dy + j, -8.0);
          return float4 (mix (float3 (1.0), lmask (px, lmasktype (u)) / 1.5,
                              0.3 * u.crt)
                         * mix (1.0, min (line, 1.0), 0.45 * u.crt), 1.0);
        }
      if (u.kind == 2.0)
        {
          float f = 6.2832 / u.pitch, y = 1.0 - in.uv.y;
          float line = pow (saturate (0.35 + 0.18 * sin (-16.99 * u.time
                                                         - y * u.size.y * f)),
                            0.9) / 0.53;
          float vig = 1.3 * sqrt (0.01 + 16.0 * in.uv.x * in.uv.y
                                         * (1.0 - in.uv.x) * (1.0 - in.uv.y));
          return float4 (float3 (mix (1.0, line, 0.45 * u.crt)
                                 * mix (1.0, 1.0 - 0.23 * saturate (fmod (px.x, 3.0)
                                                                    / 2.0), u.crt)
                                 * mix (1.0, min (vig, 1.0), u.crt)), 1.0);
        }
      float y = px.y / u.pitch - 0.5, k = floor (y), ph = 1.0 / u.pitch;
      float3 grey = float3 (0.5);
      float line = (beam (y - k, grey, ph) + beam (y - k - 1.0, grey, ph)).g
                   / beam (0.0, grey, ph).g;
      float3 m = mix (float3 (1.0), mask (px, u), 0.3 * u.crt)
                 * mix (1.0, min (line, 1.0), 0.45 * u.crt);
      return float4 (m, 1.0);
    }
    """
}
