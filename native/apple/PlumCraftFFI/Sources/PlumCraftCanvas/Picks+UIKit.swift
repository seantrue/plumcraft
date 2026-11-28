// Several picks on the iPad (B180: "Shows a text box in Vary Choices, requires checkboxes"): a
// `multichoice` widget's choices, the core's (its own, or those of the input it is wired into), a
// list with a checkmark a choice, as iPadOS's own pickers of several are, several ticked at once,
// with All and Clear in its bar and what is picked as its prompt. The face's editor shows it in a
// popover from the row; the parameters inspector pushes it from the row. Each tap is one
// `row.set` of the picks, comma-separated, in the order they were made (Vary Choices runs them
// in that order); a pick that is no longer a choice stays, listed last and marked.

#if os(iOS)
import PlumCraftModels
import UIKit

@MainActor
public final class PicksController: UITableViewController {
    public private(set) var picks: [String]
    public let widget: Widget
    /// The picks after a tap, All or Clear (the caller sends them to the core).
    public var onChange: (([String]) -> Void)?
    /// It went (a tap away, a swipe, Done).
    public var onGone: (() -> Void)?
    private var gone: [String] { picks.filter { p in !widget.choices.contains { Widget.pickText($0) == p } } }

    /// The words for no picks: Vary Choices takes every choice then.
    public static let blank = "None picked: every choice"

    public init(widget w: Widget, title: String) {
        widget = w
        picks = w.picks
        super.init(style: .insetGrouped)
        self.title = title
        tableView.register(UITableViewCell.self, forCellReuseIdentifier: "pick")
        tableView.accessibilityIdentifier = "picks"
        navigationItem.rightBarButtonItems = [
            UIBarButtonItem(title: "Clear", style: .plain, target: self, action: #selector(pickNone)),
            UIBarButtonItem(title: "All", style: .plain, target: self, action: #selector(pickAll)),
        ]
        navigationItem.rightBarButtonItems?[0].accessibilityIdentifier = "picks-clear"
        navigationItem.rightBarButtonItems?[1].accessibilityIdentifier = "picks-all"
        preferredContentSize = CGSize(width: 300, height: min(CGFloat(w.choices.count + gone.count) * 44 + 90, 460))
        refresh()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    override public func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        if isBeingDismissed || isMovingFromParent || navigationController?.isBeingDismissed == true { onGone?() }
    }

    private func refresh() {
        let n = widget.choices.filter { picks.contains(Widget.pickText($0)) }.count
        navigationItem.prompt = picks.isEmpty ? Self.blank : "\(n) of \(widget.choices.count) picked"
        navigationItem.rightBarButtonItems?[0].isEnabled = !picks.isEmpty
        tableView.reloadData()
    }

    private func set(_ p: [String]) {
        guard p != picks else { return }
        picks = p
        refresh()
        onChange?(p)
    }

    override public func numberOfSections(in tableView: UITableView) -> Int { 1 }

    override public func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int { widget.choices.count + gone.count }

    override public func tableView(_ tableView: UITableView, cellForRowAt ip: IndexPath) -> UITableViewCell {
        let cell = tableView.dequeueReusableCell(withIdentifier: "pick", for: ip)
        var c = cell.defaultContentConfiguration()
        if ip.row < widget.choices.count {
            let ch = widget.choices[ip.row]
            let on = picks.contains(Widget.pickText(ch))
            c.text = ch.label
            c.secondaryText = ch.disabled.map { "Not available here: \($0)" }
            c.textProperties.color = ch.disabled == nil ? .label : .secondaryLabel
            cell.accessoryType = on ? .checkmark : .none
            cell.accessibilityIdentifier = "pick.\(Widget.pickText(ch))"
            cell.accessibilityTraits = on ? [.button, .selected] : .button
            cell.selectionStyle = ch.disabled == nil ? .default : .none
        } else {
            let p = gone[ip.row - widget.choices.count]
            c.text = "\(p)?"
            c.secondaryText = "Picked, but not one of the choices now"
            c.textProperties.color = .systemRed
            cell.accessoryType = .checkmark
        }
        cell.contentConfiguration = c
        return cell
    }

    override public func tableView(_ tableView: UITableView, didSelectRowAt ip: IndexPath) {
        tableView.deselectRow(at: ip, animated: true)
        if ip.row < widget.choices.count {
            let ch = widget.choices[ip.row]
            guard ch.disabled == nil else { return }
            let p = Widget.pickText(ch)
            set(Widget.toggled(picks, p, on: !picks.contains(p)))
        } else {
            set(Widget.toggled(picks, gone[ip.row - widget.choices.count], on: false))
        }
    }

    @objc private func pickAll() {
        var p = picks
        for ch in widget.choices where ch.disabled == nil && !p.contains(Widget.pickText(ch)) { p.append(Widget.pickText(ch)) }
        set(p)
    }

    @objc private func pickNone() {
        set(picks.filter { p in !widget.choices.contains { Widget.pickText($0) == p } })
    }

    /// Tick or untick the choice with this label or pick, as a tap on its row would (scripts).
    public func tick(_ label: String, on: Bool) {
        guard let ch = widget.choices.first(where: { $0.label == label || Widget.pickText($0) == label }), ch.disabled == nil else { return }
        set(Widget.toggled(picks, Widget.pickText(ch), on: on))
    }

    /// What the list shows (scripts): each choice's label, ticked or not, and whether it can be.
    public var shown: [(label: String, on: Bool, enabled: Bool)] {
        widget.choices.map { ($0.label, picks.contains(Widget.pickText($0)), $0.disabled == nil) }
    }
}
#endif
