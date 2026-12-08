// The asks (contract 11; plan 6): the core asks, this window answers natively. Sheets attach to
// the document's window, one modal ask at a time (the core queues the rest). An ask a script
// started (`by: "script"`) is left for the script, never shown: an automated run puts no panel on
// the screen. The non-modal kinds a person started (the clipboard, opening in another app) are
// answered at once; `screenshot` is answered whoever asked, from the canvas's own picture.
//
//   file.open, folder.pick   NSOpenPanel as a sheet
//   file.save                NSSavePanel as a sheet; several kinds (Save Result…'s formats): a
//                            Format pop-up under it (`FormatChoice`)
//   prompt                   NSAlert as a sheet (Save, Don't Save, Cancel; Trust, Cancel)
//   text, form               NSAlert as a sheet with text fields
//   clipboard.set, .get      NSPasteboard
//   open.external            NSWorkspace (an app named, or the system's default; Finder reveals)
//   screenshot               the canvas drawn offscreen, as a PNG at the path asked; `window:
//                            "document"` the whole content of its window (the status line too),
//                            the canvas drawn into its place
//   share                    NSSharingServicePicker with the file: a value's (the core's
//                            `value.share`, its `popout`) by the Share button of the pop-out it
//                            was pressed in, on that window (B186); a Share Result's (`node.share`,
//                            its `node`, FR9) by its Share Result… line; the graph's (File › Share…,
//                            `graph.share`, N4 slice 3) under its window's toolbar. Answered when
//                            a service is picked, cancelled when the picker closes without one;
//                            closed when the core ends the ask first (B184)

import AppKit
import PlumCraftCanvas
import PlumCraftKit
import PlumCraftModels
import PlumCraftShell
import UniformTypeIdentifiers

@MainActor
final class AskPresenter {
    weak var window: NSWindow?
    let model: DocumentModel
    weak var canvas: CanvasView?
    /// What to say in the window without a dialog.
    var say: (String) -> Void = { _ in }
    /// The ask a sheet is open for, and how to close it if the core ends it first.
    private var showing: UInt64?
    private var closeSheet: (() -> Void)?
    private var handled: Set<UInt64> = []
    /// Called when a sheet for an ask opens (scripts take a picture of it), with the ask.
    var onSheet: ((Ask) -> Void)?
    /// The open save panel's Format pop-up, kept while the panel is.
    private var formatChoice: FormatChoice?
    /// The refusal each form was last shown again with.
    private var refusedShown: [UInt64: String] = [:]

    init(model: DocumentModel) {
        self.model = model
    }

    /// The pending asks changed: close a sheet whose ask ended; show the next.
    func update(_ asks: [Ask]) {
        if let open = sharePicker, !asks.contains(where: { $0.ask == open.ask }) {
            // the core ended the share ask (a script answered it, the document is closing): the
            // picker goes, its delegate's nil choice finding nothing to cancel
            sharePicker = nil
            open.picker.close()
        }
        if let s = showing, !asks.contains(where: { $0.ask == s }) {
            // the core ended the ask (a script answered it, or it was withdrawn): its sheet goes
            showing = nil
            Status.shared.set("asking", .null)
            closeSheet?()
            closeSheet = nil
        }
        // a form the core refused (a value the command doesn't take): it stays open with its
        // `error`, shown again with the reason (Save Result…'s options, decision 5)
        for a in asks where handled.contains(a.ask) && showing != a.ask && a.kind.word == .form && a.by != "script" {
            if let e = a.params["error"].string, refusedShown[a.ask] != e {
                refusedShown[a.ask] = e
                handled.remove(a.ask)
            }
        }
        for a in asks where !handled.contains(a.ask) {
            let person = a.by != "script"
            switch a.kind.word {
            case .screenshot?:
                handled.insert(a.ask)
                screenshot(a)
            case .clipboardSet?, .clipboardGet?, .openExternal?, .share?:
                guard person else { continue }
                handled.insert(a.ask)
                nonModal(a)
            case .fileOpen?, .fileSave?, .folderPick?, .prompt?, .text?, .form?:
                guard person else {
                    if !handled.contains(a.ask) {
                        handled.insert(a.ask)
                        say("Waiting for a script to answer: \(a.params["title"].string ?? a.kind.raw)")
                    }
                    continue
                }
                if showing != nil { continue }
                handled.insert(a.ask)
                modal(a)
            case nil:
                // a kind this app doesn't know: refused, so the chain ends
                guard person else { continue }
                handled.insert(a.ask)
                say("\(a.kind.raw) isn't available yet in this app.")
                cancel(a)
            }
        }
    }

