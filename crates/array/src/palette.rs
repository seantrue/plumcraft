//! Palettes (the core type PALETTE; `docs/research/31-palettes.md`): Edit Palette, which holds a
//! palette edited by hand (the `palette` value editor, decisions 2B and 3C) and speaks the research
//! software's palette, an `(N, 3)` r, g, b table, on its wires; and the pair that turns a PALETTE
//! into that table and back, each the other's inverse.

use plumcraft_engine::exec::EDITOR_KEY;
use plumcraft_engine::{Array, Cx, Data, Inputs, Node, Outputs};
use plumcraft_proto::catalogue::core_types::PALETTE;
use plumcraft_proto::catalogue::{Port, Socket};
use plumcraft_proto::error::NodeError;
use plumcraft_proto::palette::{self, Rgb};
use serde_json::{Value, json};

use crate::op::{Op, array_in, array_out, config};

/// The value editor kind Palette names for its `colors` (`NodeDef.editor`).
pub const PALETTE_EDITOR: &str = "palette";

/// A palette input (a socket).
fn palette_in(name: &str, tooltip: &str) -> Port {
    Port { name: name.into(), ty: PALETTE.into(), tooltip: Some(tooltip.into()), socket: Some(Socket::Socket), ..Default::default() }
}

fn palette_out(name: &str, tooltip: &str) -> Port {
    Port { name: name.into(), ty: PALETTE.into(), tooltip: Some(tooltip.into()), ..Default::default() }
}

pub fn nodes() -> Vec<Box<dyn Node>> {
    vec![
        Box::new(Op {
            id: "array.edit_palette",
            display: "Edit Palette",
            group: "Colour",
            description: "A palette edited by hand: add, remove, reorder and change colours in the strip, or open the palette editor. A palette is a table of colours, a row each, columns r, g and b from 0 to 1, as Pigment Palette makes and Optical Mix takes. A palette wired in is where the editing starts, and passes through unchanged until a colour is changed; with none, the palette starts empty. The edited palette is kept in the graph.",
            inputs: vec![
                Port {
                    optional: true,
                    socket: Some(Socket::Socket),
                    ..array_in(
                        "start",
                        "A palette to start from, (N, 3) or (N, 4): r, g, b[, a] from 0 to 1, a row a colour. It passes through unchanged until the palette is edited",
                    )
                },
                Port {
                    name: "colors".into(),
                    ty: PALETTE.into(),
                    socket: Some(Socket::Widget),
                    optional: true,
                    tooltip: Some("The palette as edited: sRGB colours, #rrggbb, in order. Empty (Reset), the palette wired in".into()),
                    ..Default::default()
                },
            ],
            outputs: vec![array_out(
                "palette",
                "The palette, (N, 3): r, g, b from 0 to 1, a row a colour. The edited colours, else the one wired in as it came",
            )],
            run: palette_node,
        }),
        Box::new(Op {
            id: "array.palette_to_array",
            display: "Palette to Array",
            group: "Colour",
            description: "A palette as a table of its colours: one row a colour, columns r, g and b from 0 to 1. Array to Palette gives the palette back.",
            inputs: vec![palette_in("palette", "The palette whose colours become the rows, in order")],
            outputs: vec![array_out("table", "(N, 3): r, g, b from 0 to 1, a row a colour")],
            run: palette_to_array,
        }),
        Box::new(Op {
            id: "array.array_to_palette",
            display: "Array to Palette",
            group: "Colour",
            description: "A table of colours as a palette: one row a colour, its first three columns r, g and b from 0 to 1 (a fourth, alpha, is dropped). Each channel is rounded to 8 bits, clamped to 0-1. Palette to Array goes the other way.",
            inputs: vec![array_in("table", "(N, 3) or (N, 4): r, g, b[, a] from 0 to 1, a row a colour")],
            outputs: vec![palette_out("palette", "The palette, a colour a row")],
            run: array_to_palette,
        }),
    ]
}

