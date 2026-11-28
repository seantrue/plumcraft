// B180 ("Shows a text box in Vary Choices, requires checkboxes"): Vary Choices wired into a
// pick-one input offers, on its face, a list with a checkmark a choice of that input, several
// ticked at once; unwired, its field says there are no choices yet. In a file of its own, beside
// GestureTests' helpers; pictures go to PLUMCRAFT_SHOTS. Local runs only (no macOS CI):
// conformance.sh gestures with ONLY=testVaryChoicesIsCheckmarksOfTheInputItFeeds.

import XCTest

extension GestureTests {
    @MainActor
    func testVaryChoicesIsCheckmarksOfTheInputItFeeds() throws {
        let env = ProcessInfo.processInfo.environment
        statusPath = statusFilePath(env)
        let path = NSTemporaryDirectory() + "b180-vary.plum"
        try """
        {"version": 1, "nodes": {
         "v": {"kind": "vary.choices", "pos": [0, 0], "values": {"values": "upper"}},
         "w": {"kind": "text.widgets", "pos": [340, 0]},
         "u": {"kind": "vary.choices", "pos": [0, 300]}},
         "wires": [{"from": {"node": "v", "port": "values"}, "to": {"node": "w", "port": "mode"}}]}
        """.write(toFile: path, atomically: true, encoding: .utf8)
        let app = XCUIApplication()
        app.launchArguments = ["--scratch-state", "--open", path, "--status-file", statusPath]
        adoptStatus(app)
        app.launch()
        defer { app.terminate() }
        wait("the graph, ready", timeout: 150) { ($0["ready"] as? Bool) == true && $0["points"] != nil }
        let canvas = app.otherElements["Canvas"]
        XCTAssertTrue(canvas.waitForExistence(timeout: 10))
        let origin = canvas.coordinate(withNormalizedOffset: .zero)
        func row(_ node: String) -> [String: Any]? {
            ((window()["rows"] as? [String: Any])?[node] as? [Any])?.compactMap { $0 as? [String: Any] }.first { ($0["key"] as? String) == "values" }
        }
        func picksOf(_ node: String) -> String { row(node)?["value"] as? String ?? "?" }
        XCTAssertTrue(wait("Vary Choices' row") { _ in row("v") != nil })
        shot("b180-ipad-faces")
        // wired: a tap on the row opens the list, a checkmark a choice of the input it feeds
        let at = try XCTUnwrap(row("v")?["at"] as? [Double])
        origin.withOffset(CGVector(dx: at[0], dy: at[1])).tap()
        let list = app.tables["picks"]
        XCTAssertTrue(list.waitForExistence(timeout: 10), "the list of choices")
        for c in ["upper", "lower", "title"] { XCTAssertTrue(app.cells["pick.\(c)"].exists, "a row for \(c)") }
        XCTAssertTrue(app.cells["pick.upper"].isSelected, "upper, picked, is ticked")
        XCTAssertFalse(app.cells["pick.lower"].isSelected)
        shot("b180-ipad-face-picks")
        app.cells["pick.lower"].tap()
        XCTAssertTrue(wait("lower picked too") { _ in picksOf("v") == "upper, lower" }, "the picks: \(picksOf("v"))")
        XCTAssertTrue(list.exists, "the list stays while ticking")
        XCTAssertTrue(app.cells["pick.lower"].isSelected)
        app.cells["pick.upper"].tap()
        XCTAssertTrue(wait("upper unpicked") { _ in picksOf("v") == "lower" }, "the picks: \(picksOf("v"))")
        shot("b180-ipad-face-picked")
        // a tap away closes it, and the editor with it
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.9)).tap()
        XCTAssertTrue(wait("the editor closed") { s in ((s["editor"] as? [String: Any])?["open"] as? Bool) == false })
        XCTAssertFalse(list.exists)
        // unwired: the field, which says there are no choices yet
        let u = try XCTUnwrap(row("u")?["at"] as? [Double])
        origin.withOffset(CGVector(dx: u[0], dy: u[1])).tap()
        let field = app.textFields.matching(NSPredicate(format: "placeholderValue BEGINSWITH 'no choices yet'")).firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 10), "the field says there are no choices yet")
        shot("b180-ipad-face-unwired")
    }
}