    private func answer(_ a: Ask, _ v: JSONValue) {
        let m = model
        Task {
            do { try await m.answer(a, v) } catch { say("\(error)") }
        }
    }

    private func cancel(_ a: Ask) {
        let m = model
        Task { try? await m.cancel(a) }
    }

    // MARK: Modal: sheets on the window

    private func modal(_ a: Ask, waited: Int = 0) {
        guard let window else { return cancel(a) }
        showing = a.ask
        // a sheet still going (a panel whose ask the core just ended, closing): this one waits
        // until the window is free, or AppKit drops it (Save Result…'s options after a script
        // answered its panel, B122), at most 3 s
        if window.attachedSheet != nil, waited < 60 {
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { [weak self] in
                MainActor.assumeIsolated {
                    guard let self, self.showing == a.ask, self.model.asks.contains(where: { $0.ask == a.ask }) else { return }
                    self.modal(a, waited: waited + 1)
                }
            }
            return
        }
        // what the window shows for the core now (scripts read it: which ask, its kind)
        Status.shared.set("asking", ["ask": .uint(a.ask), "kind": .string(a.kind.raw)])
        let p = a.params
        switch a.kind.word {
        case .fileOpen?, .folderPick?:
            let panel = NSOpenPanel()
            panel.message = p["prompt"].string ?? p["title"].string ?? ""
            panel.prompt = a.kind.word == .folderPick ? "Choose" : "Open"
            panel.canChooseDirectories = a.kind.word == .folderPick
            panel.canChooseFiles = a.kind.word != .folderPick
            panel.allowsMultipleSelection = p["multiple"].bool ?? false
            if let start = p["startIn"].string { panel.directoryURL = URL(fileURLWithPath: start, isDirectory: true) }
            // the person check's folder (`panel-at:`), set before the panel shows
            if let u = PersonSteps.takePanelAt() { panel.directoryURL = u.deletingLastPathComponent() }
            let exts = AskWords.extensions(p)
            if !exts.isEmpty { panel.allowedContentTypes = exts.compactMap { .init(filenameExtension: $0) } }
            let finish: (NSApplication.ModalResponse) -> Void = { [weak self] r in
                guard let self else { return }
                self.done(a)
                guard r == .OK else { return self.cancel(a) }
                if a.kind.word == .folderPick, let u = panel.url {
                    self.answer(a, ["path": .string(u.path)])
                } else if !panel.urls.isEmpty {
                    self.answer(a, ["paths": .array(panel.urls.map { .string($0.path) })])
                } else {
                    self.cancel(a)
                }
            }
            if a.kind.word == .fileOpen && p["purpose"].string == "workflow" {
                // File › Open… (the core's graph.open, decision 20): the Mac's Open panel is a
                // window of its own, as NSDocumentController's is, not a sheet on one graph
                closeSheet = { [weak panel] in panel?.cancel(nil) }
                panel.begin(completionHandler: finish)
            } else {
                closeSheet = { [weak window, weak panel] in if let panel { window?.endSheet(panel, returnCode: .cancel) } }
                panel.beginSheetModal(for: window, completionHandler: finish)
            }
            onSheet?(a)
        case .fileSave?:
            let panel = NSSavePanel()
            panel.message = p["title"].string ?? ""
            panel.nameFieldStringValue = p["name"].string ?? "untitled"
            if let start = p["startIn"].string { panel.directoryURL = URL(fileURLWithPath: start, isDirectory: true) }
            if let u = PersonSteps.takePanelAt() {
                panel.directoryURL = u.deletingLastPathComponent()
                panel.nameFieldStringValue = u.lastPathComponent
            }
            let exts = AskWords.extensions(p)
            if !exts.isEmpty { panel.allowedContentTypes = FormatChoice.saveTypes(exts) }
            panel.canCreateDirectories = true
            // several kinds (Save Result…'s formats: the output's, by the core): a Format pop-up
            // under the panel, as the system's own apps have, which renames the file to the kind
            // chosen and limits the panel to it; the name's extension picks the kind shown first
            let kinds = AskWords.kinds(p)
            if kinds.count > 1 {
                let format = FormatChoice(panel: panel, kinds: kinds)
                panel.accessoryView = format.view
                formatChoice = format
            }
            closeSheet = { [weak window, weak panel] in if let panel { window?.endSheet(panel, returnCode: .cancel) } }
            panel.beginSheetModal(for: window) { [weak self] r in
                guard let self else { return }
                self.formatChoice = nil
                self.done(a)
                guard r == .OK, let u = panel.url else { return self.cancel(a) }
                self.answer(a, ["path": .string(u.path)])
            }
            onSheet?(a)
        case .prompt?:
            let alert = NSAlert()
            alert.messageText = p["title"].string ?? ShellConfig.bundleName
            alert.informativeText = AskWords.promptMessage(p)
            let answers = (p["answers"].array ?? []).compactMap(\.string)
            for ans in answers { alert.addButton(withTitle: AskWords.buttonTitle(ans, prompt: p)) }
            if answers.isEmpty { alert.addButton(withTitle: "OK") }
            if let k = answers.firstIndex(of: "discard") { alert.buttons[k].hasDestructiveAction = true }
            if let k = answers.firstIndex(of: "cancel") { alert.buttons[k].keyEquivalent = "\u{1b}" }
            closeSheet = { [weak window, weak alert] in if let s = alert?.window { window?.endSheet(s, returnCode: .cancel) } }
            alert.beginSheetModal(for: window) { [weak self] r in
                guard let self else { return }
                self.done(a)
                let k = r.rawValue - NSApplication.ModalResponse.alertFirstButtonReturn.rawValue
                guard k >= 0, k < answers.count else { return self.cancel(a) }
                self.answer(a, ["answer": .string(answers[k])])
            }
            onSheet?(a)
        case .text?, .form?:
            let alert = NSAlert()
            alert.messageText = p["title"].string ?? ShellConfig.bundleName
            let intro = p["intro"].string ?? p["hint"].string ?? p["label"].string ?? ""
            // a refused answer's reason, above the fields it is about
            alert.informativeText = p["error"].string.map { intro.isEmpty ? $0 : "\(intro)\n\n\($0)" } ?? intro
            // each field: its key, its control, and what it answers
            var fields: [(String, NSControl, () -> String)] = []
            // a form is a grid, as the system's own are: each label right-aligned beside its
            // field, on the field's baseline (B73: the labels were stacked above all the fields)
            var rows: [[NSView]] = []
            let fieldWidth: CGFloat = 280
            if a.kind.word == .text {
                let f = NSTextField(string: p["text"].string ?? "")
                f.placeholderString = p["placeholder"].string
                f.toolTip = p["placeholder"].string
                fields.append(("text", f, { f.stringValue }))
                rows.append([f])
            } else {
                for fd in p["fields"].array ?? [] {
                    guard let key = fd["key"].string else { continue }
                    let name = fd["label"].string ?? key
                    let given = p["values"][key].string ?? ""
                    let control: NSControl
                    let value: () -> String
                    if let pick = AskWords.pick(fd) {
                        // the pick-list field (decision 5): a pop-up of the choices, or a combo
                        // box when any other text may be typed; it answers a choice's value
                        if pick.other {
                            let c = NSComboBox()
                            c.addItems(withObjectValues: pick.choices.map(\.label))
                            c.completes = true
                            c.numberOfVisibleItems = max(3, min(pick.choices.count, 10))
                            c.stringValue = AskWords.pickShown(fd, value: given)
                            c.placeholderString = fd["hint"].string
                            control = c
                            value = { AskWords.pickAnswer(fd, shown: c.stringValue) }
                        } else {
                            let b = NSPopUpButton()
                            b.addItems(withTitles: pick.choices.map(\.label))
                            for (k, ch) in pick.choices.enumerated() { b.item(at: k)?.toolTip = ch.hint }
                            if let k = pick.choices.firstIndex(where: { $0.value == given }) { b.selectItem(at: k) }
                            control = b
                            value = { AskWords.pickAnswer(fd, shown: b.titleOfSelectedItem ?? "") }
                        }
                    } else {
                        let f: NSTextField = fd["kind"].string == "secret" ? NSSecureTextField() : NSTextField()
                        f.stringValue = given
                        f.placeholderString = fd["hint"].string
                        control = f
                        value = { f.stringValue }
                    }
                    // the whole hint on hover, where a placeholder is cut off at the field's width
                    control.toolTip = fd["hint"].string
                    let label = NSTextField(labelWithString: name + ":")
                    label.alignment = .right
                    control.setAccessibilityLabel(name)
                    fields.append((key, control, value))
                    rows.append([label, control])
                }
            }
            // wide enough for the longest hint, so a placeholder isn't cut off (B82), up to 440
            var width = fieldWidth
            for (_, f, _) in fields {
                guard let t = (f as? NSTextField)?.placeholderString, let font = f.font else { continue }
                let need = (t as NSString).size(withAttributes: [.font: font]).width + (f is NSComboBox ? 44 : 16)
                width = min(max(width, ceil(need)), 440)
            }
            for (_, f, _) in fields {
                f.translatesAutoresizingMaskIntoConstraints = false
                f.widthAnchor.constraint(equalToConstant: width).isActive = true
            }
            let grid = NSGridView(views: rows)
            grid.rowSpacing = 8
            grid.columnSpacing = 8
            grid.rowAlignment = .firstBaseline
            if grid.numberOfColumns > 1 { grid.column(at: 0).xPlacement = .trailing }
            // each field tabs to the next, and the last back to the first
            for (k, (_, f, _)) in fields.enumerated() where fields.count > 1 { f.nextKeyView = fields[(k + 1) % fields.count].1 }
            grid.translatesAutoresizingMaskIntoConstraints = true
            grid.frame = NSRect(origin: .zero, size: grid.fittingSize)
            alert.accessoryView = grid
            alert.addButton(withTitle: p["submit"].string ?? "OK")
            alert.addButton(withTitle: "Cancel").keyEquivalent = "\u{1b}"
            alert.window.initialFirstResponder = fields.first?.1
            closeSheet = { [weak window, weak alert] in if let s = alert?.window { window?.endSheet(s, returnCode: .cancel) } }
            alert.beginSheetModal(for: window) { [weak self] r in
                guard let self else { return }
                self.done(a)
                guard r == .alertFirstButtonReturn else { return self.cancel(a) }
                if a.kind.word == .text {
                    self.answer(a, ["text": .string(fields.first?.2() ?? "")])
                } else {
                    var values: [String: JSONValue] = [:]
                    for (k, _, v) in fields { values[k] = .string(v()) }
                    self.answer(a, ["values": .object(values)])
                }
            }
            onSheet?(a)
        default:
            done(a)
            cancel(a)
        }
    }

