# Features

Features requested in passing (`feature: …`), kept until built or declined. Numbers are never reused. Entries with an issue are also tracked on GitHub.

Entries are numbered `FR<n>`, not `F<n>`: in this project `F1` to `F85` already name the floor rows of `docs/research/24-native-shells.md`.

## Open

### FR6. Every port offers the full range of visualizations directly, with no change to the graph

- Reported: 2026-11-25
- Report: "Exploratory data visualization should not require altering the graph. For each port, I should have the full range of visualizations available directly."
- Context: an application built on the Mac shell, dev branch at `63e9aad`. Looking at the array output of one of the application's nodes, the maintainer found "an array with only picture/value/bytes. No charts or table options." The AI's answer was that a chart needs tabular data, so a histogram node would have to be added after the port; the maintainer: "No." Today `viewers::offered` (`crates/editor-core/src/viewers.rs`) gives an ordinary array Pictures and Values; Plot and Table only to an array flagged as a table; Chart only to a table.
- Direction (the maintainer, 2026-11-25), asked what the full range is, where derived views are worked out and how far "each port" goes: "Review the original brief for visualization. There was a lot agreed on.Let's take an instance. We have nodes that create labeled maps (each pixel has an assignment to a region). I expect that creating a treemap from the labeled map should be natural. Taking a histogram of 3d data should be as natural as 1/2d." and "My inclination would be to provide all of this functionality in engine base classes, so that it is only implemented a few times (maybe just twice: once for rust, once for python)."
- Open question: what is the full range for an array: a histogram, a row or column profile, statistics, the values as a real table with sorting and selection, a chart of chosen planes or axes? Are the derived views (a histogram, a profile) worked out by the editor from the value's bytes, or asked of the engine? Is it every port, inputs too, and every type (a picture's histogram, a text's length, an audio's spectrum)?
- Principle (the maintainer, 2026-11-25), when the AI was unsure about offering Treemap on any integer array because one that is not a labelled map "may look odd": "In general, it's the user's job to deal with odd, and your job to make seeing odd things easy."
- Decisions (the maintainer, 2026-11-25), on the 14 points of research note 30 (`docs/research/30-views-from-every-port.md`, which has each option's text): "All A".
- Slice 1 (2026-11-25, branch `pr/fr6-s1`): the offer rule. Any numeric array offers Pictures, Values, Table and Chart, and Plot where it plots; a table flag or a 1-D shape only picks which comes first. An array reads as a table with its last axis as the columns. Launched on a scripted Mac copy and an iPad simulator, the viewer changed by its command, not by a click on the control. Not yet: the maintainer's two instances (a histogram over all of a 3-D array's values, a labelled map's treemap), which need the later slices; Chart on an array charts one column of that table.
- Slice 2 (2026-11-25, branch `pr/fr6-s2`): the reductions, twice. `plumcraft-views` (`crates/views`, Rust) and `plumcraft_engine/views.py` (Python): a histogram over all values or per plane along any axis, statistics, and N-d slices, with every parameter bounded. `crates/proto/fixtures/views.json` holds 40 shared cases both pass (counts exact, floats within 1e-9), and now also holds the two SDKs' display histograms to each other. Nothing a person can see yet: the op that asks for a view is slice 3.
- Slice 3 (2026-11-25, branch `pr/fr6-s3`): the maintainer's instance. A new engine op, `view.derive`, answered by both SDK hosts and passed on by the coordinator; the editor asks the engine that made the value and derives the view itself when it refuses, and the answer says which. Histogram is offered on every numeric array of any rank; `viewer.histogram` sets bins, range, per-plane and log, kept in the graph's `meta`. Launched on the Mac and an iPad simulator with a real click on View As: a 3-D array's port shows "256 bins of all 49152 values, made by the engine", and no node is added. Windows built, not launched. Left: a per-plane histogram draws as one set of columns, not a chart a plane; the x axis is labelled "centre".
- Plan (the maintainer, 2026-11-25): "We're going to stop and merge to main after slice 3". Slices 4 to 9 of note 30 wait.
- Added (the maintainer, 2026-11-28): "FR6 - add removing the automatic histogrms show in the popout for picture. Should be available as part of the selectable visualizations." So a picture's pop-out stops showing its histograms by itself; Histogram is one of the views chosen from View As. Not started.
- Issue: none

## Done

### FR10. A promoted input's help line and range, set on the Mac and iPad

- Reported: 2026-11-29
- Report (the card, decision 3): "Parameter editing: a promoted input's help line and range on Mac and iPad. The site's form uses a promoted input's own help line and narrower range. The core has the command to set them, but no menu item, so today only the Linux egui editor reaches it. On a Mac or iPad a promoted input keeps the port's tooltip and full range."
- Decision (the maintainer, 2026-11-29): "Decisions: 1A; 2A; 3A; 4A; go 1-3". 3A: "Add core menu items for the help line and the range (small; the shells show the core's menus)".
- Done: 2026-11-29, branch `feat/promoted-help-range`. Help Line…, Minimum… and Maximum… on a promoted row's menu and under Parameters of <group> › <label>, each the core's one-line name editor with a `field`; Use the Port's Own Help Line and Use the Port's Own Range; range items disabled, with why, for a port that isn't a number. No shell code. Mac launched (scripted copy, the items picked in the app's context menu, the saved file read back); the typed text committed by `name.set`, not by a key press in the field. iPad and Windows not launched.
- Issue: none

