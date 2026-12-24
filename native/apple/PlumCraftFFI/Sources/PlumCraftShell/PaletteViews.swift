// Palettes on the Mac and the iPad (docs/research/31-palettes.md): the strip a PALETTE input shows
// in the parameters inspector (decision 3C: tap a swatch to change it with the platform's colour
// picker or its hex, drag it onto another to move it, + to add one), the palette editor's window
// (value editor kind `palette`), and the Palette viewer (6A). Every change is one `palette.*`
// command, one undo step: a swatch's picker sends its colour once, when it closes.

import PlumCraftKit
import PlumCraftModels
import SwiftUI

/// The strip: a swatch a colour, then `+`. `send` runs a `palette.*` command with its extra
/// parameters (the node and port are the caller's).
public struct PaletteStrip: SwiftUI.View {
    let colors: [PaletteColor]
    let faded: Bool
    let own: Bool
    let side: CGFloat
    let send: (String, [String: JSONValue]) -> Void
    /// A swatch's picker opened (true) or closed: the inspector keeps its rows while one is open.
    let holding: ((Bool) -> Void)?
    @State private var picking: Int?
    @State private var pick: SwatchPick?

    public init(colors: [PaletteColor], faded: Bool, own: Bool = false, side: CGFloat = 20, holding: ((Bool) -> Void)? = nil, send: @escaping (String, [String: JSONValue]) -> Void) {
        self.colors = colors
        self.faded = faded
        self.own = own
        self.side = side
        self.holding = holding
        self.send = send
    }

    private func open(_ i: Int, _ c: PaletteColor) {
        pick = SwatchPick(start: c, index: i, send: send)
        picking = i
        holding?(true)
    }

    private func close() {
        guard picking != nil else { return }
        pick?.close()
        picking = nil
        holding?(false)
    }

    public var body: some SwiftUI.View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 3) {
                ForEach(Array(colors.enumerated()), id: \.offset) { i, c in
                    swatch(i, c)
                }
                Button {
                    send("palette.add", [:])
                } label: {
                    Image(systemName: "plus").frame(width: side, height: side)
                }
                .buttonStyle(.borderless)
                .help("Add a colour: a copy of the last")
                .accessibilityIdentifier("palette.add")
                if own {
                    // the node's own edit cleared: the palette wired in again (one palette.reset)
                    Button {
                        send("palette.reset", [:])
                    } label: {
                        Image(systemName: "arrow.counterclockwise").frame(width: side, height: side)
                    }
                    .buttonStyle(.borderless)
                    .help("Reset: back to the palette wired in (empty when none is)")
                    .accessibilityLabel("Reset Palette")
                    .accessibilityIdentifier("palette.strip.reset")
                }
                if colors.isEmpty {
                    Text("no colours").font(.caption).foregroundStyle(.secondary)
                }
            }
            .padding(.vertical, 2)
        }
        .frame(height: side + 6)
    }

    private func swatch(_ i: Int, _ c: PaletteColor) -> some SwiftUI.View {
        RoundedRectangle(cornerRadius: 3)
            .fill(Color(cgColor: c.cgColor).opacity(faded ? 0.45 : 1))
            .overlay(RoundedRectangle(cornerRadius: 3).strokeBorder(.secondary.opacity(0.5), lineWidth: 0.5))
            .frame(width: side, height: side)
            .contentShape(Rectangle())
            .onTapGesture { open(i, c) }
            .help(faded ? "Colour \(i + 1): \(c.hex)\nFrom the palette wired in: a change copies it into this node" : "Colour \(i + 1): \(c.hex)\nClick to change it, drag it onto another to move it")
            .accessibilityElement()
            .accessibilityLabel("Colour \(i + 1): \(c.hex)")
            .accessibilityAddTraits(.isButton)
            .accessibilityAction { open(i, c) }
            .accessibilityIdentifier("palette.swatch.\(i)")
            // a drag onto another swatch moves it there (one palette.move)
            .draggable("palette-swatch:\(i)")
            .dropDestination(for: String.self) { items, _ in
                guard let s = items.first, s.hasPrefix("palette-swatch:"), let from = Int(s.dropFirst("palette-swatch:".count)), from != i else { return false }
                send("palette.move", ["from": .int(Int64(from)), "to": .int(Int64(i))])
                return true
            }
            .popover(isPresented: Binding(get: { picking == i }, set: { if !$0 { close() } })) {
                if let pick { SwatchPicker(pick: pick, close: close) }
            }
    }
}