    /// The sheet for `a` closed: the next modal ask may show.
    private func done(_ a: Ask) {
        if showing == a.ask {
            showing = nil
            closeSheet = nil
            Status.shared.set("asking", .null)
        }
        // show what queued meanwhile
        let pending = model.asks
        Task { @MainActor [weak self] in self?.update(pending) }
    }

    /// The Mac's words for the core's answers (the kit's, shared with the iPad).

    // MARK: Non-modal

    private func nonModal(_ a: Ask) {
        let p = a.params
        switch a.kind.word {
        case .clipboardSet?:
            let pb = NSPasteboard.general
            pb.clearContents()
            pb.setString(p["text"].string ?? "", forType: .string)
            answer(a, ["notice": "Copied"])
        case .clipboardGet?:
            if let t = NSPasteboard.general.string(forType: .string) {
                answer(a, ["text": .string(t)])
            } else {
                cancel(a)
            }
        case .openExternal?:
            openExternal(a)
        default:
            share(a)
        }
    }

    /// The share ask: the system's picker for the file, by the control it was pressed with.
    private func share(_ a: Ask) {
        guard let path = a.params["file"].string, let (view, r) = shareAnchor(a) else {
            return answer(a, ["error": "nothing to share"])
        }
        // a Share Result's list shares every item (FR9: `files`); else the one file
        let files = (a.params["files"].array ?? []).compactMap(\.string)
        let picker = NSSharingServicePicker(items: (files.isEmpty ? [path] : files).map { URL(fileURLWithPath: $0) })
        let d = ShareDelegate { [weak self] chosen in
            guard let self else { return }
            let pending = sharePicker?.ask == a.ask
            sharePicker = nil
            sharing = nil
            Status.shared.set("sharing", .null)
            // closed by the core (the ask ended first): nothing left to answer
            guard pending else { return }
            if let chosen { answer(a, ["notice": .string("Shared with \(chosen)")]) } else { cancel(a) }
        }
        sharing = d
        picker.delegate = d
        sharePicker = (a.ask, picker)
        Status.shared.set("sharing", ["ask": .uint(a.ask), "window": .int(Int64(view.window?.windowNumber ?? 0)),
                                       "popout": a.params["popout"], "node": a.params["node"],
                                       "byButton": .bool(r == view.bounds || (a.params["node"].string != nil && view === canvas)),
                                       "anchor": [.double(r.minX), .double(r.minY), .double(r.width), .double(r.height)],
                                       "file": .string(URL(fileURLWithPath: path).lastPathComponent)])
        picker.show(relativeTo: r, of: view, preferredEdge: .minY)
    }