### FR9. A node for "Share file"

- Reported: 2026-11-28
- Report: "feat: add a node for \"Share file\""
- Context: said after B184's work, where Share… (the system's share sheet, standing in for Send To) was launched on the Mac and iPad as a menu and pop-out command. No node shares anything today; a result reaches the share sheet only by a person pressing Share….
- Design (the maintainer, 2026-11-28, to four questions: when it shares, what it takes, where it lives, what it does with no share sheet): "1 yes, 2 any value, core node, warning on \"share result\" for unsupported". The AI's reading of "1 yes": the suggestion made with question 1, a button on the node as a result node's Save Result… works, not a share on every run.
- Open question: the format a value is exported in: its own default, or one the node names?
- Answer (the maintainer, 2026-11-28): "FR9 - same format as \"Save ...\" node." So the node offers the formats a result node's Save Result… offers for the value, with the same default. Not approved to build yet.
- Issue: #239
- Done: 2026-11-28, branch `feat/239-share-node` (the maintainer: "build 9"). A core node, `core.share`, named Share Result in the palette (Building blocks › Share) as the sibling of Save Result…. Any value wires in; no engine runs it (a run leaves it out). Its face has a format row (Save Result…'s formats for the value, its default first) and a Share Result… line, also in its menu; pressed, the engine writes the value in that format (`output.save`) and the share sheet opens on the file by the node's line; cancelled, the file goes. With no share sheet (egui, Windows) the line is disabled with the reason and the node warns. Command `node.share`. Launched on the Mac (scripted copy, a person's tap) and the iPad simulator (a UI test's tap); the egui warning by kittest. Not done: Windows not built here (needs no change: it reads the face and shows the warning, without the disabled line); the Mac and iPad parameters inspectors have no Share Result… button (the face and the menu have it), and their format row was not looked at.

### FR8. Every graph is a `.plum` file

- Reported: 2026-11-28
- Report: "Make .plum the default file extension for all graphs"
- Context: FR2 made `.plum` what a new graph gets, and `.json` still opens. What is still `.json`: the samples the iPad app carries (5), `examples/`, the graphs `plumcraft-engine new` writes (and their golden copies), the external engines' examples (5), and the graph collections in their own repositories (about a hundred files). An application built on the iPad shell also has to declare the `.plum` type in its own project, and one checked does not.
- Design: none decided beyond the report. The AI's reading: rename every graph that ships or is kept, make every writer of graphs write `.plum`, keep `.json` opening.
- Progress, 2026-11-28 (branch `feat/fr8-plum-everywhere`): done in this repository. 32 tracked graphs renamed (the egui editor's demos, the array demo, the 13 craft pack demos, four graph test fixtures, `examples/data`, the iPad's five samples, the generator's golden demos) with everything that names them; `plumcraft-engine new` and both SDKs' `register` write `.plum` (the Python one still takes an older engine's `demo.json`; the Rust one removes the `.demo.json` it wrote before); a sample an earlier install left as `.json` on an iPad stays and is the one opened. Not graphs, so still `.json`: the conformance vectors, scene and protocol fixtures. An application's iPad project now declares the type. Launched: the five samples on the iPad simulator. Not built: the Windows shell (two text changes). Still to do: the graph collections in their own repositories (22 and 11 graphs, not the hundred first counted: the rest were run outputs), the external engines' five examples, and a release of the Python SDK, which carries the generator.
- Issue: none
- Done: 2026-11-28 (the maintainer: "FR7,8 close"). PR #237 here; the application, the two graph repositories, the pipeline application and the three external engines followed the same day, each by its own pull request.

### FR7. Bring the external engines up to date with the new engine spec

- Reported: 2026-11-28
- Report: "External engines (opencv, for instance) need to be brought up to date with the new engine spec."
- Context: said two days after 0.8.0 (the Python SDK 0.3.0). The external engines found, all public and all Python: `plumcraft-opencv-engine`, `plumcraft-atlas-engine`, `plumcraft-duckdb-engine`.
- Read from their project files, nothing run: the DuckDB engine asks for `plumcraft-engine>=0.2,<0.3`, which shuts 0.3.0 out; the OpenCV and Atlas engines name `plumcraft-engine` with no version.
- Not established: what each lacks against the spec as it stands (the capabilities 0.8.0 added are `lists.nested`, `view.derive`, `output.save.question` and `acknowledgements`), and whether each passes the conformance suite today.
- Open question: which engines, and how far: the SDK pin and a passing conformance run only, or each new capability taken up where it applies (nested lists, derived views, Save Result, acknowledgements)?
- Progress, 2026-11-28: each engine moved to the released SDK (`plumcraft-engine>=0.3,<0.4` from PyPI, the git pin gone) on a local branch `feat/sdk-0.3`, one commit each, not pushed. Each takes up `acknowledgements`; `lists.nested` and `view.derive` come from the SDK host; `output.save.question` comes with the SDK's picture formats for the two engines with ARRAY outputs and does not apply to the DuckDB engine. Tests after: 51, 32 and 32 passed; `plumcraft-engine check` 14 of 14 and `conform` 18 of 18 on each (a Mac only). Two SDK faults found on the way: B182, B183.
- Issue: none
- Done: 2026-11-28 (the maintainer: "FR7,8 close"). Taken to mean, since the open question was not answered: each engine on the released SDK (`plumcraft-engine>=0.3.1,<0.4`), reporting `acknowledgements`, passing `plumcraft-engine check`, its example graphs `.plum`. No engine was changed to use nested lists or Save Result questions itself.

### FR4. A list of the licences that need display, in the Help/About dialog

- Reported: 2026-11-25
- Report: "Feat: Add list of licenses that need display on Help/About dialog"
- Context: said while testing an application built on the Mac shell, the day About was made to work on the Mac (B169). About today shows the build line, the core, shell-interface and C ABI versions and the engine.
- Design (the maintainer, 2026-11-25): "All licences, in a separate Acknowledgements window". So: the editor's own dependencies, each engine's, and an application's own engine's; shown in an Acknowledgements window of its own, reached from About.
- Issue: none
- Decisions (the maintainer, 2026-11-25), on six points the research raised (note 29, `docs/research/29-acknowledgements.md`, has each option's text): "Decisions: 1A; 2A; 3A; 4A; 5A; 6B": Microsoft's Windows packages listed with their full terms; the MPL-2.0 audio decoders accepted, with the licence and the source's address; Python engines' installed licence files in full; the embedded fonts kept, with their notices; the permissive option where a crate offers a choice; the list made with cargo-about. Then "Get licenses from online if needed."; on a list with a row per distinct text, "coalesce license variations"; and on the maintainer's own crate whose licence text names its project, "npexact -a" (keep it as it is).
- Done: 2026-11-25, branch `pr/fr4-acknowledgements`. `app.acknowledgements` beside About; one row per licence, each with its packages, their own copyright lines, the text once and any variant in full; engines add theirs through the `acknowledgements` capability. Mac, iPad, iPhone and egui launched (a scripted copy, simulators, a test with pictures); Windows built, not launched; an opened row not seen on Apple; a Python engine's list not seen in a running shell.

### FR5. Promoted labels carry the name of the node they came from, and can be renamed

- Reported: 2026-11-25
- Report: "feat: promoted labels should carry the name of the node they came from (perhaps as a section header), and should support renaming"
- Context: said while testing an application built on the Mac shell. Promoted here is taken to mean a parameter of a node inside a group shown on the group's own face (see FR1, promoting an in-place editor to a group input).
- Design (the maintainer, 2026-11-25): asked which name, how renaming is kept, and what several parameters from one node show, and offered "the node's face title as a section header, one header per source node, with the renamed label saved in the graph and the inner name left alone", they answered: "Go with your lean".
- Issue: none
- Assumed, for the maintainer to confirm: in a group inside a group the header is the innermost node's title; a label reset to a name already taken in the group gets a number ("seconds 2"); egui shows the header as a small "Title ›" line before the row.
- Done: 2026-11-25, branch `pr/fr5-promoted-labels`: a collapsed group's face lists its promoted rows under a header per source node, with the node's title; a promoted row's own menu has Rename Parameter… and Use the Port's Own Name. Mac, iPad and iPhone launched (a scripted copy and simulators); Windows built, not launched; egui by its test.

### FR3. An optional status line in the native shells, with what egui's status bar shows

- Reported: 2026-11-25
- Report: "The information in the original egui status line was timely, centralized, and includes more than I can easily see now. Analyze the original egui status and provide it as an option status line for the editor."
- Context: asked "Where is the status information that used to be at the bottom of the window?"; the Mac and iPad shells had none.
- Design: research note 28 (`docs/research/28-status-line.md`). The core gives the line as segments (`statusLine` in `ui.inspect` and the feed); View › Status Line (`view.statusLine`) shows or hides it, kept in preferences.
- Assumed, for the maintainer to confirm: on by default; an iPhone-width window keeps the first-priority segments only; the zoom stays where each shell has it; a selection count is new to the line; the running time moves with each core event, not a clock; Windows uses fixed width bands.
- Done: 2026-11-25, branch `pr/status-line`. Mac, iPad and iPhone launched (a scripted copy and simulators); Windows built, not launched; egui keeps its own bar, which the option hides.
- Issue: none

### FR2. The default graph file extension becomes `.plum`; `.json` stays accepted

- Requested: 2026-11-24
- Request: "feat: change the default graph file extension from .json -> .plum \nContinue to accept .json as an alternate. Register .plum extension on platforms where it is not registered already"
- Context: said during the maintainer's hand use of an application built on the Mac shell. Graphs were saved as `.json` (New Graph on the iPad made "Untitled.json").
- Design (the maintainer, 2026-11-24): asked whether an existing `.json` graph keeps its name when saved, whether `.plum` gets a document icon, and whether applications built on the shell use `.plum` too, they answered: "Yes to all on FR2". So: an existing `.json` graph keeps its name, `.plum` is for new graphs and Save As, and applications built on the shell use `.plum` too.
- Icon (the maintainer, 2026-11-24): "Yes, draw a document icon".
- Issue: none
- Done (all but Windows): 2026-11-24, branch `feat/fr2-plum-extension`:
  - **The rule is the core's** (`crates/session/src/graph_file.rs`): default `plum`, accepted `plum` and `json`; the command `graph.fileTypes` gives it to the shells. Files are read by content, as before.
  - **Saving:** a new graph and Save As offer `.plum` first, `.json` still choosable; a graph opened from `.json` saves back to its `.json`; rename keeps the file's own extension; a bundle's graph may be either.
  - **Mac, iPad, iPhone:** the type `com.swapwizard.plummer.graph` (conforms to JSON) is declared and owned; JSON is an alternate, so Plummer does not claim every JSON file. New Graph on the iPad makes "Untitled.plum". egui follows the core's rule.
  - **The document icon:** a page with a folded corner carrying the app's mark, each size drawn separately (`native/apple/PlumCraftMac/App/PlumGraph.icns`; `assets/doc-icon/plum-document.ico` for Windows). iPad and iPhone declare none: Files there shows the app's icon or a thumbnail.
  - **Checked:** a shared conformance case (a new graph saves as `.plum`; a `.json` graph opens and saves back) on the core, the C ABI, egui and the launched Mac app; the Mac's own save panel read back offering `.plum`; UI tests on fresh iPad and iPhone simulators.
  - **Not checked:** a double-click in Finder (the test copy was deliberately not registered as a handler on the maintainer's Mac); pressing Save in the Mac's own panel; a device.
  - **Not done:** Windows (the file pickers follow the core by themselves; the file association, the icon and the usage text are listed in the pull request). egui's packaging registers no file type.

### FR1. Promote a curve editor (and other in-place editors) to a group input

- Requested: 2026-11-23
- Request: "curve ui needs a way to promote it to a group input. This will be true for other nodes that allow masked editing, etc"
- Context: the maintainer's hand use of the release build of Plummer 0.7.0 on their iPad and iPhone (dev branch at `2c3de06`). Groups already promote ordinary inputs (`groups` in the control protocol lists each group's promoted inputs); a node's own editor (the curve editor, a mask editor) has no way onto the group's face.
- Design (the maintainer, 2026-11-23): asked "What does the group show for a promoted editor? The editor itself on the group's face, or a row that opens it? I'd lean towards a row that opens it, so a group with several promoted editors stays compact, but the curve may be worth showing in place." and "Which editors count? Every value an engine names an editor for, or a specific list? I'd say every one, so it works for editors that don't exist yet", they answered: "Fr1-yes,yes". So: the group shows a row that opens the editor, and every value an engine names an editor for can be promoted.
- When (the maintainer, 2026-11-23): "After the others." (after the fixes for B133, B134 and B135).
- Issue: none
- Done: 2026-11-23, branch `feat/fr1-group-editors`: a promoted value with an editor shows on the group's face as a row that opens it. On the native shells, which have no editors of their own yet, it opens the core's value window (the value as JSON).

## Declined