/// A wired palette input, read leniently (spec 18): none when unwired.
fn wired(i: &Inputs, name: &str) -> Option<Vec<Rgb>> {
    i.get(name).and_then(Data::json).map(palette::parse_value)
}

fn out(name: &str, p: &[Rgb]) -> (String, Data) {
    (name.to_owned(), Data::Json(palette::to_value(p)))
}

fn palette_node(i: &Inputs, _cx: &mut Cx) -> Result<Outputs, NodeError> {
    let start = match i.get("start") {
        Some(Data::Array(a)) => Some(rows_of("start", a)?),
        _ => None,
    };
    let edited = i.get("colors").and_then(Data::json).filter(|v| !v.is_null());
    let table = match (edited, i.get("start")) {
        (Some(v), _) => table_of(&palette::parse_value(v)),
        // nothing edited: the palette wired in, as it came (its precision, its alpha)
        (None, Some(Data::Array(a))) => a.clone(),
        (None, _) => table_of(&[]),
    };
    // what the editor starts from (2B): the palette wired in, as the run saw it
    let data = json!({PALETTE_EDITOR: {"start": start.as_deref().map_or(Value::Null, palette::to_value)}});
    Ok(Outputs::from([("palette".to_owned(), Data::Array(table)), (EDITOR_KEY.to_owned(), Data::Json(data))]))
}

/// A palette as the research software's table: `(N, 3)` `<f8`, columns r, g, b from 0 to 1, as
/// its Pigment Palette writes one.
fn table_of(p: &[Rgb]) -> Array {
    let bytes: Vec<u8> = palette::to_rows(p).into_iter().flat_map(f64::to_le_bytes).collect();
    let mut a = Array::new("<f8", vec![p.len() as u64, 3], bytes).with_space(None, vec!["r".into(), "g".into(), "b".into()]);
    a.table = true;
    a
}

/// The colours of an `(N, 3)` or `(N, 4)` table (alpha dropped), each channel rounded to 8 bits.
fn rows_of(port: &str, a: &Array) -> Result<Vec<Rgb>, NodeError> {
    let (n, cols) = match a.shape.as_slice() {
        [n, k] => (*n, *k),
        [k] => (1, *k),
        _ => return Err(config(format!("{port}: expected (N, 3) or (N, 4), a row a colour, got shape {:?}", a.shape))),
    };
    if (n as usize) > palette::MAX_COLORS {
        return Err(config(format!("{port}: {n} rows; a palette holds at most {}", palette::MAX_COLORS)));
    }
    let values =
        plumcraft_engine::arrays::values(a).ok_or_else(|| config(format!("{port}: unsupported dtype {:?}, or the bytes don't fill the shape", a.dtype)))?;
    let cols = usize::try_from(cols).unwrap_or(0);
    let values: Vec<f64> = values.into_iter().map(f64::from).collect();
    palette::from_rows(&values, cols).ok_or_else(|| config(format!("{port}: a colour needs r, g and b, got {cols} column(s)")))
}

fn palette_to_array(i: &Inputs, _cx: &mut Cx) -> Result<Outputs, NodeError> {
    let p = wired(i, "palette").ok_or_else(|| config("palette: connect a palette"))?;
    let rows: Vec<f32> = palette::to_rows(&p).into_iter().map(|v| v as f32).collect();
    let mut a = Array::from_f32(vec![p.len() as u64, 3], &rows).with_space(None, vec!["r".into(), "g".into(), "b".into()]);
    a.table = true;
    Ok(Outputs::from([("table".to_owned(), Data::Array(a))]))
}

fn array_to_palette(i: &Inputs, _cx: &mut Cx) -> Result<Outputs, NodeError> {
    let Some(Data::Array(a)) = i.get("table") else { return Err(config("table: connect an array")) };
    Ok(Outputs::from([out("palette", &rows_of("table", a)?)]))
}
