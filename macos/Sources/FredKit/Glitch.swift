import Foundation

/// The background picture's glitch bursts, ported from emacs-tuned's
/// `ns-background-glitch` (src/nsterm.m `glitch_part`, `-burst`): the
/// shader's uniforms and the timeline that drives them. The app's
/// `GlitchView` draws them.
public enum Glitch {
    public struct Kinds: OptionSet, Sendable {
        public let rawValue: Int
        public init(rawValue: Int) { self.rawValue = rawValue }
        /// Out of focus and back.
        public static let drift = Kinds(rawValue: 1)
        /// Broken frames that hold and jump like a failing decoder's.
        public static let hard = Kinds(rawValue: 2)
        /// In on some point of the picture and out again.
        public static let zoom = Kinds(rawValue: 4)
        /// Breaks up, whips off to the right, comes round and stops dead.
        public static let scroll = Kinds(rawValue: 8)
        public static let all: Kinds = [.drift, .hard, .zoom, .scroll]
    }

    /// The shader's `U`, field for field (88 bytes). `crt` to `curve` and
    /// `kind` are the CRT's look (`ns-crt`); the rest a glitch burst's.
    public struct Uniforms {
        public var size = SIMD2<Float>(0, 0), scale = SIMD2<Float>(1, 1)
        public var time: Float = 0, seed: Float = 0, focus: Float = 0, split: Float = 0
        public var tear: Float = 0, blocks: Float = 0, noise: Float = 0, lod: Float = 0
        public var crt: Float = 0, pitch: Float = 1, mask: Float = 0, curve: Float = 0
        public var zoom: Float = 0, scroll: Float = 0, kind: Float = 0, pad: Float = 0
        public var centre = SIMD2<Float>(0.5, 0.5)
        public init() {}
    }

    /// One kind within a burst: it begins `start` seconds in and runs `len`
    /// seconds, then `settle` more while it recovers. A broken frame holds
    /// until `hold`, showing `tear`, `blocks`, `split` and `focus` drawn with `seed`.
    public struct Part {
        public var kind: Kinds
        public var start = 0.0, len = 0.0, settle = 0.0
        var hold = 0.0, reach = 0.0, depth = 0.0, flick = -1.0, chroma = 0.0, lead = 0.0, widths = 0.0
        var seed: Float = 0, tear: Float = 0, blocks: Float = 0, split: Float = 0, focus: Float = 0

        /// Break up afresh once the frame has held long enough, at strength `e`.
        mutating func breakUp(_ t: Double, _ e: Double, _ u: inout Uniforms, _ rng: () -> Double) {
            if t >= hold {
                let clean = rng() < 0.25
                hold = t + Double(1 + Int(rng() * 5)) / 60
                seed = Float(Int(rng() * 65536))
                tear = clean ? 0 : Float(e * rng())
                blocks = clean || rng() < 0.4 ? 0 : Float(e * rng())
                split = Float(e * (clean ? 0.15 : 0.3 + 0.7 * rng()))
                // Now and then the lens loses the picture for a frame.
                focus = rng() < 0.15 ? Float(e * 0.6) : 0
            }
            u.seed = seed
            u.tear = max(u.tear, tear)
            u.blocks = max(u.blocks, blocks)
            u.split = max(u.split, split)
            u.focus = max(u.focus, focus)
            u.noise = max(u.noise, Float(e))
        }

