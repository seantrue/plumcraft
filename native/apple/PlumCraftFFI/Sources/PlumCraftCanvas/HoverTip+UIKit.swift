// A view's tooltip for a pointer or a hovering Pencil on the iPad (B189): UIKit's tooltip
// interaction, set, changed or removed by the words given. Empty words are no tooltip.

#if canImport(UIKit)
import UIKit

@MainActor
public enum HoverTip {
    public static func set(on v: UIView, _ tip: String?) {
        let t = tip.flatMap { $0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? nil : $0 }
        if let i = v.interactions.first(where: { $0 is UIToolTipInteraction }) as? UIToolTipInteraction {
            if let t { i.defaultToolTip = t } else { v.removeInteraction(i) }
        } else if let t {
            v.addInteraction(UIToolTipInteraction(defaultToolTip: t))
        }
    }
}
#endif
