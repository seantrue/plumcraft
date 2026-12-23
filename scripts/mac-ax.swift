// What a Mac process shows, read from outside it through accessibility and the window list, and
// input sent to that process alone (never to whichever app is in front).
//
//   mac-ax windows PID              its on-screen windows, front to back: number, layer, bounds, name
//                                   (no permission needed; `screencapture -l NUMBER` pictures one)
//   mac-ax help PID [PREFIX]        every element with a tooltip, or whose identifier starts with
//                                   PREFIX (`*`: any identifier): role, identifier, title, value, frame
//   mac-ax menus PID                the items of its open menus
//   mac-ax menu-item PID MENU ITEM  whether a menu bar item is there and enabled
//   mac-ax press-menu PID MENU ITEM press it
//   mac-ax press PID IDENTIFIER     press the first element with that identifier
//   mac-ax key PID KEYS             a key press: cmd+shift+z, escape, return (US layout)
//   mac-ax click PID X Y            a click at a screen point (points, y down)
//   mac-ax close-menus PID          cancel every open menu
//
// Prints JSON. Exit 0 done, 1 not found or refused, 2 a wrong call, 3 not trusted: this terminal
// needs System Settings > Privacy & Security > Accessibility. Build: swiftc -O scripts/mac-ax.swift
// -o FILE (scripts/mac-launch.sh builds it for its driver, as $MAC_AX).

import ApplicationServices
import CoreGraphics
import Foundation

func attr(_ e: AXUIElement, _ n: String) -> AnyObject? {
    var v: AnyObject?
    return AXUIElementCopyAttributeValue(e, n as CFString, &v) == .success ? v : nil
}
func text(_ e: AXUIElement, _ n: String) -> String? {
    if let x = attr(e, n) as? String { return x }
    return (attr(e, n) as? NSNumber)?.stringValue
}
func kids(_ e: AXUIElement) -> [AXUIElement] { (attr(e, kAXChildrenAttribute) as? [AXUIElement]) ?? [] }
func role(_ e: AXUIElement) -> String { text(e, kAXRoleAttribute) ?? "" }
func title(_ e: AXUIElement) -> String { text(e, kAXTitleAttribute) ?? "" }

func frame(_ e: AXUIElement) -> [Double]? {
    var p = CGPoint.zero, z = CGSize.zero
    guard let pv = attr(e, kAXPositionAttribute), CFGetTypeID(pv) == AXValueGetTypeID(),
          let sv = attr(e, kAXSizeAttribute), CFGetTypeID(sv) == AXValueGetTypeID() else { return nil }
    // swiftlint:disable:next force_cast
    guard AXValueGetValue(pv as! AXValue, .cgPoint, &p), AXValueGetValue(sv as! AXValue, .cgSize, &z) else { return nil }
    return [p.x, p.y, z.width, z.height].map(Double.init)
}

func finish(_ v: Any, _ code: Int32 = 0) -> Never {
    let d = (try? JSONSerialization.data(withJSONObject: v, options: [.prettyPrinted, .sortedKeys])) ?? Data()
    print(String(decoding: d, as: UTF8.self))
    exit(code)
}

let usage = "usage: mac-ax windows|help|menus|menu-item|press-menu|press|key|click|close-menus PID [...]"
let a = CommandLine.arguments
guard a.count >= 3, let pid = pid_t(a[2]), pid > 0 else { finish(["error": usage], 2) }
let rest = Array(a.dropFirst(3))

if a[1] == "windows" {
    let all = (CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]]) ?? []
    finish(all.filter { ($0[kCGWindowOwnerPID as String] as? Int32) == pid }.map { w -> [String: Any] in
        ["number": w[kCGWindowNumber as String] ?? 0, "layer": w[kCGWindowLayer as String] ?? 0,
         "bounds": w[kCGWindowBounds as String] ?? [:], "name": w[kCGWindowName as String] ?? ""]
    })
}

guard AXIsProcessTrusted() else { finish(["trusted": false], 3) }
let app = AXUIElementCreateApplication(pid)
var visited = 0

/// The app's elements, depth first, but not the menu bar's: its menus are thousands, open or not.
func walk(_ e: AXUIElement, _ depth: Int = 0, _ visit: (AXUIElement, Int) -> Bool) -> Bool {
    visited += 1
    if depth > 30 || visited > 20000 || role(e) == kAXMenuBarRole as String { return true }
    if !visit(e, depth) { return false }
    for c in kids(e) where !walk(c, depth + 1, visit) { return false }
    return true
}
/// The app, then its windows: a popover's is not always among the app's children.
func everywhere(_ visit: (AXUIElement, Int) -> Bool) {
    var seen: [AXUIElement] = []
    for c in kids(app) + ((attr(app, kAXWindowsAttribute) as? [AXUIElement]) ?? []) where !seen.contains(where: { CFEqual($0, c) }) {
        seen.append(c)
        if !walk(c, 0, visit) { return }
    }
}
func openMenus() -> [AXUIElement] {
    var out: [AXUIElement] = []
    everywhere { e, _ in
        if role(e) == kAXMenuRole as String { out.append(e) }
        return true
    }
    return out
}
func menuItem(_ menu: String, _ item: String) -> AXUIElement {
    guard let bar = attr(app, kAXMenuBarAttribute), CFGetTypeID(bar) == AXUIElementGetTypeID() else { finish(["error": "no menu bar"], 1) }
    // swiftlint:disable:next force_cast
    let tops = kids(bar as! AXUIElement)
    guard let top = tops.first(where: { title($0) == menu }) else { finish(["error": "no menu \(menu)", "menus": tops.map(title)], 1) }
    let items = kids(top).flatMap(kids)
    guard let hit = items.first(where: { title($0) == item }) else {
        finish(["error": "no item \(item)", "items": items.map(title).filter { !$0.isEmpty }], 1)
    }
    return hit
}
func press(_ e: AXUIElement) -> Never {
    let r = AXUIElementPerformAction(e, kAXPressAction as CFString)
    finish(["ok": r == .success, "result": r.rawValue], r == .success ? 0 : 1)
}