        /// Lay this part, `t` seconds into it, onto `u`.
        mutating func lay(_ t: Double, _ intensity: Double, _ u: inout Uniforms, _ rng: () -> Double) {
            switch kind {
            case .zoom:
                // In quickly, a slow creep closer, out quickly.
                let q = t / len
                var a = min(q / 0.12, 1), b = min((1 - q) / 0.12, 1)
                a *= a * (3 - 2 * a)
                b *= b * (3 - 2 * b)
                u.zoom = Float(reach * a * b * (1 + 0.2 * q))
            case .scroll:
                if t < lead {
                    // The signal breaks up harder and harder, shaking.
                    let e = t / lead
                    breakUp(t, e, &u, rng)
                    u.scroll = Float(0.004 * (rng() - 0.5) * e * intensity)
                } else if t < len {
                    // Away fast: a quick start, then full speed, smeared.
                    let q = (t - lead) / (len - lead)
                    u.scroll = Float(widths * (q < 0.2 ? q * q / 0.4 : q - 0.1) / 0.9)
                    breakUp(t, 0.5, &u, rng)
                    u.split = max(u.split, 0.8)
                } else {
                    // Stopped dead: a jolt, a broken frame or two, then still.
                    let x = (t - len) / settle
                    u.scroll = Float(widths + 0.012 * exp(-8 * x) * sin(30 * x) * intensity)
                    if x < 0.15 { breakUp(t, 1, &u, rng) }
                    u.noise = max(u.noise, Float(0.5 * (1 - x)))
                }
            case .hard:
                if t < len {
                    breakUp(t, sqrt(sin(.pi * t / len)), &u, rng)
                } else {
                    // The lens hunts back into focus.
                    let x = (t - len) / settle
                    let f = Float(0.7 * sin(.pi * x) * (1 - x))
                    u.focus = max(u.focus, f)
                    u.split = max(u.split, f * 0.5)
                    u.noise = max(u.noise, Float(0.4 * (1 - x)))
                }
            default:
                let s = sin(.pi * t / len)
                // A drift sometimes cracks for a few frames at its softest.
                let crack = flick >= 0 && abs(t - flick) < 0.05
                u.focus = max(u.focus, Float(depth * s * s))
                u.split = max(u.split, crack ? 1 : Float(chroma * s * s))
                u.noise = max(u.noise, Float(0.4 * s * s))
                if crack {
                    u.tear = max(u.tear, 0.7)
                    u.blocks = max(u.blocks, 0.5)
                    u.seed = seed
                }
            }
        }
    }

    /// One event, mixing one or more of the kinds allowed, each at its own moment.
    public struct Burst {
        public private(set) var parts: [Part] = []
        /// Seconds until the last part has settled.
        public private(set) var end = 0.0
        let centre: SIMD2<Float>
        let intensity: Double

        /// `intensity` is 1 for the effect as designed; `rng` gives [0, 1).
        public init(kinds: Kinds, intensity: Double, rng: () -> Double = { Double.random(in: 0..<1) }) {
            self.intensity = intensity
            let each: [Kinds] = [.drift, .hard, .zoom, .scroll]
            let allowed = each.filter(kinds.contains)
            var picked = allowed.filter { _ in rng() < 0.45 }
            if picked.isEmpty, !allowed.isEmpty { picked = [allowed[min(Int(rng() * Double(allowed.count)), allowed.count - 1)]] }
            centre = SIMD2(Float(0.15 + rng() * 0.7), Float(0.15 + rng() * 0.7))
            for kind in picked {
                var p = Part(kind: kind)
                p.start = rng() * 1.5
                p.seed = Float(Int(rng() * 65536))
                switch kind {
                case .hard:
                    p.len = 0.2 + rng() * 1.2
                    p.settle = 0.4 + rng() * 0.6
                case .zoom:
                    p.len = 1.5 + rng() * 3.5
                    // How far it magnifies, less one.
                    p.reach = (0.2 + rng() * 1.6) * intensity
                case .scroll:
                    p.lead = 0.3 + rng() * 0.6
                    p.len = p.lead + 0.35 + rng() * 0.45
                    p.settle = 0.35
                    p.widths = Double(1 + Int(rng() * 2))
                default:
                    p.len = 1.2 + rng() * 2.8
                    p.depth = 0.3 + rng() * 0.7
                    p.chroma = 0.15 + rng() * 0.45
                    p.flick = rng() < 0.4 ? p.len * (0.35 + rng() * 0.3) : -1
                }
                parts.append(p)
            }
            let first = parts.map(\.start).min() ?? 0
            for i in parts.indices {
                parts[i].start -= first
                end = max(end, parts[i].start + parts[i].len + parts[i].settle)
            }
        }

        /// `u` (its size, scale and lod kept) as it is `t` seconds into the burst.
        public mutating func frame(at t: Double, _ u: inout Uniforms, rng: () -> Double = { Double.random(in: 0..<1) }) {
            u.time = Float(t)
            u.centre = centre
            u.focus = 0; u.split = 0; u.tear = 0; u.blocks = 0; u.noise = 0; u.zoom = 0; u.scroll = 0
            for i in parts.indices {
                let lt = t - parts[i].start
                if lt >= 0, lt < parts[i].len + parts[i].settle { parts[i].lay(lt, intensity, &u, rng) }
            }
            let k = Float(intensity)
            u.focus *= k; u.split *= k; u.tear *= k; u.blocks *= k; u.noise *= k
        }
    }
}
