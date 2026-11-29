// Node Help… (B189): a node's description and every port's help in a popover on the node, from
// the core's state (`node.help` opens it from the node's menu or Node › Node Help…, the scene's
// `view.windows.help` says which node, `help.get` gives the words). The Mac has tooltips
// everywhere; this is the same words in one place, and the command the iPad's info button runs.
// Escape or a click away closes it.

import AppKit
import PlumCraftCanvas
import PlumCraftKit
import PlumCraftModels

@MainActor
final class NodeHelpPopover: NSObject, NSPopoverDelegate {
    let help: NodeHelpModel
    unowned let canvasView: CanvasView
    let popover = NSPopover()
    private let text = NSTextView()
    /// Where it is anchored (the parameters popover's rule: the node's face).
    var anchor: ((String) -> NSRect)?

    init(model: DocumentModel, canvasView: CanvasView) {
        help = NodeHelpModel(model: model)
        self.canvasView = canvasView
        super.init()
        let vc = NSViewController()
        let scroll = NSScrollView(frame: NSRect(x: 0, y: 0, width: 380, height: 360))
        scroll.hasVerticalScroller = true
        scroll.drawsBackground = false
        text.isEditable = false
        text.isSelectable = true
        text.drawsBackground = false
        text.textContainerInset = NSSize(width: 12, height: 12)
        text.autoresizingMask = [.width]
        text.setAccessibilityIdentifier("node-help")
        scroll.documentView = text
        vc.view = scroll
        popover.contentViewController = vc
        popover.behavior = .transient
        popover.animates = false
        popover.delegate = self
        help.onChange = { [weak self] h in self?.show(h) }
    }

    func show(_ h: NodeHelp?) {
        guard let h else {
            if popover.isShown { popover.performClose(nil) }
            return
        }
        text.textStorage?.setAttributedString(Self.attributed(h))
        guard canvasView.window != nil else { return }
        var r = anchor?(h.node) ?? .zero
        if r.isNull || r.isEmpty { r = NSRect(x: canvasView.bounds.midX, y: canvasView.bounds.midY, width: 1, height: 1) }
        if popover.isShown { popover.positioningRect = r } else { popover.show(relativeTo: r, of: canvasView, preferredEdge: .maxX) }
    }

    /// The core's words laid out: the name, what it does, its family, then each port by name.
    static func attributed(_ h: NodeHelp) -> NSAttributedString {
        let out = NSMutableAttributedString()
        let body: [NSAttributedString.Key: Any] = [.font: NSFont.systemFont(ofSize: NSFont.systemFontSize), .foregroundColor: NSColor.labelColor]
        let dim: [NSAttributedString.Key: Any] = [.font: NSFont.systemFont(ofSize: NSFont.smallSystemFontSize), .foregroundColor: NSColor.secondaryLabelColor]
        let strong: [NSAttributedString.Key: Any] = [.font: NSFont.boldSystemFont(ofSize: NSFont.systemFontSize), .foregroundColor: NSColor.labelColor]
        let head: [NSAttributedString.Key: Any] = [.font: NSFont.systemFont(ofSize: NSFont.smallSystemFontSize, weight: .semibold), .foregroundColor: NSColor.secondaryLabelColor]
        out.append(NSAttributedString(string: h.about.name + "\n", attributes: [.font: NSFont.systemFont(ofSize: 15, weight: .semibold), .foregroundColor: NSColor.labelColor]))
        if !h.about.description.isEmpty { out.append(NSAttributedString(string: h.about.description + "\n", attributes: body)) }
        if let f = h.about.family, !f.isEmpty { out.append(NSAttributedString(string: f + "\n", attributes: dim)) }
        for (title, ports) in [("INPUTS", h.inputs), ("OUTPUTS", h.outputs)] where !ports.isEmpty {
            out.append(NSAttributedString(string: "\n" + title + "\n", attributes: head))
            for p in ports {
                out.append(NSAttributedString(string: p.label + "\n", attributes: strong))
                out.append(NSAttributedString(string: p.help + "\n\n", attributes: body))
            }
        }
        return out
    }

    func popoverDidClose(_ n: Notification) {
        let h = help
        Task { await h.close() }
    }

    /// For scripts and the person check: what it shows.
    var describe: JSONValue {
        guard let h = help.help else { return .null }
        return ["node": .string(h.node), "shown": .bool(popover.isShown), "text": .string(text.string)]
    }
}