/// What a swatch's open picker has picked, sent as one `palette.set` when it closes. The view that
/// opened the popover calls `close`: on the Mac a popover's content gets no `onDisappear`, and a
/// pick sent from there never was.
@MainActor @Observable
final class SwatchPick {
    let start: PaletteColor
    let index: Int
    @ObservationIgnored let send: (String, [String: JSONValue]) -> Void
    var color: CGColor
    var hex: String
    @ObservationIgnored private var done = false

    init(start: PaletteColor, index: Int, send: @escaping (String, [String: JSONValue]) -> Void) {
        self.start = start
        self.index = index
        self.send = send
        color = start.cgColor
        hex = start.hex
    }

    var picked: PaletteColor? { PaletteColor(hex: hex) }

    /// A command instead of the pick (Insert After, Remove).
    func instead(_ command: String, _ extra: [String: JSONValue]) {
        done = true
        send(command, extra)
    }

    /// The picker closed: its colour, once.
    func close() {
        #if os(macOS)
        // the system's colour panel is this picker's: left open, what is chosen there next goes nowhere
        if NSColorPanel.sharedColorPanelExists, NSColorPanel.shared.isVisible { NSColorPanel.shared.close() }
        #endif
        guard !done else { return }
        done = true
        guard let p = picked, p != start else { return }
        send("palette.set", ["index": .int(Int64(index)), "color": .string(p.hex)])
    }
}

/// One swatch's picker: the platform's colour picker and the hex; Insert After and Remove are
/// commands of their own.
struct SwatchPicker: SwiftUI.View {
    @Bindable var pick: SwatchPick
    let close: () -> Void

    var body: some SwiftUI.View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Colour \(pick.index + 1)").font(.headline)
            ColorPicker("Colour", selection: Binding(get: { pick.color }, set: { c in
                pick.color = c
                if let p = PaletteColor(cgColor: c) { pick.hex = p.hex }
            }), supportsOpacity: false)
            .accessibilityIdentifier("palette.picker")
            HStack {
                Text("Hex")
                TextField("#rrggbb", text: $pick.hex)
                    .font(.body.monospaced())
                    .frame(width: 96)
                    .accessibilityIdentifier("palette.hex")
                    .onSubmit { if let p = pick.picked { pick.color = p.cgColor } }
            }
            HStack {
                Button("Insert After") {
                    pick.instead("palette.add", ["at": .int(Int64(pick.index + 1)), "color": .string(pick.start.hex)])
                    close()
                }
                Button("Remove", role: .destructive) {
                    pick.instead("palette.remove", ["index": .int(Int64(pick.index))])
                    close()
                }
                .accessibilityIdentifier("palette.remove")
            }
        }
        .padding(14)
        .frame(minWidth: 220)
    }
}

#if os(macOS)
import AppKit

extension PaletteStrip {
    /// The strip as an AppKit view (the Mac's parameters inspector).
    @MainActor
    public static func view(colors: [PaletteColor], faded: Bool, own: Bool = false, side: CGFloat = 20, holding: ((Bool) -> Void)? = nil, send: @escaping (String, [String: JSONValue]) -> Void) -> NSView {
        NSHostingView(rootView: PaletteStrip(colors: colors, faded: faded, own: own, side: side, holding: holding, send: send))
    }
}
#else
import UIKit

extension PaletteStrip {
    /// The strip as a UIKit view controller (the iPad's parameters list adds it as a child).
    @MainActor
    public static func controller(colors: [PaletteColor], faded: Bool, own: Bool = false, side: CGFloat = 20, holding: ((Bool) -> Void)? = nil, send: @escaping (String, [String: JSONValue]) -> Void) -> UIViewController {
        UIHostingController(rootView: PaletteStrip(colors: colors, faded: faded, own: own, side: side, holding: holding, send: send))
    }
}
#endif

// MARK: - The palette editor's window