    /// Where the share picker opens (B186): a value's by the Share button of the pop-out it was
    /// pressed in (else that pop-out's window, top right), a Share Result's by its Share Result…
    /// line on the canvas (FR9), the graph's under this document's toolbar, top right.
    private func shareAnchor(_ a: Ask) -> (NSView, NSRect)? {
        let topRight = { (c: NSView) in (c, NSRect(x: c.bounds.maxX - 60, y: c.bounds.maxY - 4, width: 1, height: 1)) }
        if let node = a.params["node"].string, let c = canvas, let r = c.canvas.shareRect(face: node), c.bounds.intersects(r) {
            return (c, r)
        }
        if let id = a.params["popout"].uint64 {
            if let b = ShareAnchor.view(popout: id) { return (b, b.bounds) }
            if let c = NSApp.windows.first(where: { $0.identifier?.rawValue == "core-popout:\(id)" })?.contentView { return topRight(c) }
        }
        return window?.contentView.map(topRight)
    }

    private var sharing: ShareDelegate?
    /// The share picker on screen, and its ask.
    private var sharePicker: (ask: UInt64, picker: NSSharingServicePicker)?

    /// Close the share picker as a person dismissing it does (`NSSharingServicePicker.close`: its
    /// delegate is told nothing was picked): the person check's `share-close` (B184), since a
    /// scripted launch, never in front, can't reach the system's picker with a key or a click.
    func closeSharePicker() -> Bool {
        guard let open = sharePicker else { return false }
        open.picker.close()
        return true
    }

