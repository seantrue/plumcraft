# Windows against the Mac: what Plummer for Windows lacks (2026-12-04)

A read-only audit of `main` at `91e9c0a`. The Mac app (`native/apple/PlumCraftMac` on the Swift kit `native/apple/PlumCraftFFI`) is the reference; the Windows app is `native/windows/src` (C#, WinUI 3). Nothing was built or launched: every finding is from reading the code, `docs/STATUS.md`, `docs/BUGS.md`, note 24 and `git log --since=2026-11-27`. File:line references are at `91e9c0a`.

## How to read this

- **Core-driven:** the core already sends the data or runs the command; the C# only has to draw it, decode a field, or forward a gesture.
- **Shell logic:** the Mac does real work in Swift (maths, drawing, OS integration) that has to be ported or written for Windows.
- **Size:** small (under a day), medium (a few days), large (a week or more). Launch and person-check time on the Windows VM is extra.
- Paths: `Mac/` is `native/apple/PlumCraftMac/App/`, `Kit/` is `native/apple/PlumCraftFFI/Sources/`, `Win/` is `native/windows/src/`.

## 1. The earlier audit's Windows list, checked again

The list is "(b) Missing on one platform: Windows" in `claude-debug/native-parity-2026-11-28.md`.

| # | Item | Now | Evidence |
|---|---|---|---|
| 1 | B176: a running node never shows `progress`; two edit-half cases fail | Still missing (open) | `docs/BUGS.md:44`; nothing in `Win/` changed since. B196's fix (per-fragment publisher, core) has not been tried against it |
| 2 | Curves and mask editors | Still missing | `Win/PlumCraft.App/CoreWindows.cs:38` opens every `editor:` key as a `ReportWindow` (the core's JSON window, `CoreWindows.cs:208-230`) |
| 3 | Several pictures share one zoom; B159 zoom kept item to item | Still missing | `Win/PlumCraft.App/Viewers.cs:631` (`ArrayPicturesViewer`, plain images); `Viewers.cs:536-561` resets the view on every update; no `zoomAsk` in the C# pop-out model |
| 4 | Share sheet | Still missing | `Win/PlumCraft.App/App.xaml.cs:126-129` sets `platform.share = false`; `Asks.cs:69` answers `share` with an error; no `DataTransferManager` anywhere |
| 5 | B151: About's build | Partly done | B192 and B193 removed the stale label (`docs/BUGS.md:346-352`), but About (`Win/PlumCraft.App/DocWindow.cs:513-530`) never shows `build.line`, and the app sends no `app.built` stamp |
| 6 | B155 and B158: a wire's route dragged, the wire following its bend | Still missing | `Win/PlumCraft.Models/Messages.cs:270` has no `Route` drag kind; `Win/PlumCraft.Core/Native.cs` binds no `plum_drag_wire` (the only C ABI call the Mac binds that Windows does not); `CanvasView.cs:435,541` handles `Bend` only |
| 7 | Table column widths dragged | Still missing | `Win/PlumCraft.App/Viewers.cs:826-962` computes widths once; no drag handle |
| 8 | Files dropped in | Still missing | no `AllowDrop` or `Drop` handler in `Win/` |
| 9 | `.plum` association | Done (installer), MSIX not | `packaging/plummer.iss:52,61-69` registers `.plum` (Inno Setup, task `plumfiles`); `Win/PlumCraft.App/Options.cs:82` opens path arguments. The project is still unpackaged (`PlumCraft.App.csproj:22`, `WindowsPackageType None`); MSIX (note 24 section 23, card 9) is not built, and nothing is signed |

## 2. The gap list: Mac features Windows lacks

Ordered by dependency, then size. "Mac" is where the reference lives; "Windows" is what is there now.

| # | Gap | Mac (reference) | Windows now | Kind | Size |
|---|---|---|---|---|---|
| G1 | B176: no `progress` state on a running node; edit half 42 of 44 | the faces animate run states; Mac conformance 86 of 86 | open bug; `docs/BUGS.md:44-51`; agent's reading: how the shell pumps the core's events | shell logic (diagnose the event pump) | small to medium |
| G2 | Shared commonkit store (2026-12-03): env `COMMONKIT_STORE_ROOT` wins, then `--store-root`, then an app setting (`CommonkitStoreRoot`), then commonkit's default root | `Mac/AppMain.swift:167-193`; `Kit/PlumCraftShell/ShellCore.swift:110-114` keeps an inherited variable | `Win/PlumCraft.Core/ShellConfig.cs:35` always overwrites `COMMONKIT_STORE_ROOT` with `%LOCALAPPDATA%\Plummer\store`, so Windows is the one desktop that does not share commonkit's store (`%LOCALAPPDATA%\commonkit\store`, `docs/guide.md:272`) | shell logic | small |
| G3 | B194: a second Edit Mask… / Edit Curves… brings the open editor forward (`view.windows.editorsRaised`) | `Mac/Popouts.swift:922-938`; `Kit/PlumCraftModels/Scene.swift:220` | `Win/PlumCraft.Models/Scene.cs:175-190` has no `EditorsRaised`; `CoreWindows.cs:34-48` never re-activates an open window | core-driven | small |
| G4 | Undo and Redo from a core window (value editor, Parameters, Cache Report) undo the document | `Mac/Popouts.swift:875-908` (`CoreUndoManager`), `Popouts.swift:995-1015` | `Win/PlumCraft.App/CoreWindows.cs:188-200`: a panel window handles Escape only; Ctrl+Z there does nothing | core-driven (forward `edit.undo`/`edit.redo`) | small |
| G5 | B151: About shows the build line; the app stamps `app.built` | `Kit/PlumCraftShell/ShellCore.swift:17-18,66,202-224`; `Mac/Settings.swift:106-125`; `native/apple/stamp-build.sh` | `Win/PlumCraft.App/DocWindow.cs:513-530` lists `version`, `parts`, `engine` only; no stamp in the build | core-driven display plus a build step (MSBuild or `packaging/windows-plummer.sh`) | small |
| G6 | Graph files dropped on a window open | `Mac/GraphDocument.swift:140-166` (`DropView`) | nothing | shell logic (call the core's open per file) | small |
| G7 | Table column widths dragged | `Kit/PlumCraftShell/Viewers.swift:671-712` | `Win/PlumCraft.App/Viewers.cs:826-962`, fixed widths | shell logic | small |
| G8 | A `.plum` opened from Explorer joins the running app | NSDocument opens it in the running app | each double-click starts a new `Plummer.exe` with its own core (no `AppInstance` redirect in `Win/PlumCraft.App/App.xaml.cs`) | shell logic | small to medium |
| G9 | B159: a pop-out keeps its zoom and view from item to item; a script's `viewer.zoom` reaches it (`popout.get` `zoomAsk`) | `Kit/PlumCraftShell/PictureZoom.swift` (80 lines); `Mac/Popouts.swift:194-260,440-475` | `Win/PlumCraft.App/Viewers.cs:536-561` resets to fit or 1:1 on every update; the C# pop-out value has no `zoomAsk` field | shell logic (port `PictureZoom`) plus one model field | medium |
| G10 | An array's several pictures share one zoom, pan and probe (note 26 slice 2) | `Kit/PlumCraftShell/Viewers.swift:1326-1400` (`SharedZoomPictures`) | `Win/PlumCraft.App/Viewers.cs:631-697`, separate fixed images | shell logic; after G9 | medium |
| G11 | B155 and B158: a right-angled route's corner or leg dragged (`route` drag), the wire drawn live as the core says (`plum_drag_wire`), bend dots shown only when wanted | `Kit/PlumCraftCanvas/CanvasDrag.swift:114-205`, `BendRings.swift`, `Kit/PlumCraftKit/CanvasLink.swift:175-190` | `Win/PlumCraft.Models/Messages.cs:270` (no `Route`), no `plum_drag_wire` in `Win/PlumCraft.Core/Native.cs`, `CanvasView.cs:435,541` (bend outline only) | mostly core-driven (the path comes from the core); C# binds the call and draws the live path | medium |
| G12 | Share (decision 3A: Windows' own share panel). Three entry points: File › Share… (`graph.share`), a pop-out's Share… by its button (`value.share`, B186), a Share Result node's line (`node.share`, FR9, `files` list). A dismissed panel cancels the ask (B184) | `Mac/Asks.swift:361-420` (picker and anchors); `Kit/PlumCraftShell/Viewers.swift:274-278,2111-2130` (`ShareAnchor`); `Kit/PlumCraftCanvas/LayerCanvas.swift:1533` (`shareRect`) | `App.xaml.cs:129` `share = false`; `Asks.cs:69` error; the pop-out's Share… button is drawn disabled (`Popouts.cs:241-249,421-427`) | shell logic (`DataTransferManager` through `IDataTransferManagerInterop` on each window's HWND; files as `StorageFile`s) | medium |
| G13 | FR9: the Share Result node's "Share Result…" footer line drawn and measured (footer kind `share`, dim with its reason when it cannot share) | `Kit/PlumCraftModels/Scene.swift:649,669`; `Kit/PlumCraftCanvas/FaceRenderer.swift:341-342`, `FaceLayout.swift` | `Win/PlumCraft.Models/Scene.cs:40` has no `Share` in `FooterWord`; `Win/PlumCraft.App/Canvas/FaceLayout.cs:256` skips unknown kinds, so the line is not drawn and `geometry.locate {part: "share"}` has nothing to aim at | core-driven (the tap is the core's `FooterTap`) | small; useful only with G12 |
| G14 | The curves editor (decision 5A: C# on the same core models): channel tabs, On, Reset, Presets, Equalize, the plot with point drag, add and remove, a live preview, one `curves.edit` per lift | `Kit/PlumCraftShell/CurvesEditor.swift:23-60` (`ValueEditorView`, kind from `node.editorData`), `:61-212` (model), `:214-495` (view); `Kit/PlumCraftModels/Curves.swift` (the Rust maths ported, pinned by `crates/proto/fixtures/curves.json`) | the core's JSON window | shell logic: a C# port of `Curves` with the shared vectors as tests, plus the editor view; edits are core commands | medium to large |
| G15 | The mask editor: brush tools Mask, Erase, Paint; Size, Hardness, Flow, Density; Level (Mask moves towards a grey); Unmasked (alpha view); Grey (Paint); View Alpha, Mask or Picture, cycled by `\`; `x` swaps Mask and Erase; keys 1-9 set Level 0.1-0.9, 0 sets 1; `[` and `]` size; Fit, Clear; zoom and pan; the stroke drawn live with the ported brush, then one `mask.stroke {level}` per lift; Undo and Redo from the canvas | `Kit/PlumCraftShell/MaskEditor.swift:69-410` (model, `recomposite` at `:296`, `MaskView` at `:410`), `:430-516` (controls), `:624-765` (AppKit canvas, keys at `:661-676`); `Kit/PlumCraftModels/Masks.swift` (the brush, pinned by `crates/proto/fixtures/masks.json`, 12 vectors) | the core's JSON window | shell logic: a C# port of `Masks` with the shared vectors, the edit file reader (PNG to canvas, by pixel hash), compositing, the canvas and keys | large |
| G16 | An application built on the shell: its own library's engines and file openers registered before the core opens, its build stamp (`plumcraft_ffi::app::set_build`), `dirs.bundled` | `Kit/PlumCraftShell/ShellCore.swift:91-130` (`AppLibrary`, `PlumAppLibrary`) | not possible: `docs/shell-interface.md:255` says "Android's and Windows' kits take only PlumCraft's own library" | shell logic (load an application's DLL in place of `plumcraft_ffi.dll`, call its entry before `plum_core_open`) | medium |
| G17 | Packaging: Mac is a Developer ID-signed, notarized app; MSIX decided for Windows | `native/apple/release.sh`; note 24 sections 23 (card 9) and 24 | Inno Setup installer, unsigned (`packaging/plummer.iss`, `packaging/windows-plummer.sh`); `WindowsPackageType None` | packaging | medium |

Not gaps (checked): hidden shadowed nodes and the promoted inputs' Help Line…, Minimum… and Maximum… are the core's palette and menus, which Windows draws as it gets them (`NameEdit` is the same shape on both, `Win/PlumCraft.Models/Scene.cs:208`). B196's fix is in the coordinator only. B189 hover help was launched on Windows (`docs/STATUS.md:17`). B180's checkboxes (`Win/PlumCraft.App/Picks.cs`) and B185's review prompt (`Asks.cs:183-200`) are built and compiled, but the checkbox flyout and the review as a person sees it were never looked at on Windows (`docs/BUGS.md:419,448`). Paint Mask's Feather and Invert are node parameters, so Windows has them.

## 3. Dependencies

- G3 (raise) and G4 (undo from a core window) are cheap and both editors need them; do them first.
- G14 and G15 need a value-editor host on Windows like `ValueEditorView`: ask `node.editorData`, open the native editor for `curves` or `mask`, else the core's window. Build it once with G14 (the smaller editor), then G15 on it. G15 also hits B195 (open, every shell: the editor waits for the whole run before it has a picture).
- G13 is only worth drawing once G12 makes `platform.share` true; until then the core marks the Share Result line faded with its reason, and Windows drops it.
- G10 builds on G9's kept-zoom type.
- G1 blocks the Windows conformance edit half and the N5 gate; G11 and G13 each add conformance cases the Windows runner should pass, so G1 first makes those runs meaningful.
- G8 and G17 overlap: MSIX gives file-type activation and single-instance redirection together; with Inno Setup it is `AppInstance.FindOrRegisterForKey` plus `RedirectActivationToAsync`.

## 4. Open bugs that are Windows-only

| Bug | Title | Note |
|---|---|---|
| B176 | A running node's face is never seen in "progress"; two conformance cases fail | G1 above |
| B143 | The case "the engine's run changed while it goes" failed once on the Windows VM | a flaky case; proposed fix: a run that cannot finish by itself (`text.gate`) |
| B99 | "A kind chosen from a dropped wire's palette…" failed against the Windows app: the item had no port | seen three times on ARM64; cause not found |
| B92 | A sound popped out by a double click on its pin started playing by itself, twice | Windows' audio viewer (`n5-gate`) |
| B96 | Wire tiles' moiré at low zoom differs from per-wire drawing | observation, low priority |
| B55 | A Plummer process stuck unkillably on the test VM; the console session stopped starting programs | VM-side; kernel `LiveKernelEvent 1cc` |
| B54 | The app ended once with a stowed exception during the read half | `CoreMessagingXP.dll`, `E_INVALIDARG` |
| B52 | `CoreFlow.ManyRequestsInFlightAndWakesCoalesce` failed once: engine still connecting | fix decided ("make the test wait"); not closed |

Also open and touching Windows but not Windows-only: B154 (array views: Windows' chart painters, colour-by-value tints and Compare's difference picture built for slices 2 to 8 and never seen).

## 5. What Windows has that the Mac lacks

| Item | Windows | Mac |
|---|---|---|
| Zoom keys go through the core's `canvas.zoom` | `Win/PlumCraft.App/Canvas/CompositionCanvas.Drag.cs:300` follows `view.zoom` | ⌘+ ⌘− ⌘0 are Swift's own (`Kit/PlumCraftCanvas/CanvasView+AppKit.swift:240-241`, `Mac/MainMenu.swift:234-235`); the earlier audit's (a) 6, still so |
| Opening a bundle (`.zip`) | built (earlier audit, section 2) | missing: no zip type declared |
| Autosave | works (C) | none, by decision (explicit Save) |
| The canvas to accessibility: each face a list item with its pins | `Win/PlumCraft.App/Canvas/CanvasPeer.cs`, `CompositionCanvas.Access.cs` | the canvas is one element (`CanvasView+AppKit.swift:108`) |
| A live high-contrast switch, touch and pen on the canvas | `Win/PlumCraft.App/Appearance.cs`, `CanvasView.cs` (`pencil: true`) | contrast and motion at launch; no touch |
| One `--root` folder for every root, Python engines when `uv` is found | `Win/PlumCraft.Core/ShellConfig.cs:28-43,87-97` | separate folders; Python always declared |
| The installer installs the `plumcraft` command-line tool and an optional desktop icon | `packaging/plummer.iss` (decision 9A, note 24 section 26) | the Mac DMG has no command-line tool |

## 6. Verification debt on Windows (not gaps, but unproven)

- Built for slices 2 to 8 of the array views and never seen: the chart painters, colour-by-value tints, Compare's difference picture (`Bench.Panels.cs` walks them and has never been run).
- B180's checkbox flyout and B185's review prompt, as a person sees them.
- The Mac's person check has steps for the mask and curves editors (`mask_step`, `curves_step`), the share picker's dismissal (`share-close`), the editor link (B194) and hover help; `native/windows/person-check.ps1` will need the same steps once G3, G12, G14 and G15 exist.
