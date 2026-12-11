// A palette value, for drawing and editing (docs/research/31-palettes.md): the Rust reading
// (plumcraft_proto::palette) ported to Swift, so the swatches drawn are the colours the engine
// gets. Pinned to the Rust by the shared vectors (crates/proto/fixtures/palette.json) in
// `swift test`. Every edit still goes to the core as a command (`palette.add`, `palette.set`, …).

import CoreGraphics
import Foundation

/// One colour, 8 bits a channel, sRGB.
public struct PaletteColor: Hashable, Sendable {
    public var r: UInt8
    public var g: UInt8
    public var b: UInt8

    public init(_ r: UInt8, _ g: UInt8, _ b: UInt8) {
        self.r = r
        self.g = g
        self.b = b
    }

    /// `#rrggbb` or `#rgb`, the `#` optional, any case, spaces around ignored.
    public init?(hex text: String) {
        var t = Substring(text.trimmingCharacters(in: .whitespacesAndNewlines))
        if t.hasPrefix("#") { t = t.dropFirst() }
        guard t.allSatisfy(\.isASCII) else { return nil }
        let chars = Array(t)
        func byte(_ s: ArraySlice<Character>) -> UInt8? { UInt8(String(s), radix: 16) }
        switch chars.count {
        case 6:
            guard let r = byte(chars[0..<2]), let g = byte(chars[2..<4]), let b = byte(chars[4..<6]) else { return nil }
            self.init(r, g, b)
        case 3:
            guard let r = byte(chars[0..<1]), let g = byte(chars[1..<2]), let b = byte(chars[2..<3]) else { return nil }
            self.init(r * 17, g * 17, b * 17)
        default:
            return nil
        }
    }

    /// From channels in 0…1, each clamped and rounded to 8 bits (NaN is 0).
    public init(unit r: Double, _ g: Double, _ b: Double) {
        self.init(Palettes.unitByte(r), Palettes.unitByte(g), Palettes.unitByte(b))
    }

    /// From a colour, in sRGB.
    public init?(cgColor: CGColor) {
        guard let srgb = CGColorSpace(name: CGColorSpace.sRGB), let c = cgColor.converted(to: srgb, intent: .defaultIntent, options: nil),
              let p = c.components, p.count >= 3 else { return nil }
        self.init(unit: Double(p[0]), Double(p[1]), Double(p[2]))
    }

    public var hex: String { String(format: "#%02x%02x%02x", r, g, b) }
    public var unit: (Double, Double, Double) { (Double(r) / 255, Double(g) / 255, Double(b) / 255) }
    public var cgColor: CGColor {
        let (r, g, b) = unit
        return CGColor(srgbRed: r, green: g, blue: b, alpha: 1)
    }

    /// The text colour that reads on it: black on a light colour, white on a dark one.
    public var ink: PaletteColor {
        let (r, g, b) = unit
        return 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.5 ? PaletteColor(0, 0, 0) : PaletteColor(255, 255, 255)
    }
}

public enum Palettes {
    /// The most colours a palette reads (the Rust's `MAX_COLORS`).
    public static let maxColors = 4096
    /// The longest text read as a palette.
    public static let maxText = 1 << 20

    public static func unitByte(_ x: Double) -> UInt8 {
        if x.isNaN { return 0 }
        return UInt8((Swift.min(Swift.max(x, 0), 1) * 255).rounded())
    }

    static func color(_ v: JSONValue) -> PaletteColor? {
        if let s = v.string { return PaletteColor(hex: s) }
        if let a = v.array, a.count == 3 {
            let c = a.compactMap(\.double)
            guard c.count == 3, c.allSatisfy(\.isFinite) else { return nil }
            return PaletteColor(unit: c[0], c[1], c[2])
        }
        return nil
    }

    /// A value read as a palette, leniently: a list of `#rrggbb` (or `[r, g, b]` in 0…1), or text.
    /// What isn't a colour is skipped.
    public static func parse(_ v: JSONValue) -> [PaletteColor] {
        if let a = v.array { return Array(a.lazy.compactMap(color).prefix(maxColors)) }
        if let s = v.string { return parse(text: s) }
        return []
    }

    /// Text read as a palette: a JSON list, or colours separated by commas, semicolons or spaces.
    public static func parse(text: String) -> [PaletteColor] {
        if text.utf8.count > maxText { return [] }
        let t = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if t.hasPrefix("["), let v = try? JSONValue.parse(t) { return parse(v) }
        let parts = t.split(omittingEmptySubsequences: false) { $0 == "," || $0 == ";" || $0.isWhitespace }
        return Array(parts.lazy.compactMap { PaletteColor(hex: String($0)) }.prefix(maxColors))
    }

    /// The canonical value: a list of `#rrggbb`.
    public static func value(_ p: [PaletteColor]) -> JSONValue { .array(p.map { .string($0.hex) }) }

    /// "palette, N colours", as every shell says it.
    public static func summary(_ p: [PaletteColor]) -> String { p.count == 1 ? "palette, 1 colour" : "palette, \(p.count) colours" }
}