    /// Open a file in another app, or the system's default for it, or reveal it in Finder.
    private func openExternal(_ a: Ask) {
        let p = a.params
        let ws = NSWorkspace.shared
        if let u = p["url"].string, let url = URL(string: u), ["http", "https", "mailto"].contains(url.scheme ?? "") {
            ws.open(url)
            return answer(a, [:])
        }
        guard let path = p["path"].string else { return answer(a, ["error": "nothing to open"]) }
        let file = URL(fileURLWithPath: path)
        let app = p["app"].string
        if app == "Finder" || app == "reveal" {
            ws.activateFileViewerSelecting([file])
            return answer(a, ["notice": "Shown in Finder"])
        }
        let config = NSWorkspace.OpenConfiguration()
        let done: @Sendable (NSRunningApplication?, (any Error)?) -> Void = { [weak self] _, error in
            Task { @MainActor in
                guard let self else { return }
                if let error {
                    self.answer(a, ["error": .string(error.localizedDescription)])
                } else {
                    self.answer(a, [:])
                }
            }
        }
        if let app, let appURL = Self.application(app) {
            ws.open([file], withApplicationAt: appURL, configuration: config, completionHandler: done)
        } else if app != nil {
            answer(a, ["error": .string("there is no application \(app ?? "") here")])
        } else {
            ws.open(file, configuration: config, completionHandler: done)
        }
    }

