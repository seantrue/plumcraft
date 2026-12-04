---
title: "The egui editor against Plummer for the Mac: what Linux lacks"
date: 2026-12-04
---

# The egui editor against Plummer for the Mac: what Linux lacks

A read-only audit of `main` at `91e9c0a`, made 2026-12-04. The Mac app (Plummer, `native/apple/PlumCraftMac` with the shared Swift kit in `native/apple/PlumCraftFFI/Sources`) is the reference; the egui editor (`apps/plumcraft-editor`, `crates/ui`) is the Linux app to bring to parity. Both run the same Rust core (`crates/editor-core`, `crates/session`; the Mac through `crates/ffi`).

Nothing was built, launched or changed. Evidence is the code, `docs/STATUS.md`, `docs/BUGS.md`, git history since 2026-11-20 and the earlier audits (`claude-debug/native-parity-2026-11-28.md`, `claude-debug/egui-audit.md`, `claude-debug/egui-parity.md`). Line numbers are at `91e9c0a`.

## How to read it

| Column | Meaning |
|---|---|
| Kind | **core**: the core already sends the model or has the commands, egui only has to draw it or send them; **shell**: logic egui must write itself; **mixed**: both |
| Size | **S** under a day; **M** one to four days; **L** a week or more |
| Dep | another gap or bug that should come first |

## The answer in one table, ordered by size and dependency

| # | Gap | Kind | Size | Dep |
|---|---|---|---|---|
| 1 | Raise an open editor or pop-out when the core asks again (`editorsRaised`, `raised`) | core | S | none |
| 2 | File asks egui cancels silently: folder for mask files (`edits`), Move To (`move`), Save a Copy (`copy`) | shell | S | none |
| 3 | The shared store's root configurable per app (flag and preference), not only `COMMONKIT_STORE_ROOT` | shell | S | none |
| 4 | Drop graph files on the window to open them | shell | S | 18 for "each in its own window" |
| 5 | Revert to Saved | shell | S | none |
| 6 | `.plum` file association and document icon on Linux | shell (packaging) | S | none |
| 7 | Picture zoom and view kept from item to item (B159) | mixed | S | none |
| 8 | The core's toolbar | core | S | none |
| 9 | System contrast and reduce motion to the core (`lifecycle.appearance`) | mixed | S to M | none |
| 10 | Windows and pop-outs restored on relaunch, their frames remembered | shell | S to M | 18 helps |
| 11 | The status line from the core's model (`view.statusLine`, its fitting rule) | core | M | none |
| 12 | The Settings window from the core's `settings.get` model | core | M (optional) | none |
| 13 | Viewers following the core's viewer state: table sort and paging, audio, tree (egui audit D4) | core | M | none |
| 14 | Chart interaction: brush selection, zoom, readout, chart kind chosen | core | M | 13 |
| 15 | Curves editor | mixed | M | 1 |
| 16 | Mask editor (brush canvas, views, Unmasked, Level, keys) | mixed | L | 1, 2; B195 |
| 17 | Canvas on the core's gestures and geometry: wire corners and legs (B155), quiet bend points (B158), `canvas.zoom`, in-place field and name editors, measured rows (D5) | mixed | L | none |
| 18 | Several documents per process (`platform.document_windows`) | shell | M (new process) to L (in process) | none |

Items 15 and 16 are what the maintainer will notice first: the Mac draws real curves and mask editors, egui shows the value as JSON.

## The gaps in detail

### 1. Raise an editor or pop-out asked for again

- **Mac:** `native/apple/PlumCraftMac/App/Popouts.swift:922-940` follows `view.windows.editorsRaised` and brings the editor's window forward when its count rises (B194, the second fix); a pop-out's `raised` the same way.
- **egui:** nothing. `crates/ui/src/value_editors.rs:173-214` follows `views.editors` only; `crates/ui/src/popouts.rs` never reads `raised`. Counts are made in `crates/session/src/graph_cmds.rs:269` and `crates/session/src/view_cmds.rs:207`.
- **Kind and size:** core, S. In egui the editors are `egui::Window`s in the main viewport (`ctx.move_to_top`), pop-outs are viewports (`ViewportCommand::Focus`).

### 2. File asks cancelled silently