/// A palette editor's state: the node's palette as the core holds it, or the palette wired in.
@MainActor @Observable
public final class PaletteEditorModel {
    @ObservationIgnored public let report: ReportModel
    public var node: String { String(report.key.dropFirst("editor:".count)) }
    public var colors: [PaletteColor] = []
    /// The palette wired in is shown (nothing edited yet).
    public var faded = false
    /// The node has a palette of its own (Reset clears it).
    public var own = false
    public var loaded = false
    public var error: String?
    /// The commands sent (for scripts).
    public var sent = 0

    public init(report: ReportModel) { self.report = report }

    public func reload() {
        Task {
            guard let r = try? await report.model.run("node.editorData", ["node": .string(node)]) else { return }
            let value = r["value"]
            own = !value.isNull
            if own {
                colors = Palettes.parse(value)
                faded = false
            } else {
                let start = r["data"]["start"]
                colors = Palettes.parse(start)
                faded = !start.isNull
            }
            loaded = true
        }
    }

    public func send(_ command: String, _ extra: [String: JSONValue] = [:]) {
        var p: [String: JSONValue] = ["node": .string(node)]
        for (k, v) in extra { p[k] = v }
        sent += 1
        Task {
            do {
                _ = try await report.model.run(command, .object(p))
                error = nil
            } catch {
                self.error = "\(error)"
            }
            reload()
        }
    }
}

/// The palette editor (3C): the strip, larger, then a row a colour (its picker and hex; drag a
/// row to move it, delete to remove it), Add, Reset, and a list pasted in.
public struct PaletteEditorView: SwiftUI.View {
    @Bindable var model: PaletteEditorModel
    let done: (() -> Void)?
    @State private var paste = ""

    public init(model: PaletteEditorModel, done: (() -> Void)? = nil) {
        self.model = model
        self.done = done
    }

    public var body: some SwiftUI.View {
        VStack(alignment: .leading, spacing: 10) {
            Text(model.faded ? "The palette wired in: a change copies it into this node" : (model.own ? "This node's palette, kept in the graph" : "No palette yet: add a colour, or wire one in"))
                .foregroundStyle(.secondary)
            PaletteStrip(colors: model.colors, faded: model.faded, side: 32) { c, extra in model.send(c, extra) }
            List {
                ForEach(Array(model.colors.enumerated()), id: \.offset) { i, c in
                    PaletteRow(index: i, color: c) { cmd, extra in model.send(cmd, extra) }
                }
                .onMove { from, to in
                    guard let f = from.first else { return }
                    // onMove's `to` is the gap before which the row lands
                    let t = to > f ? to - 1 : to
                    if t != f { model.send("palette.move", ["from": .int(Int64(f)), "to": .int(Int64(t))]) }
                }
                .onDelete { at in
                    if let i = at.first { model.send("palette.remove", ["index": .int(Int64(i))]) }
                }
            }
            .frame(minHeight: 200)
            .accessibilityIdentifier("palette.rows")
            HStack {
                Button("Add Colour") { model.send("palette.add") }.accessibilityIdentifier("palette.addColour")
                Button("Reset") { model.send("palette.reset") }
                    .disabled(!model.own)
                    .help("Clear the edit: the palette wired in passes through again")
                    .accessibilityIdentifier("palette.reset")
                Spacer()
                if let done { Button("Done", action: done).keyboardShortcut(.defaultAction) }
            }
            HStack {
                TextField("#1f77b4, #ff7f0e, …", text: $paste).accessibilityIdentifier("palette.paste")
                Button("Replace") {
                    let list = Palettes.parse(text: paste)
                    model.send("palette.replace", ["colors": Palettes.value(list)])
                    paste = ""
                }
                .disabled(Palettes.parse(text: paste).isEmpty)
                .help("The palette becomes these colours")
            }
            if let e = model.error { Text(e).foregroundStyle(.red).font(.caption) }
        }
        .padding(14)
        .frame(minWidth: 380, minHeight: 420)
        .onAppear { model.reload() }
        .onChange(of: model.report.followed) { model.reload() }
    }
}

