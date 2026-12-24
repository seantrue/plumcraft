// A palette swatch's picker (docs/research/31-palettes.md): what it picked is one `palette.set` when
// it closes, however many colours it passed through; nothing when nothing changed, or when Insert
// After or Remove was chosen instead.

import CoreGraphics
import PlumCraftModels
@testable import PlumCraftShell
import Testing

@MainActor @Suite struct SwatchPicks {
    final class Sent { var all: [String] = [] }

    func pick(_ sent: Sent) -> SwatchPick {
        SwatchPick(start: PaletteColor(128, 128, 128), index: 2) { c, e in
            sent.all.append("\(c) \(e["index"]?.uint64.map(String.init) ?? "-") \(e["color"]?.string ?? "-")")
        }
    }

    @Test func thePickIsSentOnceWhenItCloses() {
        let sent = Sent(), p = pick(sent)
        p.hex = "#0a4c84"
        p.hex = "#8c185b"
        #expect(sent.all.isEmpty)
        p.close()
        p.close()
        #expect(sent.all == ["palette.set 2 #8c185b"])
    }

    @Test func nothingIsSentForNoChangeOrNoColour() {
        let sent = Sent()
        pick(sent).close()
        let p = pick(sent)
        p.hex = "not a colour"
        p.close()
        #expect(sent.all.isEmpty)
    }

    @Test func aCommandInsteadLeavesThePickOut() {
        let sent = Sent(), p = pick(sent)
        p.hex = "#8c185b"
        p.instead("palette.remove", ["index": .int(2)])
        p.close()
        #expect(sent.all == ["palette.remove 2 -"])
    }
}
