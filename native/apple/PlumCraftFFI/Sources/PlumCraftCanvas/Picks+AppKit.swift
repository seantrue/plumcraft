// Several picks on the Mac (B180: "Shows a text box in Vary Choices, requires checkboxes"): a
// `multichoice` widget's choices, the core's (its own, or those of the input it is wired into), a
// checkbox each, several ticked at once, with All and Clear and what is picked said above them.
// The face's editor shows it in a popover from the row; the parameters inspector in its row. Each
// tick is one `row.set` of the picks, comma-separated, in the order they were made (Vary Choices
// runs them in that order); a pick that is no longer a choice stays, marked. The core checks it.

#if os(macOS)
import AppKit
import PlumCraftModels

@MainActor
public final class PicksView: NSView {
    public private(set) var picks: [String]
    public let widget: Widget
    /// The picks after a tick, All or Clear (the caller sends them to the core).
    public var onChange: (([String]) -> Void)?
    private var boxes: [(pick: String, box: NSButton)] = []
    private let summary = NSTextField(labelWithString: "")
    private let clear = NSButton(title: "Clear", target: nil, action: nil)

    /// The words for no picks: Vary Choices takes every choice then.
    public static let blank = "None picked: every choice"

    public init(widget w: Widget, width: CGFloat = 240, maxHeight: CGFloat = 240) {
        widget = w
        picks = w.picks
        super.init(frame: NSRect(x: 0, y: 0, width: width, height: 10))
        summary.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
        summary.textColor = .secondaryLabelColor
        summary.lineBreakMode = .byTruncatingTail
        let all = NSButton(title: "All", target: self, action: #selector(pickAll))
        clear.target = self
        clear.action = #selector(pickNone)
        for b in [all, clear] {
            b.bezelStyle = .accessoryBarAction
            b.controlSize = .small
        }
        all.toolTip = "Pick every choice"
        clear.toolTip = "Pick none: \(Self.blank.lowercased())"
        all.setAccessibilityIdentifier("picks-all")
        clear.setAccessibilityIdentifier("picks-clear")
        let head = NSStackView(views: [summary, NSView(), all, clear])
        head.orientation = .horizontal
        head.spacing = 4
        let list = NSStackView()
        list.orientation = .vertical
        list.alignment = .leading
        list.spacing = 4
        list.edgeInsets = NSEdgeInsets(top: 2, left: 2, bottom: 2, right: 2)
        for c in w.choices {
            let pick = Widget.pickText(c)
            let b = NSButton(checkboxWithTitle: c.label, target: self, action: #selector(ticked(_:)))
            b.isEnabled = c.disabled == nil
            b.toolTip = c.disabled.map { "Not available here: \($0)" }
            b.setAccessibilityIdentifier("pick.\(pick)")
            boxes.append((pick, b))
            list.addArrangedSubview(b)
        }
        // picks that are no longer choices stay, marked
        for gone in picks where !boxes.contains(where: { $0.pick == gone }) {
            let l = NSTextField(labelWithString: "\(gone)?")
            l.textColor = .systemRed
            l.toolTip = "Picked, but not one of the choices now"
            list.addArrangedSubview(l)
        }
        let doc = FlippedView()
        list.translatesAutoresizingMaskIntoConstraints = false
        doc.addSubview(list)
        let fit = list.fittingSize
        doc.frame = NSRect(x: 0, y: 0, width: max(width - 4, fit.width), height: fit.height)
        NSLayoutConstraint.activate([list.topAnchor.constraint(equalTo: doc.topAnchor), list.leadingAnchor.constraint(equalTo: doc.leadingAnchor)])
        let scroll = NSScrollView()
        scroll.documentView = doc
        scroll.hasVerticalScroller = fit.height > maxHeight
        scroll.drawsBackground = false
        scroll.borderType = .noBorder
        let outer = NSStackView(views: [head, scroll])
        outer.orientation = .vertical
        outer.alignment = .leading
        outer.spacing = 6
        outer.translatesAutoresizingMaskIntoConstraints = false
        addSubview(outer)
        NSLayoutConstraint.activate([
            outer.topAnchor.constraint(equalTo: topAnchor),
            outer.leadingAnchor.constraint(equalTo: leadingAnchor),
            outer.trailingAnchor.constraint(equalTo: trailingAnchor),
            outer.bottomAnchor.constraint(equalTo: bottomAnchor),
            head.widthAnchor.constraint(equalTo: outer.widthAnchor),
            scroll.widthAnchor.constraint(equalTo: outer.widthAnchor),
            scroll.heightAnchor.constraint(equalToConstant: min(fit.height, maxHeight)),
            widthAnchor.constraint(equalToConstant: width),
        ])
        setAccessibilityIdentifier("picks")
        refresh()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    /// The size it wants (a popover's content size).
    public var wanted: NSSize { fittingSize }

    private func refresh() {
        for (pick, b) in boxes { b.state = picks.contains(pick) ? .on : .off }
        let n = boxes.filter { picks.contains($0.pick) }.count
        summary.stringValue = picks.isEmpty ? Self.blank : "\(n) of \(boxes.count) picked"
        clear.isHidden = picks.isEmpty
    }

    private func set(_ p: [String]) {
        guard p != picks else { return }
        picks = p
        refresh()
        onChange?(p)
    }

    @objc private func ticked(_ b: NSButton) {
        guard let pick = boxes.first(where: { $0.box === b })?.pick else { return }
        set(Widget.toggled(picks, pick, on: b.state == .on))
    }

    @objc private func pickAll() {
        var p = picks
        for (pick, b) in boxes where b.isEnabled && !p.contains(pick) { p.append(pick) }
        set(p)
    }

    @objc private func pickNone() {
        set(picks.filter { pick in !boxes.contains { $0.pick == pick } })
    }

    /// Tick or untick the choice with this label or pick, as a click on its checkbox would
    /// (scripts and tests).
    public func tick(_ label: String, on: Bool) {
        guard let (pick, b) = boxes.first(where: { $0.pick == label || $0.box.title == label }), b.isEnabled else { return }
        b.state = on ? .on : .off
        set(Widget.toggled(picks, pick, on: on))
    }

    /// What the checkboxes show (scripts): each choice's label, ticked or not, and whether it can be.
    public var shown: [(label: String, on: Bool, enabled: Bool)] { boxes.map { ($0.box.title, $0.box.state == .on, $0.box.isEnabled) } }
}

/// A document view whose first row is at the top.
final class FlippedView: NSView {
    override var isFlipped: Bool { true }
}
#endif
