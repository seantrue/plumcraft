// A node's help (B189, decision 2B): the info button in a face's header is the iPad's stand-in
// for hover. A tap on it is the core's (`ui.gesture` tap on the part `info` runs `node.help`); the
// scene's `view.windows.help` says which node, `help.get` gives the words: the node's name, what
// it does and its family, then each input and output with its help. A popover on the info button
// in regular width, a sheet with detents in compact width; Done, a tap away or a swipe down
// closes it, and the core is told.

import PlumCraft
import PlumCraftCanvas
import PlumCraftKit
import PlumCraftModels
import UIKit

@MainActor
final class PadNodeHelp: NSObject, UIPopoverPresentationControllerDelegate, UIAdaptivePresentationControllerDelegate {
    let help: NodeHelpModel
    weak var host: GraphViewController?
    private(set) var nav: UINavigationController?
    private var closingFromCore = false

    init(model: DocumentModel) {
        help = NodeHelpModel(model: model)
        super.init()
        help.onChange = { [weak self] h in self?.changed(h) }
    }

    private func changed(_ h: NodeHelp?) {
        guard let h else {
            if let n = nav {
                closingFromCore = true
                nav = nil
                n.dismiss(animated: true)
            }
            host?.reportNow()
            return
        }
        if let n = nav, let list = n.viewControllers.first as? NodeHelpList {
            list.show(h)
        } else {
            present(h)
        }
        host?.reportNow()
    }

    private func present(_ h: NodeHelp) {
        guard let host, let v = host.canvasView else { return }
        let list = NodeHelpList()
        list.show(h)
        list.navigationItem.rightBarButtonItem = UIBarButtonItem(systemItem: .done, primaryAction: UIAction { [weak self] _ in
            guard let self else { return }
            if let n = nav {
                closingFromCore = true
                nav = nil
                n.dismiss(animated: true)
            }
            Task { await self.help.close() }
        })
        list.navigationItem.rightBarButtonItem?.accessibilityIdentifier = "node-help-done"
        let n = UINavigationController(rootViewController: list)
        n.view.accessibilityIdentifier = "node-help"
        if host.traitCollection.horizontalSizeClass == .compact {
            n.modalPresentationStyle = .pageSheet
            if let s = n.sheetPresentationController {
                s.detents = [.medium(), .large()]
                s.prefersGrabberVisible = true
            }
        } else {
            n.modalPresentationStyle = .popover
            n.preferredContentSize = CGSize(width: 380, height: 480)
            if let p = n.popoverPresentationController {
                p.sourceView = v
                p.sourceRect = anchor(h.node, in: v)
                p.permittedArrowDirections = [.up, .down, .left, .right]
                p.delegate = self
            }
        }
        n.presentationController?.delegate = self
        nav = n
        closingFromCore = false
        host.presentReplacing(n)
    }

    /// The node's info button on screen (else its face), in the canvas view.
    func anchor(_ node: String, in v: CanvasView) -> CGRect {
        let c = v.canvas
        guard let nid = c.nid(of: node), let f = c.model.faces[nid]?.item, let L = c.faceLayout(nid: nid) else {
            return CGRect(x: v.bounds.midX, y: v.bounds.midY, width: 1, height: 1)
        }
        let box = L.info ?? CGRect(origin: .zero, size: L.size)
        let a = c.viewport.toView(CGPoint(x: f.pos.x + box.minX, y: f.pos.y + box.minY))
        let b = c.viewport.toView(CGPoint(x: f.pos.x + box.maxX, y: f.pos.y + box.maxY))
        let r = CGRect(x: a.x, y: a.y, width: max(b.x - a.x, 1), height: max(b.y - a.y, 1)).intersection(v.bounds.insetBy(dx: 4, dy: 4))
        return r.isNull || r.isEmpty ? CGRect(x: v.bounds.midX, y: v.bounds.midY, width: 1, height: 1) : r
    }

    func presentationControllerDidDismiss(_ pc: UIPresentationController) {
        nav = nil
        if !closingFromCore {
            let h = help
            Task { await h.close() }
        }
    }

    func adaptivePresentationStyle(for controller: UIPresentationController, traitCollection: UITraitCollection) -> UIModalPresentationStyle {
        traitCollection.horizontalSizeClass == .compact ? .pageSheet : .none
    }

    var describe: JSONValue {
        guard let h = help.help else { return .null }
        return ["node": .string(h.node), "shown": .bool(nav?.presentingViewController != nil), "text": .string(h.text),
                "style": .string(nav?.modalPresentationStyle == .popover ? "popover" : "sheet")]
    }
}

/// The help as an inset-grouped list: the node, then its inputs and outputs, each with its words.
@MainActor
final class NodeHelpList: UITableViewController {
    private(set) var help: NodeHelp?
    private var sections: [(title: String?, rows: [(text: String, detail: String?, id: String)])] = []

    init() { super.init(style: .insetGrouped) }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    func show(_ h: NodeHelp) {
        help = h
        navigationItem.title = h.title
        var head: [(text: String, detail: String?, id: String)] = [(h.about.name, h.about.description.isEmpty ? nil : h.about.description, "help.about")]
        if let f = h.about.family, !f.isEmpty { head.append((f, nil, "help.family")) }
        sections = [(nil, head)]
        if !h.inputs.isEmpty { sections.append(("Inputs", h.inputs.map { ($0.label, $0.help, "help.in.\($0.key)") })) }
        if !h.outputs.isEmpty { sections.append(("Outputs", h.outputs.map { ($0.label, $0.help, "help.out.\($0.key)") })) }
        if isViewLoaded { tableView.reloadData() }
    }

    override func numberOfSections(in tableView: UITableView) -> Int { sections.count }
    override func tableView(_ tableView: UITableView, titleForHeaderInSection section: Int) -> String? {
        sections.indices.contains(section) ? sections[section].title : nil
    }
    override func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        sections.indices.contains(section) ? sections[section].rows.count : 0
    }
    override func tableView(_ tableView: UITableView, cellForRowAt ip: IndexPath) -> UITableViewCell {
        let cell = UITableViewCell(style: .default, reuseIdentifier: nil)
        guard sections.indices.contains(ip.section), sections[ip.section].rows.indices.contains(ip.row) else { return cell }
        let r = sections[ip.section].rows[ip.row]
        var c = UIListContentConfiguration.subtitleCell()
        c.text = r.text
        c.textProperties.font = ip.section == 0 && ip.row == 0 ? .preferredFont(forTextStyle: .headline) : .preferredFont(forTextStyle: .body)
        c.secondaryText = r.detail
        c.secondaryTextProperties.color = .secondaryLabel
        c.secondaryTextProperties.numberOfLines = 0
        c.textProperties.numberOfLines = 0
        cell.contentConfiguration = c
        cell.selectionStyle = .none
        cell.accessibilityIdentifier = r.id
        return cell
    }
}