/// One colour's row in the editor: its place, its picker (sent as the picker closes, or as the
/// hex is entered), and its hex.
struct PaletteRow: SwiftUI.View {
    let index: Int
    let color: PaletteColor
    let send: (String, [String: JSONValue]) -> Void
    @State private var hex = ""
    @State private var pick: SwatchPick?
    @State private var picking = false

    private func close() {
        pick?.close()
        picking = false
    }

    var body: some SwiftUI.View {
        HStack {
            Text("\(index + 1)").monospacedDigit().foregroundStyle(.secondary).frame(width: 28, alignment: .trailing)
            RoundedRectangle(cornerRadius: 3)
                .fill(Color(cgColor: color.cgColor))
                .frame(width: 44, height: 20)
                .onTapGesture {
                    pick = SwatchPick(start: color, index: index, send: send)
                    picking = true
                }
                .popover(isPresented: Binding(get: { picking }, set: { if !$0 { close() } })) {
                    if let pick { SwatchPicker(pick: pick, close: close) }
                }
                .accessibilityLabel("Colour \(index + 1): \(color.hex)")
            TextField("#rrggbb", text: $hex)
                .font(.body.monospaced())
                .frame(width: 96)
                .onSubmit {
                    if let p = PaletteColor(hex: hex), p != color {
                        send("palette.set", ["index": .int(Int64(index)), "color": .string(p.hex)])
                    } else {
                        hex = color.hex
                    }
                }
        }
        .onAppear { hex = color.hex }
        .onChange(of: color) { _, c in hex = c.hex }
    }
}

// MARK: - The Palette viewer

/// The palette viewer (6A): the value's colours as swatches, each with its place and hex; hover or
/// a long press reads r, g, b. The swatches are the core's (`viewer.data {part: "palette"}`).
struct PaletteViewer: SwiftUI.View {
    let box: ViewerBox
    @State private var loader = PageLoader()

    var body: some SwiftUI.View {
        let key: JSONValue = ["stamp": .uint(box.stamp)]
        VStack(alignment: .leading, spacing: 8) {
            if let e = loader.error {
                ViewerMessage(text: "This value can't be shown as a palette: \(e)")
            } else if let page = loader.page {
                if let n = page["clipped"].uint64, n > 0 {
                    Text("\(n) channel values were outside 0-1 and are shown clamped").font(.caption).foregroundStyle(.orange)
                }
                ScrollView {
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 72), spacing: 6)], spacing: 6) {
                        ForEach(Array((page["colors"].array ?? []).enumerated()), id: \.offset) { _, c in
                            PaletteCell(swatch: c)
                        }
                    }
                }
                .accessibilityIdentifier("viewer-palette")
            } else {
                ProgressView("Reading the colours…").frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .padding(12)
        .onAppear { loader.load(box, "palette", key: key) }
        .onChange(of: key) { _, k in loader.load(box, "palette", key: k) }
    }
}

struct PaletteCell: SwiftUI.View {
    let swatch: JSONValue

    var body: some SwiftUI.View {
        let hex = swatch["hex"].string ?? ""
        let fill = PaletteColor(hex: hex)?.cgColor ?? CGColor(gray: 0.5, alpha: 1)
        let ink = PaletteColor(hex: swatch["ink"].string ?? "")?.cgColor ?? CGColor(gray: 0, alpha: 1)
        let place = (swatch["index"].uint64 ?? 0) + 1
        let rgb = (swatch["rgb"].array ?? []).map { $0.string ?? "?" }
        let words = "\(place): \(hex)\nr \(rgb.first ?? "?"), g \(rgb.dropFirst().first ?? "?"), b \(rgb.dropFirst(2).first ?? "?")" + (swatch["alpha"].string.map { ", a \($0)" } ?? "")
        RoundedRectangle(cornerRadius: 5)
            .fill(Color(cgColor: fill))
            .overlay(alignment: .topLeading) {
                Text("\(place)").font(.caption2).foregroundStyle(Color(cgColor: ink)).padding(5)
            }
            .overlay(alignment: .bottomLeading) {
                Text(hex).font(.caption.monospaced()).foregroundStyle(Color(cgColor: ink)).padding(5)
            }
            .frame(height: 46)
            .help(words)
            .contextMenu { Text(words) }
            .accessibilityLabel(words)
    }
}
