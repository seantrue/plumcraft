// What a pointer resting on a face shows (B189), the same rule on the Mac and the iPad: the
// core's words for the part under it, found from the shell's own layout of the face, so the
// core's hit test (and with it what a click or drag does) is untouched. A row's caption is a
// face's body to the core (a drag there moves the node); its tooltip is the row's.
//
// The rule (docs/shell-interface.md 8.4): an input row's `hover` covers the whole row, its pin,
// its caption and its value; an output row's its pin and label; the title and icon say what the
// node is (`header.about`); the header's state spot, badges, status and engine their own `hover`;
// a footer line its own. `Widget.hover` is the port's words alone and no shell reads it. Empty
// words are no tooltip.

import CoreGraphics
import Foundation
import PlumCraft
import PlumCraftModels

public enum FaceTips {
    /// What the pointer at `p` (face coordinates, graph units) shows over `face` laid out as `L`;
    /// `hit` is the core's hit there, for a pin (drawn half outside the face).
    public static func tip(_ face: Face, _ L: FaceLayout, at p: CGPoint, hit: HotHit? = nil) -> String? {
        if let h = hit, h.ok, h.kind == .pin {
            let k = Int(h.pin)
            if h.part == 1, k < face.inputs.count { return words(face.inputs[k].hover) }
            if h.part == 2, k < face.outputs.count { return words(face.outputs[k].hover) }
        }
        let head = face.header
        if p.y < L.header {
            if let i = L.icon, i.insetBy(dx: -2, dy: -2).contains(p) { return about(head.about) }
            if let i = L.info, i.contains(p) { return about(head.about) }
            if L.spot.insetBy(dx: -3, dy: -3).contains(p) { return words(head.state.hover) }
            if let t = L.parts["title"], rect(t).contains(p) { return about(head.about) }
            for (k, b) in L.badges.enumerated() where b.rect.contains(p) && k < head.badges.count { return words(head.badges[k].hover) }
            let small = FaceFonts.standard.small
            for (k, s) in L.status.enumerated() where k < head.status.count {
                let w = TextLine.width(s.text, small)
                if CGRect(x: s.x - w - 2, y: 2, width: w + 4, height: L.header - 4).contains(p) { return words(head.status[k].hover) }
            }
            if let e = L.engine, let mark = head.engine {
                let w = TextLine.width(e.text, small)
                if CGRect(x: e.x - w - 2, y: 2, width: w + 4, height: L.header - 4).contains(p) { return words(mark.hover) }
            }
            return nil
        }
        if L.collapsed { return nil }
        for (k, r) in L.inputRows.enumerated() where k < face.inputs.count && r.contains(p) { return words(face.inputs[k].hover) }
        for (k, r) in L.outputRows.enumerated() where k < face.outputs.count && r.contains(p) { return words(face.outputs[k].hover) }
        for (k, r) in L.footerParts.enumerated() where k < face.footer.count {
            guard let r, r.contains(p) else { continue }
            return footerTip(face.footer[k], at: p.y - r.minY)
        }
        return nil
    }

    /// The node's name, description and family: the title's and icon's tooltip, and the info
    /// popover's head.
    public static func about(_ a: About) -> String? {
        let parts = [a.name, a.description, a.family ?? ""].map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }.filter { !$0.isEmpty }
        return parts.isEmpty ? nil : parts.joined(separator: "\n\n")
    }

    static func footerTip(_ f: Footer, at y: CGFloat) -> String? {
        switch f {
        case .fields(_, let hover, _), .editor(_, let hover), .share(_, let hover, _), .excerpt(_, _, let hover), .save(_, _, let hover):
            return words(hover)
        case .error(let text, let full, _): return words(full.isEmpty ? text : full)
        case .engineText(let text, let full), .appText(let text, let full): return words(full.isEmpty ? text : full)
        case .convert(let lines):
            let k = Int(max(0, y - 2) / FaceMetrics.footerLine)
            return k < lines.count ? words(lines[k].hover) : nil
        case .progress, .unknown: return nil
        }
    }

    static func words(_ s: String?) -> String? {
        guard let s, !s.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return nil }
        return s
    }

    static func rect(_ r: Rect) -> CGRect { CGRect(x: r.x0, y: r.y0, width: r.x1 - r.x0, height: r.y1 - r.y0) }
}
