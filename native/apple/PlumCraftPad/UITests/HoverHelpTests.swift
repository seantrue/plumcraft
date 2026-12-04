// B189 (decision 2B): on the iPad, the info button on each node opens its description and its
// ports' help (the core's `node.help`, by a tap the core decides), and the parameters inspector
// shows every row's help under it, whatever its source (a wired row and the node's own). Pointer
// and Pencil hover can't be driven in the simulator by XCUITest; FaceTips (the words a hover shows)
// is tested in the Swift kit. In a file of its own, beside GestureTests' helpers; pictures go to
// PLUMCRAFT_SHOTS. Local runs only (no macOS CI): conformance.sh gestures with
// ONLY=testTheInfoButtonAndEveryRowsHelp.

import XCTest

extension GestureTests {
    @MainActor
    func testTheInfoButtonAndEveryRowsHelp() throws {
        let env = ProcessInfo.processInfo.environment
        statusPath = statusFilePath(env)
        let path = NSTemporaryDirectory() + "b189-help.plum"
        try """
        {"version": 1, "nodes": {
         "w": {"kind": "text.widgets", "pos": [0, 0]},
         "a": {"kind": "text.literal", "pos": [0, 420], "values": {"text": "the corgi"}},
         "b": {"kind": "text.upper", "pos": [340, 420]}},
         "wires": [{"from": {"node": "a", "port": "text"}, "to": {"node": "b", "port": "text"}}]}
        """.write(toFile: path, atomically: true, encoding: .utf8)
        let app = XCUIApplication()
        app.launchArguments = ["--scratch-state", "--open", path, "--status-file", statusPath]
        adoptStatus(app)
        app.launch()
        defer { app.terminate() }
        wait("the graph, ready", timeout: 150) { ($0["ready"] as? Bool) == true && $0["points"] != nil }
        let canvas = app.otherElements["Canvas"]
        XCTAssertTrue(canvas.waitForExistence(timeout: 10))
        shot("b189-ipad-faces")
        // the info button on Upper case: its help, the core's words
        // a single point, as `title` is (GestureTests' `point` takes lists or `center`)
        func spot(_ id: String, _ what: String) -> XCUICoordinate? {
            guard let p = ((window()["points"] as? [String: Any])?[id] as? [String: Any])?[what] as? [Double], p.count == 2 else { return nil }
            return canvas.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: p[0], dy: p[1]))
        }
        let info = try XCTUnwrap(spot("b", "info"), "b's info button")
        info.tap()
        XCTAssertTrue(wait("the help shown") { s in ((s["nodeHelp"] as? [String: Any])?["shown"] as? Bool) == true }, "\(window()["nodeHelp"] ?? "none")")
        XCTAssertTrue(app.cells["help.about"].waitForExistence(timeout: 10), "the node's name and description")
        XCTAssertTrue(app.cells["help.in.text"].exists && app.cells["help.out.text"].exists, "each port's help")
        let text = ((window()["nodeHelp"] as? [String: Any])?["text"] as? String) ?? ""
        XCTAssertTrue(text.hasPrefix("Upper case") && text.contains("INPUTS") && text.contains("OUTPUTS"), text)
        shot("b189-ipad-info")
        app.buttons["node-help-done"].tap()
        XCTAssertTrue(wait("the help closed") { s in s["nodeHelp"] == nil || ((s["nodeHelp"] as? [String: Any])?["shown"] as? Bool) != true })
        // the parameters inspector: help under a wired row
        let b = try XCTUnwrap(point(canvas, "b", "center"))
        b.doubleTap()
        XCTAssertTrue(wait("the inspector on b") { s in ((s["parameters"] as? [String: Any])?["shown"] as? Bool) == true })
        XCTAssertTrue(app.staticTexts["help.text"].waitForExistence(timeout: 10), "the wired row's help")
        shot("b189-ipad-parameters-wired")
        app.buttons["parameters-done"].tap()
        XCTAssertTrue(wait("the inspector closed") { s in ((s["parameters"] as? [String: Any])?["shown"] as? Bool) != true })
        // and under every row of the node's own
        let w = try XCTUnwrap(spot("w", "title"))
        w.doubleTap()
        XCTAssertTrue(wait("the inspector on w") { s in ((s["parameters"] as? [String: Any])?["shown"] as? Bool) == true })
        for key in ["label", "count", "flag", "mode"] {
            XCTAssertTrue(app.staticTexts["help.\(key)"].waitForExistence(timeout: 10), "\(key)'s help")
        }
        shot("b189-ipad-parameters-own")
    }
}
