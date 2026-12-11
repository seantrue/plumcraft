// The palette value's Swift port against the shared vectors (crates/proto/fixtures/palette.json):
// every value reads as the Rust reads it.

import Foundation
import PlumCraftModels
import Testing

@Suite struct PalettePort {
    @Test func theSharedVectorsReadAsTheRustReadsThem() throws {
        let v = try fixture("crates/proto/fixtures/palette.json")
        let cases = try #require(v["read"].array)
        #expect(cases.count >= 5)
        for c in cases {
            let want = (c["colors"].array ?? []).compactMap(\.string)
            #expect(Palettes.parse(c["value"]).map(\.hex) == want, "\(c["value"])")
        }
    }

    @Test func coloursRoundAndInkAsTheRustDoes() {
        #expect(PaletteColor(unit: -1, 2, 0.5).hex == "#00ff80")
        #expect(PaletteColor(unit: .nan, 0, 0).hex == "#000000")
        #expect(PaletteColor(hex: "#ABC")?.hex == "#aabbcc")
        #expect(PaletteColor(hex: "#ééé") == nil)
        #expect(PaletteColor(hex: "#ffff00")?.ink.hex == "#000000")
        #expect(PaletteColor(hex: "#0000ff")?.ink.hex == "#ffffff")
        #expect(Palettes.summary([PaletteColor(0, 0, 0)]) == "palette, 1 colour")
    }
}
