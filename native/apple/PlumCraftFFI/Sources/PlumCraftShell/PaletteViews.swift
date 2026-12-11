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
    @State private var picking: Int?

    public init(colors: [PaletteColor], faded: Bool, own: Bool = false, side: CGFloat = 20, send: @escaping (String, [String: JSONValue]) -> Void) {
        self.colors = colors
        self.faded = faded
        self.own = own
        self.side = side
        self.send = send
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
            .onTapGesture { picking = i }
            .help(faded ? "Colour \(i + 1): \(c.hex)\nFrom the palette wired in: a change copies it into this node" : "Colour \(i + 1): \(c.hex)\nClick to change it, drag it onto another to move it")
            .accessibilityElement()
            .accessibilityLabel("Colour \(i + 1): \(c.hex)")
            .accessibilityAddTraits(.isButton)
            .accessibilityIdentifier("palette.swatch.\(i)")
            // a drag onto another swatch moves it there (one palette.move)
            .draggable("palette-swatch:\(i)")
            .dropDestination(for: String.self) { items, _ in
                guard let s = items.first, s.hasPrefix("palette-swatch:"), let from = Int(s.dropFirst("palette-swatch:".count)), from != i else { return false }
                send("palette.move", ["from": .int(Int64(from)), "to": .int(Int64(i))])
                return true
            }
            .popover(isPresented: Binding(get: { picking == i }, set: { if !$0 { picking = nil } })) {
                SwatchPicker(start: c, index: i, send: send) { picking = nil }
            }
    }
}

/// One swatch's picker: the platform's colour picker and the hex, sent as one `palette.set` when
/// it closes; Insert After and Remove are commands of their own.
struct SwatchPicker: SwiftUI.View {
    let start: PaletteColor
    let index: Int
    let send: (String, [String: JSONValue]) -> Void
    let close: () -> Void
    @State private var color: CGColor
    @State private var hex: String
    @State private var removed = false

    init(start: PaletteColor, index: Int, send: @escaping (String, [String: JSONValue]) -> Void, close: @escaping () -> Void) {
        self.start = start
        self.index = index
        self.send = send
        self.close = close
        _color = State(initialValue: start.cgColor)
        _hex = State(initialValue: start.hex)
    }

    var picked: PaletteColor? { PaletteColor(hex: hex) }

    var body: some SwiftUI.View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Colour \(index + 1)").font(.headline)
            ColorPicker("Colour", selection: Binding(get: { color }, set: { c in
                color = c
                if let p = PaletteColor(cgColor: c) { hex = p.hex }
            }), supportsOpacity: false)
            .accessibilityIdentifier("palette.picker")
            HStack {
                Text("Hex")
                TextField("#rrggbb", text: $hex)
                    .font(.body.monospaced())
                    .frame(width: 96)
                    .accessibilityIdentifier("palette.hex")
                    .onSubmit { if let p = picked { color = p.cgColor } }
            }
            HStack {
                Button("Insert After") {
                    send("palette.add", ["at": .int(Int64(index + 1)), "color": .string(start.hex)])
                    removed = true
                    close()
                }
                Button("Remove", role: .destructive) {
                    send("palette.remove", ["index": .int(Int64(index))])
                    removed = true
                    close()
                }
                .accessibilityIdentifier("palette.remove")
            }
        }
        .padding(14)
        .frame(minWidth: 220)
        // the picker closed: its colour is one palette.set
        .onDisappear {
            guard !removed, let p = picked, p != start else { return }
            send("palette.set", ["index": .int(Int64(index)), "color": .string(p.hex)])
        }
    }
}

#if os(macOS)
import AppKit

extension PaletteStrip {
    /// The strip as an AppKit view (the Mac's parameters inspector).
    @MainActor
    public static func view(colors: [PaletteColor], faded: Bool, own: Bool = false, side: CGFloat = 20, send: @escaping (String, [String: JSONValue]) -> Void) -> NSView {
        NSHostingView(rootView: PaletteStrip(colors: colors, faded: faded, own: own, side: side, send: send))
    }
}
#else
import UIKit

extension PaletteStrip {
    /// The strip as a UIKit view controller (the iPad's parameters list adds it as a child).
    @MainActor
    public static func controller(colors: [PaletteColor], faded: Bool, own: Bool = false, side: CGFloat = 20, send: @escaping (String, [String: JSONValue]) -> Void) -> UIViewController {
        UIHostingController(rootView: PaletteStrip(colors: colors, faded: faded, own: own, side: side, send: send))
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
    @State private var picking = false

    var body: some SwiftUI.View {
        HStack {
            Text("\(index + 1)").monospacedDigit().foregroundStyle(.secondary).frame(width: 28, alignment: .trailing)
            RoundedRectangle(cornerRadius: 3)
                .fill(Color(cgColor: color.cgColor))
                .frame(width: 44, height: 20)
                .onTapGesture { picking = true }
                .popover(isPresented: $picking) {
                    SwatchPicker(start: color, index: index, send: send) { picking = false }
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