- **Mac:** `native/apple/PlumCraftMac/App/Asks.swift:141-175` answers every `file.open`, `folder.pick` and `file.save` with an NSOpenPanel or NSSavePanel whatever the purpose.
- **egui:** `crates/ui/src/asks_view.rs:137-155` matches purposes by name and `_ => None`, which `present_file` (`asks_view.rs:248-258`) turns into a cancel. Unhandled: `edits` (Choose a Folder for Mask Files, `crates/editor-core/src/invoke.rs:683`), `move` (Move To, `invoke.rs:566`), `copy` (Save a Copy, `invoke.rs:558`). Mask strokes in a graph whose folder can't be written fail with nothing asked.
- **Kind and size:** shell, S (rfd's `pick_folder` and `save_file`).

### 3. Shared store root configurable

- **Mac:** `--store-root`, else the `CommonkitStoreRoot` user default, else commonkit's root (`native/apple/PlumCraftMac/App/AppMain.swift:165-195`); `COMMONKIT_STORE_ROOT` wins when set (2026-12-03, `dc92a25`).
- **egui:** commonkit's default root, or `COMMONKIT_STORE_ROOT` from the environment; no flag, no preference (`apps/plumcraft-editor/src/lib.rs:507`, `Launcher { manifests, ..Default::default() }`; `crates/editor-core/src/engines.rs:735`). A launch from a desktop entry can't be pointed elsewhere.
- **Kind and size:** shell, S: a `--store-root` flag and a `store_root` preference passed to `Launcher.store_root` and the media service.

### 4. Drop graph files to open

- **Mac:** `native/apple/PlumCraftMac/App/GraphDocument.swift:140-166` (`DropView`): each dropped graph opens in its own window.
- **egui:** no `dropped_files` handling anywhere in `crates/ui/src` or `apps/`.
- **Kind and size:** shell, S. Until 18, a drop could run `graph.open` (with the core's save question) or start a new process.

### 5. Revert to Saved

- **Mac:** `native/apple/PlumCraftMac/App/MainMenu.swift:193` (NSDocument's), `GraphDocument.swift:124`.
- **egui:** none; there is no core `graph.revert`.
- **Kind and size:** shell, S (reopen the document's path, discarding). A core command would serve Windows too.

### 6. `.plum` association on Linux

- **Mac:** `native/apple/PlumCraftMac/App/Info.plist:80-89` declares `com.swapwizard.plummer.graph`, `.plum`, `application/x-plumcraft-graph`, with a document icon.
- **egui:** `packaging/plumcraft.desktop` has no `MimeType=` and no shared-mime-info XML; the entry is still named PlumCraft. The Linux installers were last built at 0.6.1 (earlier audit, section (d) 9).
- **Kind and size:** packaging, S.

### 7. Zoom kept from item to item (B159)

- **Mac:** `native/apple/PlumCraftMac/App/Popouts.swift:195-260` keeps a zoom in the picture's own terms through every item and new value, and applies `zoomAsk` once.
- **egui:** keeps its zoom only while the array's shape stays the same (B159's "Not done", `docs/BUGS.md:705`).
- **Kind and size:** mixed, S.

### 8. The core's toolbar

- **Mac:** `native/apple/PlumCraftMac/App/GraphDocument.swift:500-597` draws `menu::toolbar` (`crates/editor-core/src/menu.rs:687`): Add Node, Fit, Run, Cancel and the rest, with states and reasons from the core.
- **egui:** no toolbar; the same commands are in the menu bar (`crates/ui/src/lib.rs:1212`).
- **Kind and size:** core, S. Ranked optional in the egui audit (rank 12).

### 9. System contrast and reduce motion

- **Mac:** `native/apple/PlumCraftFFI/Sources/PlumCraftCanvas/CanvasView+AppKit.swift:118-150` sends `lifecycle.appearance` (dark, contrast, reduce motion); `AppMain.swift:206-207` sets them in the core's config; `LayerCanvas.swift:1694` honours reduce motion.
- **egui:** dark or light only (`crates/ui/src/lib.rs:613`, egui's `system_theme`).
- **Kind and size:** mixed, S to M: reading them on Linux needs the desktop portal's `org.freedesktop.appearance` (contrast) and GTK's animation setting; the core does the rest.

### 10. State restoration

- **Mac:** AppKit restores open documents (`AppMain.swift:431`); pop-out frames are kept per value (`Popouts.swift:132`, `setFrameAutosaveName`), the Settings window's too (`Settings.swift:88`).
- **egui:** nothing; a launch with no file opens the demo.
- **Kind and size:** shell, S to M (the open path and window sizes in egui's preferences; eframe's persistence covers the main window).

### 11. The status line from the core

- **Mac:** `native/apple/PlumCraftMac/App/StatusBar.swift:5-200` draws `DocumentState.statusLine` (`crates/editor-core/src/status_line.rs`): segments, short forms, one fitting rule, a segment's click its command; View › Status Line hides it.
- **egui:** its own two-line cells (`crates/ui/src/lib.rs:1280-1420`, `status_cell.rs`); it only shares the on/off preference and the hash label. Research note 28 took egui's 14 items into the core, so this is a swap, not new content.
- **Kind and size:** core, M.

### 12. Settings from the core's model

- **Mac:** `native/apple/PlumCraftFFI/Sources/PlumCraftShell/SettingsView.swift` renders `settings.get` (`crates/editor-core/src/settings.rs:401`): Appearance, Node Families, Theme Files, Running (animation speed, Colour Nodes While Running), Engines, Cache.
- **egui:** its own window (`crates/ui/src/settings_view.rs`) with Appearance, Engines and Cache; the run colours and animation speed live in egui's preferences (`lib.rs:626-651`), not in its Settings window.
- **Kind and size:** core, M. Optional: nothing is missing a person can't reach except the Running section in Settings.

### 13. Viewers following the core's viewer state

- **Mac:** the table sorts and pages through `viewer.table` (`native/apple/PlumCraftFFI/Sources/PlumCraftShell/Viewers.swift:586-608`); audio through `viewer.audio`, the tree through `viewer.tree`, the grid's columns through `viewer.grid`.
- **egui:** sorts locally (`crates/ui/src/viewers/basic.rs:179-280`) and does not page; never sends `viewer.table`, `viewer.audio` or `viewer.tree`. The egui audit's D4: scripts' changes are accepted by the core and not shown.
- **Kind and size:** core, M.

### 14. Chart interaction

- **Mac:** `native/apple/PlumCraftFFI/Sources/PlumCraftShell/ChartView.swift:48-145`: a drag brushes x (`viewer.select`), a pinch zooms x (`viewer.range`), hover or tap reads a mark (the core's `hit`); the chart kind is chosen from the pop-out's View menu (`viewer.chart`).
- **egui:** paints the core's layout and reads the range and selection (`crates/ui/src/viewers/plot.rs:150-250`), but senses hover only: no brush, zoom, readout or kind choice.
- **Kind and size:** core, M (layout and hit-testing are in `plumcraft_editor_core::chart_kinds`). After 13 so the table and chart share the core's selection.

### 15. Curves editor

- **Mac:** `native/apple/PlumCraftFFI/Sources/PlumCraftShell/CurvesEditor.swift`: `ValueEditorView` picks the native editor by `node.editorData`'s kind (23-58); `CurvesModel` (64-210): channel tabs marked when edited, press adds, drag moves, drag well outside removes, accessibility nudge, one `curves.edit` per gesture; On toggle, Presets menu, Equalize (needs the histogram), Reset (`curves.reset`, `curves.preset`, `curves.equalize`); the plot (297-438) with the tab's histogram behind and the other curves as ghosts; a live preview through 8-bit tables (440-495); Undo is the core's (B150). The Swift curve maths is a port (`PlumCraftModels/Curves.swift`).
- **egui:** the core's value window: the value as JSON with Apply and Revert (`crates/ui/src/value_editors.rs:173-271`). An application can register its own (`value_editors::register`); PlumCraft registers none.
- **Kind and size:** mixed, M. All the maths is in Rust already (`crates/proto/src/curves.rs`: `hit`, `insert`, `move_point`, `remove`, `lut8`, `PRESETS`, `tab_histogram`), and the commands in `crates/session/src/curve_cmds.rs`; egui writes only the widget. Register it as a built-in `EditorKind` so it replaces the fallback.

### 16. Mask editor

- **Mac:** `native/apple/PlumCraftFFI/Sources/PlumCraftShell/MaskEditor.swift`:
  - the model (70-146): tool Mask, Erase or Paint; Size, Hardness, Flow, Density, Grey; **Level** (0 to 1, the grey the Mask tool paints towards); **View** Alpha, Mask or Picture; **Unmasked** (0 by default);
  - loading (164-232): `node.editorData` for the picture and the start (`base`, 0.5 for an unwired Paint Mask), `mask.get` for the edit file, a cache of canvases by the file's pixel hash;
  - drawing (296-330): the picture × (Unmasked + (1 − Unmasked) × mask) over black, or the mask as grey, or the picture alone;
  - strokes (335-372): painted locally for feedback, then one `mask.stroke` (with `level`) per stroke, one undo step; Undo and Redo are the core's (373-387); Clear (`mask.clear`); Run; Fit;
  - controls (468-501): Brush and View segmented pickers, sliders (Level with the Mask tool, Unmasked in the Alpha view, Grey with Paint);
  - keys (647-677), whatever control has the focus: `[` and `]` size the brush, `\` cycles the views, `x` swaps Mask and Erase, `1`-`9` set Level 0.1-0.9 and `0` sets 1 (and choose Mask);
  - pan with the scroll wheel, zoom with ⌘-scroll or a pinch (738-753); the window opens 660 points wide.
- **egui:** the same JSON value window as 15 (the mask file's name). Nothing else.
- **Kind and size:** mixed, L. The brush is Rust already (`crates/proto/src/masks.rs`: `MaskCanvas::begin`, `stroke_to`, `on_base`, `from_rgba`, `pixel_hash`; the Swift `PlumCraftModels/Masks.swift` is its port, held to 12 shared vectors), and so are the commands (`crates/editor-core/src/mask_cmds.rs`: `mask.stroke`, `mask.clear`, `mask.get`, `mask.folder`, `mask.prune`); Paint Mask's Feather and Invert are in the engine and need nothing from a shell. egui writes the canvas, the compositing, the controls and the keys, and reads the edit PNG. Depends on 1 (the footer's Edit Mask… must bring it forward) and 2 (the folder ask); B195 (no picture until the whole run ends) will show in egui too. The research software's egui crate had a mask editor that PlumCraft's canvas left out (`crates/ui/src/canvas.rs:17`), a possible starting point.

### 17. Canvas on the core's gestures

- **Mac:** `native/apple/PlumCraftFFI/Sources/PlumCraftCanvas/LayerCanvas.swift` and `CanvasDrag.swift` send every press and drag as `ui.gesture` and draw what the core's geometry says (`crates/editor-core/src/gesture.rs`, `geometry.rs`). From that the Mac has, and egui lacks:
  - a drag on an automatic route's corner or leg (B155; `docs/BUGS.md:776`: "egui ... can't drag an automatic corner");
  - bend points shown only on hover or a selected end (B158; egui "still draws a handle at every bend point, always");
  - the core's zoom (`canvas.zoom`), which egui's snarl ignores;
  - the core's in-place field editor (`row.edit`, `PlumCraftKit/RowEditor.swift:65`) and in-place names (`PlumCraftCanvas/NameField+AppKit.swift`), where egui uses small windows;
  - measured rows and header parts, so `geometry.locate {row}` and 14 conformance steps (`only: rows`) never run on egui (egui audit D5).
- **egui:** egui-snarl (`crates/ui/src/canvas.rs:1-20`); it already sends double clicks as `ui.gesture {kind: doubleTap}` and draws the scene's faces, footers and rows.
- **Kind and size:** mixed, L as a whole. Each listed item could also be done inside snarl (S to M each), at the cost of a second hit-test that drifts from the core's.

### 18. Several documents per process

- **Mac:** `native/apple/PlumCraftMac/App/DocumentWindows.swift:1-30`: one core, a window per document (`platform.document_windows`); New and Open make new windows; tabs, the Window menu, a close sheet per document.
- **egui:** one document per process; New and Open replace the graph after the core's save question (`crates/ui/src/engine_view.rs:358`).
- **Kind and size:** shell. M if New, Open and a drop start a new `plumcraft-editor` process when the current graph is touched; L for several documents in one process.

## By decision, not gaps

| Item | Mac | egui |
|---|---|---|
| Share sheet for a graph or value (`graph.share`, `value.share`) | system picker | the core refuses: "Sharing isn't available in this editor" (`canvas_cmds::SHARE_UNAVAILABLE`, `crates/ui/src/popouts.rs:84`) |
| Share Result node (FR9) | its footer line opens the picker | drawn disabled with the core's reason and warning (`crates/ui/src/canvas.rs:1319-1324`, `params_view.rs:148-150`) |
| Values dragged out of a pop-out (`value.export`) | built | none: winit can't start a drag out of a window |
| Photos as a Browse source | the open panel lists Photos | n/a on Linux |

## What egui has that the Mac lacks

- **Viewers:** text Find (`crates/ui/src/viewers/basic.rs:146`) and line numbers; PDF pages (`viewers/pdf.rs`); XML outline (`viewers/xml.rs`); Document; mesh and STL (`viewers/mesh.rs`); a wire's value as a hover preview. No `NSTextFinder`, PDFKit or mesh view exists in `native/apple`.
- **The Watched side panel** (`crates/ui/src/lib.rs:1434`); the Mac dropped it for pop-outs by decision (N3 exit card 14).
- **Engines:** Attach Engine (`engine.attach`, no Swift caller), `engine.switch` and `engine.add` from egui's command line, the headless `run`, `check`, `tidy` and `nodes` subcommands, a `.zip` bundle as the argument.
- **Commands egui calls itself that no Swift code sends** (from the 2026-11-28 appendix, rechecked by `grep`): `node.fields`, `output.label`, `net.move`, `wire.labelAt`, `bundle.reset`, `view.peek`. Some may reach the Mac through the core's gestures and menus; not traced.
- **The net tag's double click** cycling the driver and each use; the application value-editor registry an embedding app fills (`value_editors::register`).
- **Hover help:** egui's palette and face tooltips were the model for B189; parity now, both reading the core's words.

## Open bugs that touch egui or Linux

| Bug | What | Effect on egui |
|---|---|---|
| B195 | The mask editor has no picture until the whole run ends | In the core; will show once egui has a mask editor (gap 16) |
| B163 | "The graph has N problem(s)" stayed after the engine was added | Core fix made; open until seen in the application; any shell |
| B154 | Views of arrays regressed on the native shells | egui is the reference here; most slices done; the umbrella stays open |
| B157 | `bytes_held_elsewhere_are_shared_not_read_again` failed once on the Linux test host | Linux test flake (media) |
| B144 | `a_shared_remote_refuses_md5_uploads` failed in full runs on the Linux test host | Linux test flake (text uploads) |
| B132 | `plumcraft-text` conformance `off_the_run_path` failed on the Linux test host | Linux test flake |
| B131 | egui's `scrolling_in_past_the_picture_asks_for_detail_once` failed once | egui kittest flake (`crates/ui/tests/kittest_viewer_tools.rs:257`) |
| B178 | CI gate fails in setup-uv's cache clean-up | Linux CI only |
| B187 | Tests read commonkit's policy file from the real store's folder | Every platform's tests; the fix is commonkit's |

Leftovers recorded as "not done" for egui in fixed bugs: B155 and B158 (gap 17), B159 (gap 7). B152 says egui's Table viewer shows "no table" for an array marked as a table; since FR6 slice 1 egui reads it with `Table::of` (`crates/ui/src/viewers/basic.rs:38`), so it is probably fixed. Not checked by running.

Open bugs not touching egui: B176, B143 (Windows); B181, B170, B140, B139, B138, B137, B85 (Apple); B124.

## What could not be determined

- Nothing was launched, so every "egui has nothing" is from reading `crates/ui/src` and `apps/plumcraft-editor/src`, not from a window.
- Whether the Mac reaches `node.fields`, `output.label` and the other egui-only commands through core gestures was not traced.
- Whether egui's own settings and status bar are wanted to stay (they predate the core's models) is the maintainer's call; 11 and 12 assume the core's model wins, as it does on every native shell.
