# 31. Palettes

*2026-12-10. Branch `feat/palettes`.*

## The request

The maintainer, 2026-12-10: "Add a widget for editing a palette (adding, removing colors, editing the value of a color). Edited palettes should be saved with/along a graph. Add a data display mode for palettes."

## What was there

- No colour palette anywhere in PlumCraft: "palette" meant the node palette (`canvas.palette`) and the charts' categorical colours (`chart_kinds::PALETTE`).
- The widget hints `color` (`r,g,b`) and `hexcolor` (`#rrggbb`) edit one colour on a STRING.
- The research software (the floor) passes palettes as an `(N, 3)` ARRAY table of floats in 0..1 with columns `r, g, b`: Pigment Palette (`vi.fn.pointillism.pigment_palette`) makes one, Apply Palette and Optical Mix take one (`impressionist-rs`, `crates/vimp-graph/src/nodes/functions.rs`).

## Decisions

Asked on the PlumCraft Decisions page (eight cards); the answer as pasted: "Decisions: 1C; 2B; 3C; 4A; 5A; 6A; 7A; 8A".

| Card | Asked | Answer |
|---|---|---|
| 1 | What a palette value is | **1C**: a new core type PALETTE (golden rule 3: core types are the maintainer's to add) |
| 2 | Where a palette is made and edited | **2B**: a node, Palette, that holds the edited palette and also takes an optional palette in (as Paint Mask takes a mask): editing starts from the wired palette; its inverse ships with it |
| 3 | The form of the widget | **3C**: both an inline strip of swatches in the parameters inspector (add, edit with the platform's colour picker and a hex field, remove, drag to reorder) and a larger window opened from it |
| 4 | Saved with or along the graph | **4A**: with: the node's value in the `.plum` file, nothing beside it |
| 5 | What one colour holds | **5A**: sRGB, written `#rrggbb` |
| 6 | The display mode | **6A**: a Palette viewer (swatches with index and hex; a hover or tap reads r, g, b) offered for every array with 3 or 4 columns, first choice when they are named r, g, b; a palette's node thumbnail is its swatch strip |
| 7 | Shells in this pass | **7A**: the core, egui, the Mac and the iPad; Windows in its own later slice |
| 8 | Open bugs first | **8A**: no, start the palette work |

Every change to a palette is a core command, one undo step each (golden rule 4), offered on the card for 3: `palette.add`, `palette.remove`, `palette.set`, `palette.move`.

The node's name, afterwards (2026-12-10): it was `array.palette`, "Palette", the same name as the Impressionist engine's Palette node, whose output is an ARRAY codebook, not a PALETTE. The maintainer: "The output of vi.palette is not a \"palette type\". Change the name of array.palette to edit_palette". It is `array.edit_palette`, Edit Palette.

## Design

### The value (1C, 5A)

`PALETTE` is a core type (`core_types::palette()`: media `palette`, `#e8590c`, thumb). A value is a JSON list of lower-case `#rrggbb`, inline. Readers are lenient and never fail (`plumcraft_proto::palette::parse_value`, the Python SDK's `palette.parse_value`, Swift's `Palette.parse`): `#rgb`, any case, `[r, g, b]` in 0..1, or text; what isn't a colour is skipped. The three are held together by `crates/proto/fixtures/palette.json`. Commands are strict (`parse_strict`, `parse_color`): a bad colour is refused with its reason. At most 4096 colours read, 256 in an edit.

### The node (2B)

`array.edit_palette`, Edit Palette (Colour group): `start` (ARRAY, optional, a socket) and `colors` (PALETTE, a widget, optional), output `palette` (ARRAY). On its wires a palette is the research software's: an (N, 3) table, columns named `r g b`, sRGB from 0 to 1, a row a colour, as Pigment Palette (`vi.fn.pointillism.pigment_palette`) makes and Optical Mix's `palette` takes; `start` also takes (N, 4), alpha dropped. A blank `colors` passes `start` through unchanged, its dtype, precision and alpha as they came (or an empty (0, 3) table); a value replaces it, written as an (N, 3) `<f8` table as Pigment Palette writes one. The run sends `_editor: {"palette": {"start": ...}}` (the wired table read as a PALETTE, each channel rounded to 8 bits), which is how the shells show the wired palette, faded, before the first edit copies it. The PALETTE type is the edited value's (the `colors` widget) and any engine's that makes one; `array.palette_to_array` (an (N, 3) `<f4` table, names `r g b`) and `array.array_to_palette` ((N, 3) or (N, 4); alpha dropped; fewer than 3 columns refused) turn one into the table and back, marked as Converts (lossless one way only).

Revised after the first build (2026-12-10): `start` and the output were PALETTE, so a wire from Pigment Palette was refused (a type mismatch, with Insert Array to Palette offered) and the output needed a converter into Optical Mix. The maintainer: "Edit Palette needs to consume and produce all palettes from/to virtimp. The alternative is to just migrrate the functionality to virtimp and edit inside the engine.", then "Yes" to the table on both. Every r, g, b table of 1 to 256 rows (`r g b` or `r g b a`) now has the swatch strip as its node thumbnail, Pigment Palette's included.

### Saved with the graph (4A)

The edited palette is the `colors` input's value in the `.plum`, nothing beside it.

### Commands

`crates/session/src/palette_cmds.rs`: `palette.add`, `palette.remove`, `palette.set`, `palette.move`, `palette.replace`, `palette.reset`, each one `Session::edit` (one undo step), journaled, refused for a wired or non-PALETTE port.

### The widget and the editor (3C)

The scene's widget kind `palette` carries `colors` and `colorsFrom` (`own`, `start`, `none`). egui: `crates/ui/src/palette_view.rs` (the strip in the parameters sheet and on the face, the editor window `PaletteEditor`, registered as kind `palette`). Apple: `PaletteViews.swift` in PlumCraftShell (`PaletteStrip` in both apps' inspectors, `PaletteEditorView` in `NativeEditors`); the face draws the swatches and a tap opens the editor. A picker's colour is sent once, as it closes.

### The viewer (6A)

`viewer.data {part: "palette"}` (`viewers::palette_swatches`) for a PALETTE or an (N, 3 | 4) numeric array; offered first for an array whose columns are `r g b`. egui `viewers/palette.rs`, Apple `PaletteViewer`. A PALETTE's node thumbnail is its swatch strip (160×32, Rust and Python engines).

### Windows (7A's later slice, 2026-12-23)

The maintainer: "build the palette strip, editor and viewer on Windows". `Palettes.cs` (PlumCraft.Models) ports the value and is held to `palette.json`; `PaletteEditorModel` (PlumCraft.Kit) is the editor's state and commands; `PaletteViews.cs` (PlumCraft.App) has `PaletteStrip` (the inspector and the head of the editor), `PaletteEditorView` (kind `palette`) and `PaletteViewer`. The face draws the swatches as the Apple faces do, and a tap opens the editor. Rows in the editor move by up and down buttons; the strip above them takes a drag.
