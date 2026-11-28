// FR9: a Share Result node (`core.share`; the maintainer, 2026-11-28: "1 yes, 2 any value, core
// node", "FR9 - same format as \"Save ...\" node."). A text wired into one, run; a finger's tap on
// the node's Share Result… line has the engine write the text in the node's format and brings up
// the system's share sheet with the file, by that line; closed without picking anything (nothing
// is sent: no target is ever picked). In a file of its own, beside GestureTests' helpers; pictures
// go to PLUMCRAFT_SHOTS. Local runs only (no macOS CI): conformance.sh gestures with ONLY=….

import XCTest

extension GestureTests {
    @MainActor
    func testAShareResultSharesItsValueByItsButton() throws {
        let env = ProcessInfo.processInfo.environment
        statusPath = statusFilePath(env)
        let path = NSTemporaryDirectory() + "fr9-share-node.plum"
        let mark = UUID().uuidString.prefix(8)
        try """
        {"version": 1, "nodes": {"a": {"kind": "text.literal", "pos": [0, 0], "values": {"text": "a shared corgi \(mark)"}},
         "s": {"kind": "core.share", "pos": [340, 0], "values": {"format": "txt"}}},
         "wires": [{"from": {"node": "a", "port": "text"}, "to": {"node": "s", "port": "value"}}]}
        """.write(toFile: path, atomically: true, encoding: .utf8)
        let app = XCUIApplication()
        app.launchArguments = ["--scratch-state", "--open", path, "--status-file", statusPath]
        adoptStatus(app)
        app.launch()
        defer { app.terminate() }
        wait("the graph, ready", timeout: 150) { ($0["ready"] as? Bool) == true && $0["points"] != nil }
        let canvas = app.otherElements["Canvas"]
        XCTAssertTrue(canvas.waitForExistence(timeout: 10))
        // the graph came from elsewhere: trusted at its first run (a save waits for that too)
        let alert = app.alerts["Review before running"]
        toolbar(app, "Run")
        if alert.waitForExistence(timeout: 10) { alert.buttons["Trust"].tap(); toolbar(app, "Run") }
        func sharePoint() -> [Double]? { ((window()["points"] as? [String: Any])?["s"] as? [String: Any])?["share"] as? [Double] }
        wait("the Share Result's Share Result… line", timeout: 60) { _ in sharePoint() != nil }
        reveal(app, canvas, sharePoint)
        shot("fr9-ipad-share-node")
        let at = try XCTUnwrap(sharePoint())
        canvas.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: at[0], dy: at[1])).tap()
        let sheet = app.otherElements["ActivityListView"].firstMatch
        let up = Date().addingTimeInterval(40)
        while Date() < up, ((status()["sharing"] as? [String: Any])?["file"] as? String) == nil, !sheet.exists {
            RunLoop.current.run(until: Date().addingTimeInterval(0.2))
        }
        let sharing = (status()["sharing"] as? [String: Any]) ?? [:]
        let file = (sharing["file"] as? String) ?? ""
        XCTAssertEqual(file, "Text.txt", "the text, in the node's format (txt), named for what it shares: \(sharing)")
        XCTAssertEqual(sharing["node"] as? String, "s", "the ask names the node")
        XCTAssertEqual(sharing["byNode"] as? Bool, true, "the sheet comes from the node's Share Result… line: \(sharing)")
        shareSheetShown(app, file, "fr9-ipad-share-sheet")
        XCTAssertTrue(wait("no sheet held", timeout: 10) { _ in self.status()["sharing"] == nil || self.status()["sharing"] is NSNull })
        shot("fr9-ipad-after-close")
        // and again: nothing was left stuck by the cancel
        canvas.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: at[0], dy: at[1])).tap()
        shareSheetShown(app, file, "fr9-ipad-share-sheet-again")
    }
}