    /// An application by path, bundle id or name.
    static func application(_ app: String) -> URL? {
        if app.hasPrefix("/") { return URL(fileURLWithPath: app) }
        if let u = NSWorkspace.shared.urlForApplication(withBundleIdentifier: app) { return u }
        for dir in ["/Applications", "/System/Applications", "/Applications/Utilities", "/System/Applications/Utilities"] {
            let u = URL(fileURLWithPath: dir).appendingPathComponent(app.hasSuffix(".app") ? app : app + ".app")
            if FileManager.default.fileExists(atPath: u.path) { return u }
        }
        return nil
    }

    /// `ui.screenshot`: the canvas as it draws itself (not the window server's picture).
    private func screenshot(_ a: Ask) {
        // the document window's content: its views as they draw, the canvas's own picture in its
        // place (its layers don't draw into a cached display)
        if a.params["window"].string == "document", let path = a.params["path"].string {
            guard let v = canvas, let content = v.window?.contentView, let rep = content.bitmapImageRepForCachingDisplay(in: content.bounds),
                  let png = v.snapshotPNG(), let canvasImg = NSImage(data: png)
            else { return answer(a, ["error": "no document window to draw"]) }
            content.cacheDisplay(in: content.bounds, to: rep)
            NSGraphicsContext.saveGraphicsState()
            NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
            let r = v.convert(v.bounds, to: content)
            canvasImg.draw(in: r, from: .zero, operation: .sourceOver, fraction: 1)
            // what floats over the canvas (the banner, the crumbs), drawn again on top
            if let host = v.superview, let k = host.subviews.firstIndex(of: v) {
                for o in host.subviews[(k + 1)...] where !o.isHidden && o.frame.intersects(v.frame) {
                    guard let orep = o.bitmapImageRepForCachingDisplay(in: o.bounds) else { continue }
                    o.cacheDisplay(in: o.bounds, to: orep)
                    let img = NSImage(size: o.bounds.size)
                    img.addRepresentation(orep)
                    img.draw(in: o.convert(o.bounds, to: content), from: .zero, operation: .sourceOver, fraction: 1)
                }
            }
            NSGraphicsContext.restoreGraphicsState()
            guard let out = rep.representation(using: .png, properties: [:]) else { return answer(a, ["error": "the window didn't draw"]) }
            do {
                try out.write(to: URL(fileURLWithPath: path), options: .atomic)
                return answer(a, ["path": .string(path), "width": .int(Int64(rep.pixelsWide)), "height": .int(Int64(rep.pixelsHigh)), "source": "window"])
            } catch {
                return answer(a, ["error": .string("\(error)")])
            }
        }
        // a window the core keeps (a value editor, Parameters, the Cache Report): its content
        if let key = a.params["window"].string, let path = a.params["path"].string {
            guard let w = NSApp.windows.first(where: { $0.identifier?.rawValue == "core-\(key)" }), let view = w.contentView,
                  let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds)
            else { return answer(a, ["error": .string("no window \(key) open")]) }
            view.cacheDisplay(in: view.bounds, to: rep)
            guard let png = rep.representation(using: .png, properties: [:]) else { return answer(a, ["error": "the window didn't draw"]) }
            do {
                try png.write(to: URL(fileURLWithPath: path), options: .atomic)
                return answer(a, ["path": .string(path), "width": .int(Int64(rep.pixelsWide)), "height": .int(Int64(rep.pixelsHigh)), "source": "offscreen"])
            } catch {
                return answer(a, ["error": .string("\(error)")])
            }
        }
        guard let path = a.params["path"].string, let v = canvas, let png = v.snapshotPNG(), let img = NSBitmapImageRep(data: png) else {
            return answer(a, ["error": "no canvas to draw yet"])
        }
        do {
            try png.write(to: URL(fileURLWithPath: path), options: .atomic)
            answer(a, ["path": .string(path), "width": .int(Int64(img.pixelsWide)), "height": .int(Int64(img.pixelsHigh)), "source": "offscreen"])
        } catch {
            answer(a, ["error": .string("\(error)")])
        }
    }
}

