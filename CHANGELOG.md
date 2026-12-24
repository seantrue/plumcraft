# Changelog

## Unreleased

## 0.8.4 (2026-12-24)

A version for applications to pin; Plummer itself is not released at it (the maintainer: "Don't release plummer"), and nothing is published to crates.io or PyPI.

- **Palettes on Windows** (note 31, #295): the swatch strip on the node's face and in the parameters inspector, the palette editor and the Palette viewer. A flyout's keys no longer reach the document window's shortcuts (Tab in an open color picker opened Add Node), and a palette widget's colors are read (#292).
- **A palette swatch's pick is kept on the Mac** (#296; the maintainer: "Adding colors to an empty palette always lands as #808080 after selecting something else in the color wheel"). The pick was sent from a view callback SwiftUI never made, so every one was lost. The Mac and iPad inspectors keep their rows while a picker is open.
- **Windows' color pickers stay on screen** (#296): the inspector's, the node face's and Settings' are fitted to the screen, not to the window.
- **A value already computed is shown without a new run** (B203, #289), a value from the run still in flight when it ends (B204, #290), and at once where the engine can (`LivePeek`, #291).
- **An application's own commands and forms in the native apps** (#294): `plumcraft_ffi::app::App` takes `commands` and `forms`, so what an application adds to the egui editor's menus reaches the native shells too.

## 0.8.3 (2026-12-11)

The editor and its shells; the crates are 0.8.3 in version only and are not published to crates.io with this release. The Python SDK is not part of it. Installers: Plummer for the Mac (notarized DMG) and Windows, and the egui editor for Linux.

- **Palettes** (note 31; the maintainer: "Add a widget for editing a palette (adding, removing colors, editing the value of a color). Edited palettes should be saved with/along a graph. Add a data display mode for palettes."). A new core type, `PALETTE` (a JSON list of `#rrggbb`). The array engine's **Edit Palette** (`array.edit_palette`) takes an optional r,g,b table on `start` (an engine's palette, such as the research software's Pigment Palette) and gives one out on `palette`, so it sits between engines' palettes: the wired table passes through unchanged until a colour is edited, and the edits are saved in the `.plum` as the node's value. Its face has a swatch strip (add, remove, pick a colour, Reset to the incoming palette) and a larger editor window; a Palette viewer, and an r,g,b table of up to 256 rows shows as a swatch strip in its thumbnail. On the Mac, the iPad and the egui editor; Windows reads it but has no palette editor yet. New commands `palette.add`, `palette.remove`, `palette.set`, `palette.move`, `palette.replace` and `palette.reset`.
- **Breaking, small:** `plumcraft_proto::catalogue::Media` has a new variant, `Palette`, so an exhaustive match on it needs an arm; `plumcraft_editor_core::scene::Widget` has new fields, `colors` and `colors_from`, so a struct literal of it must add them.
- **About names the application and lists its engines** (B201, #285). The Mac shell takes its name from its bundle, so an application built on it (such as PlumImpress) is no longer "Plummer" in About, the app menu or its alerts; `app.about` gains `engines`, which both shells' About list.
- **A Windows checkout builds** (#284): the repository's 99 symlinks are copies, listed in `shared-copies.txt` and kept equal to their sources by `scripts/check-shared-copies.sh` in CI. Before, Git for Windows (and Cargo's checkout of PlumCraft as a git dependency) wrote each as a text file, and `plumcraft-array`'s build failed.

## 0.8.2 (2026-12-07)

The editor and its shells; the crates are 0.8.2 in version only and are not published to crates.io with this release (the maintainer: "Patch, no crates"). The Python SDK is not part of it.

- **An inserted graph lands just below what is there, and the view goes to it** (B199, B200, #280; PlumImpress's B21, "can't insert a second graph component"). A second insert was placed 200 points below the lowest member of a collapsed group, far below its face, and the view didn't move, so it seemed not to happen. An insert now goes `BELOW_GAP` (80) below the lowest face shown, a collapsed group counting at its face, and the shells centre the view on what it made (`view.reveal`).

- **Plummer for Windows: a smaller installer, with the command line** (the maintainer's 8A and 9A). The app references the Windows App SDK's components it uses in place of its metapackage, so the folder no longer carries the SDK's AI, ML and Search parts (ONNX Runtime, DirectML, `Microsoft.Windows.AI.*`, Workloads; 63 files, 56.6 MB): the installer is 76.1 MB (was 90.4), the zip 114.4 MB (was 133.0), installed 287 MB (was 330.5). `plumcraft.exe`, the command line, is installed beside `Plummer.exe` (not on PATH) and finds the text engine there.
- **Windows About tells builds apart** (B192, B193): no stale build label ("n5-slice3"); built from a git clone, About gives the commit (`Built … · shell <commit>`). `packaging/windows-plummer.sh` says to build from a clone with symbolic links.
- **Windows hover help, launched** (B189): compiled and checked in the installed app: tooltips over a face's row value, caption and pins, the title, the inspector's controls and the palette's entries, and Node Help…. The Windows person check's separate-process step reads the Engine menu (B191).

- **`register` and `unregister` follow `$PLUMCRAFT_ENGINE_FOLDER`** (B188, #251), in the Python and Rust SDKs: `--folder`, else the variable when it names a folder, else `~/.config/plumcraft/engines`. Before, a script that pointed an editor at a scratch folder and ran an engine's `register` wrote to the person's own folder.

- **Hover help everywhere it makes sense** (B189; the maintainer: "The hover text only ops over the field name (used to happen over value)"). A parameter's help shows over its value as well as its name, in the Mac's parameters popover (every widget kind) and the Windows inspector; over a face's parameter name, its output pins and labels and a node's title on the Mac, the iPad (pointer and Pencil) and Windows; on palette entries (the core now sends each kind's description); and an inherited row keeps its port's help. On the iPad every row of the parameters inspector shows its help under it, and each node has an info button (ⓘ, left of ⋮) that opens what the node does and each port's help; the same is Node Help… in every shell's node menu. Windows' part is written, not compiled.
- **Additions to the shell interface:** `palette.items`' items have `hover` and `description`; the command `node.help`, the method `help.get`, the scene's `view.windows.help`, the face part `info` (hit part 11), and a Save Result… footer line's `hover`.
- **Breaking, small:** `plumcraft_editor_core::scene::Footer::Save` has a new field, `hover`, and `windows::Windows` and `shell_schema::PartsReport` new fields (`help`, `info`), so a pattern naming `Save`'s fields needs `..` and a struct literal of either needs the field; `plumcraft_session::view_cmds::Views` has a new field, `help`.

- **Help on every port of the text and audio engines** (B190): every input, parameter and output says what it is and does, with its unit and range where they matter; SoundCraft's effects carry a sentence for each parameter in place of a bare unit. Every node is described, and the SDK's building blocks (Vary, sequences, files) have help on their outputs in both SDKs. The array engine's two-word tips say more, and the `text`, `audio` and `array` families are declared, so the editor can show a family's name and purpose with a node's help.
- **Additions to published interfaces, no breaks:** `plumcraft_engine::help::gaps` lists what a catalogue's help lacks (engines in this repository test with it; it is not a conformance case); `Engine::with_family` declares a family; `plumcraft_text::FAMILY` and `plumcraft_array::FAMILY`. The Python SDK: `Engine.families` and `with_family`, and an output's `Annotated[T, Port(label=..., tooltip=...)]`.
- **Packaging: the egui editor is built for Linux only, and Windows' installer is Plummer's.** `packaging/windows-plummer.sh` and `plummer.iss` make `Plummer-VERSION-windows-x86_64-setup.exe` (per user by default, Start menu, optional desktop icon, `.plum` opened by Plummer; unsigned, so SmartScreen warns) and a zip, with the core and the text, array, audio and craft engines beside `Plummer.exe`, which now has the app's icon. `packaging/windows.sh`, `plumcraft.iss`, `macos.sh`, `Info.plist.in` and `assets/app-icon/PlumCraft.icns` are gone; `release.sh` builds no egui image on a Mac (the Mac's release is `native/apple/release.sh`) and builds Plummer on `--windows-host`.
- **Breaking, small:** `plumcraft_editor_core::scene::Footer` has a new variant, `Share`, and `scene::Inputs` a new field, `share`, so a match on `Footer` needs an arm (or a wildcard) and code that builds `Inputs` with a literal must add it; `invoke::Then::Shared` holds `files` (a list) where it held `file`; `geometry::FooterTap` has a new variant, `Share`; `plumcraft_session::convert::Expanded` has a new field, `shares`.
- **A Share Result node** (FR9, #239; the maintainer: "1 yes, 2 any value, core node, warning on \"share result\" for unsupported", and "same format as \"Save ...\" node"): a core node, `core.share`, in the palette under Building blocks › Share, beside Convert. It takes any value on its one input; its face has a format row, whose choices are the formats Save Result… offers for that value with the same default, and a Share Result… line (also in its menu). Pressed, the engine that made the value writes it in that format to a file of its own, and the system's share sheet opens on it by the node's line; a share cancelled leaves no file behind. A run leaves the node out: no engine knows it. Where there is no share sheet (the egui editor, Windows today) the button is disabled with the reason and the node shows a warning; a run is not failed by it. Launched on the Mac and the iPad simulator; Windows reads it with no change and shows the warning (not built here). New command `node.share`; the `share` ask carries `node` and `files`.

## 0.8.1 (2026-11-28)

The crates and the Python text twin are 0.8.1. The Python SDK (`plumcraft-engine`) is not part of this release: 0.3.1, below, was released on its own on 2026-11-28, and the SDK's half of B180 (Vary Choices declaring `multichoice`) waits for its next release. A patch in name; two small breaks to the Rust interface of published crates are listed first.

- **Breaking, small:** `plumcraft_editor_core::scene::Widget` has a new public field, `no_choices`, so code that builds a `Widget` with a literal must add it (`no_choices: None`); `scene::widget` builds one as before. `plumcraft_ui::params_view::fed_choices` is gone: `fed_port` (the core's `scene::fed_port`, re-exported there) answers the port itself, whose `choices` are what `fed_choices` returned.
- **Several picks are checkboxes in every shell** (B180): a `multichoice` port with no choices of its own (Vary Choices' `values`) takes the choices of the input it feeds, and shows them as checkboxes, several at once: in egui (the node's face and the parameters panel), the Mac (a popover from the row, and the inspector), the iPad (a checkmark list) and Windows (changed in source, not yet built or launched). Until now the core gave such a port no choices, so every native shell, and egui's face, showed a text box. Unwired, the widget says there are no choices yet (`noChoices`, `docs/shell-interface.md`) and takes the picks typed, comma-separated. The Rust SDK's Vary Choices declares `widget: "multichoice"`.
- **On the Mac, a value's Share opens on its pop-out** (B186): the picker came up on the graph's window; it now opens by the Share button of the pop-out it was pressed in (the `value.share` ask names its `popout`). With a pop-out in front, the menu bar's File › Share… follows the pop-out's graph.
- **A cancelled value share leaves nothing behind** (B184): the copy of the value written for the share is removed when the share is cancelled, and each share writes into a folder of its own. A share the core ends first also closes the Mac's picker (not launched).
- **On the iPad, a value's Share in its pop-out shows the share sheet** (B184): it was presented from the graph, which was already showing the pop-out, so it could fail to appear; it now comes up over the pop-out. Share… for a graph and for a value was launched on the Mac and the iPad and brings up the system's share sheet with the right file; a person's dismissal of the Mac's picker with Escape or a click away has not yet been seen.
- **Windows: the status line is fitted again when its window is made narrower** (B177, listed as known in 0.8.0).
- **`async-executor` 1.14.1 in the lockfile** (B179), in place of 1.14.0, which crates.io withdrew (a use-after-free, by its changelog): `cargo install --locked` of `plumcraft-editor` or `plumcraft-view` 0.8.0 on Linux took 1.14.0, through the egui editor's accessibility support.
- **A graph from elsewhere is held for review in the Mac, iPad and Windows apps too** (B185, Windows changed in source, not yet built or launched): until now only the egui editor asked, and the native apps ran a graph read from a file at once. A graph opened from a file, or a picture opened as its recipe, now waits for the Review prompt (Trust or Cancel) before it runs, as in the egui editor. Approvals are kept beside each app's own preferences (`trusted.json`), not shared with the egui editor; a graph made or saved in the app opens again with no question, an empty graph and the iPad's own samples (unchanged) are never asked about, and a graph a native app saved before this change is asked about once. The prompt now lists what the graph writes, reads and runs on in every shell (the Apple apps showed only its sentence, Windows its raw data). C ABI config: `dirs.bundled`, the application's own folders of graphs.
- **Every graph that ships is a `.plum` file** (FR8): the iPad's samples, the egui editor's demos, the array engine's and the craft packs' demos, `examples/data.plum`, and the demo `plumcraft-engine new` writes (`examples/demo.plum`, named in the manifest and `pyproject.toml` it writes). `register` writes an engine's demo beside its manifest as `<id>.demo.plum` and removes a `<id>.demo.json` an earlier version wrote; the Python SDK's `register` takes a package's `examples/demo.plum`, and `demo.json` from a package generated before. `.json` graphs still open and save back as `.json`. On an iPad that already has the samples as `.json`, those copies stay and are the ones opened.
- **Python SDK 0.3.1** (`plumcraft-engine`; released on its own on 2026-11-28, ahead of these crates): a patch, no API removed.
  - `plumcraft-engine new` writes `examples/demo.plum` (FR8, above), and `register` takes a package's `examples/demo.plum`, else `demo.json`. An engine generated by 0.3.0 keeps its `examples/demo.json` and keeps working.
  - `plumcraft-engine new` writes `plumcraft-engine>=0.3.1,<0.4`: 0.3.1 is the first `register` that finds the `demo.plum` a new engine carries (0.3.0's registers it without its demo).
  - **An engine's acknowledgements name SPDX ids** (B182): without a `License-Expression`, `from_distributions` answered a classifier's or a free-form field's text ("MIT License", "Apache Software License"), which the editor showed as a row apart from "MIT". Classifiers and common field names now map to SPDX ids through a table in the SDK; one that names no single licence ("BSD License") is not guessed, and the package is under `LicenseRef-unknown` with the metadata's own words in its text. A group gives the licence's name.
  - **A new engine's README says where its SDK comes from** (B183): with `--sdk pypi` it said the SDK came from `[tool.uv.sources]` and that the wheel needed a release with `register`. Its SDK section is now written for PyPI, a path or a pinned commit.

## 0.8.0 (2026-11-25)

The crates and the Python text twin are 0.8.0; the Python SDK (`plumcraft-engine`) is 0.3.0. Crates and SDK only: no new installers. A minor version with breaking changes; the ones known are listed, and with 400 commits since 0.7.0 the list may not be complete. Five crates are published for the first time: `plumcraft-editor-core`, `plumcraft-media`, `plumcraft-chart`, `plumcraft-views` and `plumcraft-build-stamp`.

- **Breaking: seven public types are `#[non_exhaustive]`, with constructors and builders:** `PortValue::List`, `NodeFlags`, `WatchRequest`, `Display`, `Rendition::Rgba8`, `scene::Preview::Rgba8` and `RunState`. Code that built them with a literal uses the constructor (`Display::new`, `PortValue::list_with_axes`, `Rendition::rgba8`, …); a match needs a wildcard arm. A later field is then not a break. `NodeDef` and `Port` stay exhaustive in this release and are due the same change in 0.9.0.
- **Breaking, found after the release by building an application against the published crates** (added to this entry 2026-11-25; the crates are as published): `plumcraft_session::About` has a new field, `build`; the editor's `last_error` is an `ErrorLine`, read with `as_deref()`, where it was an `Option<String>`; and a list that a step produced by running once per item now arrives with its axis (`PortValue::list_with_axes`), so a comparison with an axis-less list no longer holds.
- **Nested lists** (capability `lists.nested`, `docs/interface.md` 7.6): a step run once per item keeps each run's list as one item, so a list of lists crosses the interface with its axes; viewers step by run and by item.
- **The editor's core is a crate of its own, with no GUI toolkit:** `plumcraft-editor-core` (preferences, themes as data, the scene, commands, viewers' models, the status line, the acknowledgements) and `plumcraft-media` (values as plain pictures, off the shell's thread). The egui editor is one shell over it; native shells for the Mac, the iPad and Windows, in `native/`, are others over its C ABI (`crates/ffi`, not published). A conformance suite of cases runs against every shell.
- **Views from every port** (capability and op `view.derive`, `docs/interface.md` 10.5): an array offers the views its kind and rank allow (Pictures, Values, Table, Chart, Plot), and Histogram over all its values at any rank, with no node added to the graph. The reductions are `plumcraft-views` (histogram, statistics, N-d slices), written twice, in Rust and in the Python SDK, and held to shared vectors; the engine that made a value answers, and the editor derives the view itself when it cannot. Charts are `plumcraft-chart`, shared by the core and the engine SDK.
- **Save Result** in both SDKs (capability `output.save.question`: a save may ask the person instead of writing), results saved with their recipe and opened again as the graph that made them.
- **Editors in place:** a mask editor and a curves editor in the core, reachable from a node's row and from a group's promoted input; promoted parameters carry the name of the node they came from and can be renamed.
- **An optional status line** in the native shells, with one fitting rule and short forms; **an Acknowledgements window** (capability and op `acknowledgements`: an engine lists the licences of what it is built from), generated from the lockfile with cargo-about.
- **The default graph file extension is `.plum`;** `.json` stays accepted.
- **commonkit 0.3** (the Python SDK needs `pyuncommonkit>=0.3.0,<0.4`).
- **Python SDK 0.3.0:** the view reductions and `view.derive`, Save Result, acknowledgements, a monotonic clock for timings, list items with their axes. `plumcraft-engine new` writes `plumcraft-engine>=0.3,<0.4`; an engine made before keeps working on 0.2 without the new capabilities.
- **Known, not fixed:** in the Windows shell a running node's face is never seen in "progress" (B176), and the status line is not fitted again when an open window is narrowed (B177); neither is in a published crate. `main`'s CI sometimes fails in its cache clean-up after every check has passed.

## 0.7.0 (2026-11-13)

The crates and the Python text twin are 0.7.0; the Python SDK (`plumcraft-engine`) is 0.2.0, with `pyuncommonkit>=0.2.0`. Crates and SDK only: no new installers. A minor version, with breaking changes below.

- **Breaking, for engines made with `plumcraft-engine new`:** those made before 0.2.0 pin `plumcraft-engine>=0.1,<0.2`, and every 0.7.0 editor refuses them at hello; bump the pin to `>=0.2,<0.3`. `plumcraft-engine new` now writes that pin.

- **One hash algorithm per process** (#91, #92, #93; the commonkit hash facade): every handle, plan key, content key, build salt, catalogue digest and craft CAS name is in commonkit's current algorithm (the tree's `HASH` in `.policy.json`, then `COMMONKIT_HASH`, then `b3`), through `commonkit::digest` 0.2. The status bar says which (`hash md5 · policy file`).
- **Breaking:** `Handle::raw(bytes)` and `Handle::nd1(dtype, shape, bytes)` take no algorithm; `Handle::md5_raw`, `Handle::md5_nd1`, `handle::Hasher`, `RunRequest.algo`, `RunRequest::handle_algo`, `Plane.algo`, `run_cmds::algo_for`, `SDK_DIGEST` (now `sdk_digest()`) and the `hash.b3` capability are gone. Build scripts bake `PLUMCRAFT_CODE_DIGEST_MD5` and `_B3`; `plumcraft_engine::code_digest!()` picks.
- **Breaking, on the wire:** a client refuses an engine whose hello doesn't list exactly its algorithm in `data.algos` (D8). Engines from before 0.7.0 list both, or nothing, and are refused.
- An HTTP engine started with `--shared` refuses md5 uploads (D16).
- `plumcraft scan-store ROOT` and `plumcraft scan-store --craft CRAFT_ROOT` list every digest of the other algorithm.

## 0.6.1 (2026-11-10)

The crates and the Python text twin are 0.6.1; the Python SDK stays 0.1.2. A patch: no public API changed. With installers: notarized DMGs for Apple silicon and Intel Macs, a Linux `.deb` and tarball, and a Windows setup program and zip. They are the first since 0.5.0, so they also bring 0.6.0's command forms and array fixes to the app.

- **The wire menu labels every use of an output** (#66): Draw as Label… is gone from a wire's right-click menu, leaving Label All Uses…, so turning a wire into a net label labels each wire from that output, as it used to.

## 0.6.0 (2026-11-08)

The crates and the Python text twin are 0.6.0; the Python SDK stays 0.1.2. Crates only: no new installers. A minor version because `plumcraft_editor::AppConfig` gained a public field. Nothing on the wire changed.

- **Command forms** (#64): an application gives a command a `CommandForm` (`plumcraft_session::commands`: a title, an intro, `FormField`s that are `Line`, `Secret` or `Text` and may be `required`, a submit label, a prefill from the session), registered with `register_forms` or `AppConfig.forms`. Invoked from a menu or a shortcut, the command opens its form (`plumcraft_ui::form_view`) and runs with the fields as params; a refusal is said in the window. The control channel, scripts and the CLI still name the params.
- **Array Simplex and Stretch follow the kernel library's device kernels** (#62).
- **`release.sh --upload`** reuses an existing tag when only docs, `packaging/` or `.github/` changed since it; CI skips changes to `packaging/` alone (#61).
- **Breaking:** an `AppConfig { … }` literal without `..AppConfig::default()` needs `forms`.

## 0.5.0 (2026-11-06)

The crates and the Python text twin are 0.5.0; the Python SDK stays 0.1.2. Crates only: no new installers. A minor version because `plumcraft_craft`'s `Manifest` and `Report` gained public fields and the canvas's `hover_wire` changed type. Nothing on the wire changed.

- **Ports preview their value** (#52, B14): hovering an output, wired or not, or a wired input shows its value; a click watches it.
- **Any value as bytes, and bytes as an array** (#53, B15):
  - The array engine has To Bytes, Slice and Bytes as Array.
  - A converter from `ANY` is Convert's last resort, so every type reaches ARRAY.
- **Anything tabular to a Table** (#55, B16):
  - JSON to Table and Table to JSON, in the text engine and its Python twin.
  - CSV readers take a tab or a semicolon as the separator.
- **Craft packs:**
  - The latest apps' new parameters (#57).
  - Packs are versioned against their app (#58, B17): `pack_version`, `app_versions`, `packs/<id>@<tag>.toml`, chosen by the app's version.
- **CI** skips changes that only touch bookkeeping Markdown (#51).

## 0.4.0 (2026-11-06)

The crates and the Python text twin are 0.4.0; the Python SDK stays 0.1.2. Crates only: no new installers. A minor version because `plumcraft_session::commands::Hooks` gained a public field.

- **Status bar messages** (#47):
  - The status bar's messages are chips with a background by severity, in the ordinary text colour, most serious first.
  - One cut short or left out shows `more…` (`+N more…`).
  - Clicking it, or a message, opens the Messages window (`view.messages`, View › Messages), with every message in full.
  - `Hooks::status_tone` says how serious an application's segment is.
- **Breaking:** a `Hooks { … }` literal without `..Default::default()` needs `status_tone`.

## 0.3.1 (2026-11-06)

The crates and the Python text twin are 0.3.1; the Python SDK stays 0.1.2. Crates only: no new installers.

- **Pack operations in the Rust SDK** (#45): `Engine::with_pack_op` registers a handler for an `x.<pack>.<op>` operation (spec 15) and advertises it as a capability; the host answers it, and the coordinator routes it to the engine that offers it (or the one `params.engine` names).

## 0.3.0 (2026-11-06)

The crates and the Python text twin are 0.3.0; the Python SDK stays 0.1.2. Crates only: no new installers. A minor version because `plumcraft_session::commands::Hooks` gained public fields.

- **Hooks for an application of the editor** (#43):
  - `Session::connection()` gives an application's commands the window's engines.
  - `Hooks::node_overlays` puts the application's text in a node's footer and its value in the Watched panel.
  - `Hooks::wire_marks` labels wires.
  - `Hooks::status` adds a status-bar segment.
- **Breaking:** a `Hooks { before, after, hold_runs }` literal needs `..Default::default()`.

## 0.2.4 (2026-11-05)

The crates and the Python text twin are 0.2.4; the Python SDK stays 0.1.2. Installers for macOS (Apple silicon and, new, Intel), x86-64 Linux and x86-64 Windows. The release is tagged `plumcraft-v0.2.4`, for the app and the crates alike (earlier app releases were `app-vVERSION`).

- **An STL viewer:** STL files (binary or ASCII) open as a shaded mesh to turn and zoom (viewer id `mesh`). The reader and the renderer are adapted from SolidCraft (MIT; `THIRD-PARTY.md`).
- **Engine menu:** with Pick Engines Automatically on, an engine is one item that starts it the fastest way it can be hosted.
- **Windows: one store for Rust and Python.** commonkit 0.1.1 and pyuncommonkit 0.1.1 give both languages the same default store on Windows (`%LOCALAPPDATA%\commonkit\store`, 2 GB). Before, the Python engines used `\dev\shm\commonkit` on the current drive.
- **Packaging:** `release.sh` on a Mac builds an Intel DMG (`PlumCraft-VERSION-macos-x86_64.dmg`) beside the Apple silicon one, and uploads both. `macos.sh` checks every binary's architecture. The Intel DMG hasn't been run on an Intel Mac yet.

## 0.2.3 (2026-11-05)

The crates and the Python text twin are 0.2.3; the Python SDK stays 0.1.2.

- **Behaviour changes in the editor:**
  - **Three themes:** Paper (warm light, the new default), Pewter (mid grey) and Dusk (dark) replace Medium and Dark. Preferences that name `medium` or `dark` open in Pewter or Dusk.
  - **Header colours:** node headers take one of twelve desaturated fruit colours, which a family's id picks. An engine's wire-type colour keeps its hue.
  - **Type:** Inter is the text face at 14 pt, with Inter SemiBold (OFL, bundled) for titles.
  - **Settings** (File › Settings…, ⌘,) holds Appearance (theme, text size, zoom, colours with contrast badges, fruit colours and pins, `.plumtheme.json` files), Engines (Pick Engines Automatically, moved from the Engine menu) and Cache (the Cache Report, moved from the View menu). View › Theme is gone. `view.theme`, `engine.auto` and `run.cacheReport` stay as commands, joined by `app.settings`, `view.textSize`, `view.zoom` and `theme.*`. Research 22 (`docs/research/22-themes.md`) is the design.
- **An XML viewer:** XML text, and bytes typed `application/xml`, `text/xml` or `…+xml`, open as an outline (viewer id `xml`, ahead of Text). It parses with roxmltree, DTDs refused and bounded.
- **A pop-out over a full-screen editor on macOS** opens as a window of its own. macOS's automatic window tabbing had made it a tab that hid the editor.
- **The array engine's Mandelbrot is exact on x86-64:** it fuses its complex multiply wherever numpy's SIMD loop does, now through `npexact::complex` (npexact 0.1.2).
- **SVG text in a generic family** (`sans-serif` and the others) draws on Linux machines whose fontconfig names a family that isn't installed.
- **CI:** every pull request runs the gate on Linux, and `main` merges only once it passes.
- **Packaging:** `CARGO_BUILD_TARGET=x86_64-apple-darwin packaging/macos.sh` builds an Intel Mac DMG on Apple silicon. `release.sh` doesn't build it yet.

## 0.2.2 (2026-11-04)

The crates and the Python text twin are 0.2.2; the Python SDK, `plumcraft-engine` on PyPI, is 0.1.2. Both carry the Windows binding, which an engine needs to run as a process on Windows.

- **One behaviour change:** `plumcraft_engine::serve::endpoint_from_env` (and Python's `serve.endpoint_from_env`) return the locator as given. For `--connect unix:/p` that is `unix:/p`, where it was `/p`. `serve_unix` takes either, and a bare path is still a Unix socket.
- **PlumCraft builds and runs on Windows** (x86-64; `docs/guide.md`, "Build and test").
  - **An installer** (`PlumCraft-VERSION-windows-x86_64-setup.exe`, Inno Setup) and a zip, from `packaging/windows.sh`. `release.sh --windows-host HOST [--windows-jump JUMP]` builds them on a Windows machine. The installer installs for the user without an administrator, adds a Start menu entry, and optionally a desktop icon and the folder on PATH; the uninstaller removes them. Neither is signed yet.
  - The editor is a windowed app in Windows release builds, so it opens no console. `plumcraft-editor run FILE` prints nothing there; the `plumcraft` command line does.
  - **An installed engine shows up on Windows.** The editor read its engine folder (`~/.config/plumcraft/engines`) only through `HOME`, which Windows doesn't set for a program started from the desktop. So Engine › Install Engine… registered an engine the editor never listed. Eight places read `HOME` directly; they all fall back to `USERPROFILE` now (`plumcraft_proto::programs::home`, `expand_home`), the Python SDK's `~` included.
  - **An engine whose SDK predates Windows support** says so in its banner, and that reinstalling it or updating its SDK pin is the cure. Before, the banner showed only the traceback about `AF_UNIX`. The public OpenCV, Atlas and DuckDB engines now pin `81dd28f`.
  - Process engines (mode 2) connect over loopback TCP on Windows, where neither Rust's std nor Python has Unix sockets. The engine is given a locator, `tcp:127.0.0.1:<port>` or `unix:<path>` (a bare path is still a Unix socket), and both SDKs read either (`plumcraft_engine::local`, `serve.parse_endpoint`). `docs/interface.md` section 16.3 says what a loopback port trusts that a private socket doesn't.
  - Engines and crafts start in a process group of their own with no console window, and are stopped with their descendants (`taskkill /T` on Windows, the group on Unix; `plumcraft_proto::programs::own_group`, `kill_tree`). The craft watchdog has a PowerShell form.
  - Programs are found with their Windows extensions (`PATHEXT`), and `~` is `USERPROFILE` when there is no `HOME`.
  - Tokens and nonces come from the OS's generator (`getrandom`), not `/dev/urandom`.
  - `.gitattributes` keeps text LF in every checkout.
- **A bundle can't crash the editor on Windows.** `zip` 9.2.2's Windows name check panicked on a name whose third byte is inside a character (`zip::path::is_windows_reserved_device_name`). The hostile-input sweep found it on its first Windows run. zip 9.3.0 fixes it, and PlumCraft now requires `zip` 9.3.
- Two writers of the same bytes into a content-addressed folder (the craft CAS, an engine's `.sources`) no longer fail on Windows, which refuses to rename over a file another rename holds. The one that loses the race finds the file there, and that is success (`plumcraft_store::rename_addressed`). An engine's `.sources` temp name is now unique per write, not per process.
- The Python SDK's `--token-file` works on Windows; it called `os.getuid`. A Windows file has no owner id or mode bits to check, so only a plain file is required there.
- The Python SDK no longer kills a process while checking whether it is alive on Windows (`os.kill(pid, 0)` terminates it there); its scratch sweep skips Windows, as the Rust one does.
- An engine generated with `--sdk path` names the SDK's folder with `/`. On Windows its backslashes were read as escapes in `pyproject.toml`, and `uv` refused the file.

## 0.2.1 (2026-11-04)

- The editor opened from the Finder or the Dock finds the craft apps, uv, ffmpeg and engine programs: an app there gets only the system's `PATH`, so the installed 0.2.0 said SoundCraft wasn't installed though `soundcraft-cli` was in `~/bin`. Programs are now looked for in `PATH`, then the login shell's `PATH` (asked once, only when not started from a terminal), then `~/bin`, `~/.local/bin`, `~/.cargo/bin`, `/opt/homebrew/bin` and `/usr/local/bin`; every program PlumCraft starts is given that `PATH` too (`plumcraft_proto::programs`).

## 0.2.0 (2026-11-04)

- **Craft nodes take every parameter their command does.** A curated node's leftover parameters are now advanced widgets, inferred from the craft's own description of the command. Unset widgets aren't sent, so existing workflows run and cache as before. The catalogue check can now read FilmCraft's, WordCraft's, PhotoCraft's and SolidCraft's descriptions, where before it silently checked nothing. A pack can hide a key (`hide`) or turn this off (`auto = false`, `[auto_widgets]`).
- **Export nodes take their own format's options.**
  - FilmCraft's MOV, GIF and WAV exports take a time range, as MP4 did; before, they always exported the whole sequence. Its exports also take size, frame rate, loudness and, for MOV, audio and the ProRes profile.
  - DeckCraft exports choose slides.
  - SolidCraft's STL, 3MF and OBJ take a tessellation quality.
  - DesignCraft, VectorCraft, FigCraft, GridCraft, EffectCraft, SoundCraft, WordCraft and PdfCraft exports gain their formats' options too.
  - GridCraft's CSV export now runs `file.exportCsv` (`sheet`, `values`), and WordCraft's PNG export runs `file.exportPng` (`page`, `scale`, `markup`).
- **Node families generated from a craft's command list** (`[[generate_commands]]`): 132 PhotoCraft filters and adjustments, and 98 EffectCraft layer commands. Each is a node with widgets from the command's description; curated nodes win.
- **SolidCraft: Sketch from SVG and Extrude**, so a part can start from a drawn profile.
- **A parameter-coverage test** (`crates/craft/tests/params_coverage.rs`) fails when a craft node starts hiding a parameter. To accept a new baseline, run it with `PLUMCRAFT_BLESS=1`.
- **A craft choice can bring its own parameters** (`brings = "<catalogue>:<field>:<list>"` on a widget). SoundCraft's Insert plug-in now shows the chosen plug-in's parameters from `engine.plugins`, each with its default: Compressor/Limiter's Threshold, Ratio, Attack and so on. Only the chosen plug-in's are sent. Choices are shown by name, toggles as checkboxes. Before, it showed an empty `params` object.
- **The editor:**
  - Engine › Pick Engines Automatically (`engine.auto`): opening or inserting a workflow starts the engines it needs, each hosted the fastest way (in-process, then a process, then HTTP). `engine.use` without a `mode` picks the fastest too.
  - A workflow from elsewhere asks to be trusted with just **Trust**, not Trust and Run: trusting it no longer runs it. The held run is dropped, and it runs at the next run.
  - A socket's label names its type when its name doesn't (`audio · WAV`), and every port's tooltip starts with its type.
  - A double-click on a node opens Edit Parameters, and the window opens beside the node.
- `plumcraft-editor run FILE` runs a workflow's Write Files nodes (any `output_node`) when it has no Result node, so a graph of craft, array or audio nodes runs headless as it does in the window. `--out DIR` points their folders there. Before, such a run stopped with "this engine doesn't save files".
- `run`, `check` and `tidy` start the engines the workflow names in its `engines` list when no `--engine` is given.
- `plumcraft-editor check FILE` reports unknown node types and inputs, wires the type rules refuse, wire-only inputs left unwired, and nodes no output depends on, without running anything.
- `plumcraft-editor tidy FILE` lays a workflow out as Edit › Tidy does and saves it.
- Popping out a craft document that PlumCraft has no view of its own for (every craft's but PdfCraft's) opens it in the craft's app, as Open in … does. Save it there and the saved document goes to the nodes downstream in place of the node's own, and the graph runs again. Saving the original back, or `doc.revert`, returns to the node's own value. Reopening opens the edited copy. Edits last while the graph is open and aren't saved with the workflow.
- Open in … works on small documents. A document under the 64 KiB inline limit (a SoundCraft session, say) used to be refused as being "on a remote engine".
- `run`, `check` and `tidy` given `--engine-manifest` but no `--engine` still start every engine the workflow names. Before, a manifest switched that off and the run stopped asking for `--engine`.
- GridCraft's Export PDF (`gc.export_pdf`) can export every sheet: `sheets: all`. It now runs GridCraft's own PDF export, which honours each sheet's Page Setup; `active`, the default, gives the same pages as before.
- A `multiline` widget hint: a STRING port with it gets a monospace text box, a few lines on the node and more in the parameter editor, scrolling past that. Enter is a new line; a click elsewhere commits. The Python SDK takes it as `Port(widget="multiline")`.
- A shortcut pressed while typing in a text field (⌘↩ Run, say) waits for the field to commit, so it acts on what was typed. Before, a run started from a field used the old value.
- Craft packs can declare file sockets (`[[node.file]]`): a value wired in is staged in the craft's work folder and its path sent to the command. PdfCraft's Open takes a wired PDF, a new Insert pages node puts another PDF's pages in, and Header and footer gained left and right text, colour, font, pages and margins.
- **Convert** (`docs/research/20-convert.md`). Engines mark the nodes that turn one type into another (`converts` on a NodeDef; `@node(converts=True)` in Python). WAV to Audio and Audio to WAV, the new Audio to Array and Array to Audio, every craft export, and DuckDB's Table to Rows, Rows to Table and Table to CSV are marked.
  - A wire the types refuse offers the converters that bridge it beside the error, "Insert WAV to Audio". `wire.convert` places and wires them as one undo step, and `plumcraft-editor check` names the fix.
  - The new core node, Convert, takes its types from its wires and keeps the path it picks in the workflow. Before a run it is replaced by its converters, which may be on several engines, and their results come back as the Convert's. A SoundCraft session wired through a Convert into an Audio input runs as Bounce WAV, then WAV to Audio.
- The audio engine has Audio to Array (`audio.to_array`) and its inverse, Array to Audio (`audio.from_array`). Audio to Array gives the samples as a (frames, channels) float32 array, its columns named, with the sample rate as a second output. Array to Audio takes (frames, channels), or 1-D for mono, and a sample rate, 48 kHz unless wired. So a WAV, or a SoundCraft session, reaches the array engine through a Convert.
- Engines ship as Python packages. Every engine's console script has `register`, which writes a manifest into `~/.config/plumcraft/engines/` that starts the installed engine with its own Python, and `unregister`, which removes it. A generated project's wheel carries its `examples/`, so the demo comes along. So `uv tool install my-engine` then `my-engine register` offers it in every editor. A checkout's `scripts/install` link is left alone unless `--force`.
- Converters between core types, in the text engine (Rust and Python alike), each with its inverse: Text to Table and back (the text as CSV), JSON to Text and back, and Table to Array and back. The text engine declares JSON.
- Video as arrays, in the array engine, with ffmpeg: MP4, MOV and GIF to Array give a clip's frames as one (T, H, W, 3) array (or float gray) and its frame rate; Array to MP4 (H.264), Array to MOV (ProRes) and Array to GIF are their inverses. A clip over 512 MiB of frames is refused whole. FilmCraft's exports now reach the array engine through a Convert node.
- A mark's ARRAY end may also be `video`, (T, H, W, C). The Python SDK says a mark's shape: `@node(converts=True, shape="series")`.
- File decoders, each with its inverse, all converters:
  - **Text, in Rust and Python alike:** TXT, Markdown and HTML to Text and back, and CSV to Table and back.
  - **Audio:** FLAC and AIFF to Audio and back.
  - **Array:** Rasterize PDF (a page as a picture) and Array to PDF.

  Craft exports in those formats now reach other engines through a Convert node.
- More converters marked: Decode Image, Encode Image and Rasterize SVG, and every craft's Open (from a picture, an SVG or a PDF). A node may carry several marks.
- An ARRAY end of a mark may say its shape, `image` or `series`, and a path never crosses them. A sound never becomes a picture through Convert, or the reverse.
- The array engine keeps a 1-D array 1-D. Its nodes used to give back a 1-D input as a 1 × n array.
- `plumcraft-editor check` says each problem once. A refused wire was said twice.
- Engine › Install Engine… (`engine.install {repo}`) installs a Python engine from GitHub, named as `owner/repo` or by its URL. The window offers the public engines (DuckDB, OpenCV, Atlas). It runs `uv tool install` and the engine's `register` in the background, with the status bar saying so, then reloads the Engine menu.
- The README lists the public engine repositories, `plumcraft-<name>-engine`.
- Rust engines have `register` and `unregister` too. `plumcraft_engine::serve::main` is the whole of an engine binary's `main`: register, unregister and `--help`, then serving. A craft pack kept in a file registers with `plumcraft-craft-engine --craft PACK.toml register`. PlumCraft's own engines say they need neither.
- The Engine menu puts its commands (Reconnect, Attach…, Reload Engine List, Clear Engines) at the top, and lists the engines below them in a list that scrolls. Each engine is a submenu of its connections (in-process, process, Python, HTTP), with the one in use named beside it. Picking a connection adds that engine beside the others, or changes its connection when it is connected (`engine.use`); there is no Add Engine submenu. Clear Engines (`engine.clear`) stops them all, so a complete change is a clear and a pick. Before, every engine and every connection was one long list that ran off a short window, and a pick replaced every engine.
- `plumcraft-engine check`, and the tests of a newly generated engine, make the demo's relative paths absolute against its folder, as `plumcraft-engine run` and the editor do. A demo that reads a file beside it used to fail conformance.

## Installers 0.1.0, 2026-11-02

[Installers](https://github.com/seantrue/plumcraft/releases/tag/app-v0.1.0) for macOS on Apple silicon and x86-64 Linux, with every engine, audio included.

## plumcraft-engine 0.1.1, 2026-11-02

Generated engines now say how to get the Rust tools, `cargo install plumcraft plumcraft-editor`. 0.1.0's message named a package that was renamed.

## 0.1.0, 2026-11-02

The first public version. The Python SDK, `plumcraft-engine`, is on [PyPI](https://pypi.org/project/plumcraft-engine/). The editor is [`plumcraft-editor`](https://crates.io/crates/plumcraft-editor) and the command line [`plumcraft`](https://crates.io/crates/plumcraft) on crates.io. The audio engine builds from a checkout, and `plumcraft run --python` needs one too.

- A native node-flow editor with interchangeable engines, speaking protocol 2 in-process, over a Unix socket or over HTTP.
- Engines for text (Rust and Python), audio and arrays, plus craft apps through their MCP servers.
- Several engines in one graph, with values shared by content handle.
- A Python engine SDK, and `plumcraft-engine new` to generate an engine project.
- `plumcraft-engine new` works from an installed package: `--sdk pypi`, the default outside a checkout.
- `zip` 9, for three advisories against 3.0. A bundle entry named from a root or a drive is refused.

See `docs/guide.md` for what's built and `docs/STATUS.md` for current work.