// US layout virtual key codes
let keys: [String: CGKeyCode] = [
    "a": 0, "s": 1, "d": 2, "f": 3, "h": 4, "g": 5, "z": 6, "x": 7, "c": 8, "v": 9, "b": 11, "q": 12, "w": 13, "e": 14,
    "r": 15, "y": 16, "t": 17, "1": 18, "2": 19, "3": 20, "4": 21, "6": 22, "5": 23, "=": 24, "9": 25, "7": 26, "-": 27,
    "8": 28, "0": 29, "]": 30, "o": 31, "u": 32, "[": 33, "i": 34, "p": 35, "l": 37, "j": 38, "k": 40, ",": 43, "/": 44,
    "n": 45, "m": 46, ".": 47, "return": 36, "tab": 48, "space": 49, "delete": 51, "escape": 53, "left": 123, "right": 124,
    "down": 125, "up": 126,
]
let flags: [String: CGEventFlags] = ["cmd": .maskCommand, "shift": .maskShift, "alt": .maskAlternate, "ctrl": .maskControl]

switch (a[1], rest.count) {
case ("help", 0...1):
    var out: [[String: Any]] = []
    everywhere { e, depth in
        let id = text(e, kAXIdentifierAttribute) ?? "", help = text(e, kAXHelpAttribute) ?? ""
        let wanted = rest.first.map { $0 == "*" ? !id.isEmpty : id.hasPrefix($0) } ?? !help.isEmpty
        if wanted {
            var d: [String: Any] = ["role": role(e), "depth": depth]
            for (k, n) in [("identifier", kAXIdentifierAttribute), ("title", kAXTitleAttribute), ("value", kAXValueAttribute),
                           ("description", kAXDescriptionAttribute), ("help", kAXHelpAttribute)] {
                if let x = text(e, n), !x.isEmpty { d[k] = x }
            }
            if let f = frame(e) { d["frame"] = f }
            out.append(d)
        }
        return true
    }
    finish(out)
case ("menus", 0):
    finish(openMenus().map { m in kids(m).map { ["title": title($0), "enabled": (attr($0, kAXEnabledAttribute) as? Bool) ?? false] as [String: Any] } })
case ("close-menus", 0):
    let m = openMenus()
    for x in m { AXUIElementPerformAction(x, kAXCancelAction as CFString) }
    finish(["closed": m.count])
case ("menu-item", 2):
    let e = menuItem(rest[0], rest[1])
    finish(["ok": true, "enabled": (attr(e, kAXEnabledAttribute) as? Bool) ?? false])
case ("press-menu", 2):
    press(menuItem(rest[0], rest[1]))
case ("press", 1):
    var hit: AXUIElement?
    everywhere { e, _ in
        if text(e, kAXIdentifierAttribute) == rest[0] { hit = e }
        return hit == nil
    }
    guard let hit else { finish(["error": "no element \(rest[0])"], 1) }
    press(hit)
case ("key", 1):
    var parts = rest[0].lowercased().split(separator: "+").map(String.init)
    guard let last = parts.popLast(), let code = keys[last] else { finish(["error": "no key \(rest[0])"], 2) }
    var mask: CGEventFlags = []
    for p in parts {
        guard let f = flags[p] else { finish(["error": "no modifier \(p) (cmd shift alt ctrl)"], 2) }
        mask.insert(f)
    }
    let src = CGEventSource(stateID: .hidSystemState)
    for down in [true, false] {
        guard let e = CGEvent(keyboardEventSource: src, virtualKey: code, keyDown: down) else { finish(["error": "no event"], 1) }
        e.flags = mask
        e.postToPid(pid)
        usleep(30_000)
    }
    finish(["posted": rest[0]])
case ("click", 2):
    guard let x = Double(rest[0]), let y = Double(rest[1]) else { finish(["error": usage], 2) }
    for t in [CGEventType.leftMouseDown, .leftMouseUp] {
        CGEvent(mouseEventSource: nil, mouseType: t, mouseCursorPosition: CGPoint(x: x, y: y), mouseButton: .left)?.postToPid(pid)
        usleep(30_000)
    }
    finish(["posted": [x, y]])
default:
    finish(["error": usage], 2)
}