/// The share picker's answer: the service chosen, or none.
@MainActor
final class ShareDelegate: NSObject, NSSharingServicePickerDelegate {
    let done: (String?) -> Void
    init(_ done: @escaping (String?) -> Void) { self.done = done }
    nonisolated func sharingServicePicker(_ picker: NSSharingServicePicker, didChoose service: NSSharingService?) {
        let title = service?.title
        MainActor.assumeIsolated { done(title) }
    }
}

/// A save panel's Format pop-up (Save Result…'s formats): the kinds' labels; choosing one renames
/// the file to its extension and limits the panel to it. Its accessibility label is "Format".
@MainActor
final class FormatChoice: NSObject {
    let view: NSView
    private let pop = NSPopUpButton()
    private weak var panel: NSSavePanel?
    private let kinds: [(label: String, extensions: [String])]

    init(panel: NSSavePanel, kinds: [(label: String, extensions: [String])]) {
        self.panel = panel
        self.kinds = kinds
        let label = NSTextField(labelWithString: "Format:")
        pop.addItems(withTitles: kinds.map { "\($0.label) (.\($0.extensions[0]))" })
        pop.setAccessibilityLabel("Format")
        pop.setAccessibilityIdentifier("save-format")
        let row = NSStackView(views: [label, pop])
        row.orientation = .horizontal
        row.spacing = 8
        row.edgeInsets = NSEdgeInsets(top: 10, left: 20, bottom: 10, right: 20)
        view = row
        super.init()
        pop.target = self
        pop.action = #selector(chose)
        let k = AskWords.kindIndex(kinds, name: panel.nameFieldStringValue)
        pop.selectItem(at: k)
        limit(to: k)
    }

    private func limit(to k: Int) {
        panel?.allowedContentTypes = Self.saveTypes(kinds[k].extensions)
    }

    /// The types a save panel is limited to for these extensions: none (any name) when one is a
    /// type the system doesn't know (an engine's own format, `.quoted`), whose dynamic type the
    /// panel can't tell a name has, so it put the extension on twice ("Result.quoted.quoted").
    static func saveTypes(_ exts: [String]) -> [UTType] {
        let types = exts.compactMap { UTType(filenameExtension: $0) }
        return types.contains(where: \.isDynamic) ? [] : types
    }

    @objc private func chose() {
        let k = max(0, pop.indexOfSelectedItem)
        guard k < kinds.count, let panel else { return }
        panel.nameFieldStringValue = AskWords.renamed(panel.nameFieldStringValue, to: kinds[k])
        limit(to: k)
    }
}
