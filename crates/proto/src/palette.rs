//! A palette value: the core type PALETTE (`docs/interface.md` 7.2; `docs/research/31-palettes.md`,
//! the maintainer's 1C and 5A). Toolkit-free and engine-free: the one model the SDKs read and draw
//! thumbnails with, the core's `palette.*` commands edit with, and the viewers show.
//!
//! **The value** is a JSON array of sRGB colours, each `#rrggbb` in lower case:
//! `["#1f77b4", "#ff7f0e"]`. Order matters (an index is a label). Read leniently, as anything from
//! the other side is (spec 18): a colour may be upper case, `#rgb`, without its `#`, or an
//! `[r, g, b]` of numbers in 0..1; the whole value may be that array as a string, or the colours
//! as text separated by commas, spaces or new lines. Anything else in the list is skipped, never
//! fatal. [`to_value`] always writes the canonical form.
//!
//! **As an array** (the research software's palettes, and the array engine's Palette to Array): an
//! `(N, 3)` table of floats in 0..1, columns `r, g, b`; a colour's channel is its byte over 255,
//! and a float becomes a byte by rounding `x * 255` after clamping to 0..1 (NaN is 0).
//! `fixtures/palette.json` pins the reading and the conversions for every SDK.

use serde_json::Value;

/// The most colours a palette holds when read; the rest are dropped.
pub const MAX_COLORS: usize = 4096;

/// The most colours an edit leaves in a palette (the editors' limit).
pub const EDIT_MAX_COLORS: usize = 256;

/// The longest palette text read, in bytes.
pub const MAX_TEXT: usize = 1 << 20;

/// The colour [`add`] uses when none is given and the palette is empty.
pub const DEFAULT_COLOR: Rgb = Rgb([0x80, 0x80, 0x80]);

/// One sRGB colour, a byte a channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgb(pub [u8; 3]);

impl Rgb {
    /// `#rrggbb`, `#rgb`, either without `#`, any case; surrounding spaces ignored.
    pub fn parse_hex(text: &str) -> Option<Rgb> {
        let t = text.trim();
        let t = t.strip_prefix('#').unwrap_or(t);
        if !t.is_ascii() {
            return None;
        }
        let byte = |s: &str| u8::from_str_radix(s, 16).ok();
        match t.len() {
            6 => Some(Rgb([byte(&t[0..2])?, byte(&t[2..4])?, byte(&t[4..6])?])),
            3 => {
                let one = |s: &str| byte(s).map(|v| v * 17);
                Some(Rgb([one(&t[0..1])?, one(&t[1..2])?, one(&t[2..3])?]))
            }
            _ => None,
        }
    }

    /// From channels in 0..1 (clamped; NaN is 0), each rounded to a byte.
    pub fn from_unit(c: [f64; 3]) -> Rgb {
        Rgb(c.map(unit_byte))
    }

    /// `#rrggbb`, lower case.
    pub fn hex(self) -> String {
        let [r, g, b] = self.0;
        format!("#{r:02x}{g:02x}{b:02x}")
    }

    /// Each channel over 255.
    pub fn unit(self) -> [f64; 3] {
        self.0.map(|v| f64::from(v) / 255.0)
    }

    /// Black or white, whichever reads better on this colour (a label drawn on a swatch).
    pub fn ink(self) -> Rgb {
        let [r, g, b] = self.unit();
        if 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.5 { Rgb([0, 0, 0]) } else { Rgb([255, 255, 255]) }
    }
}

/// A channel in 0..1 as a byte: clamped, NaN 0, `round(x * 255)`.
pub fn unit_byte(x: f64) -> u8 {
    if x.is_nan() {
        return 0;
    }
    (x.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// One colour of a list as JSON: a hex string, or `[r, g, b]` in 0..1.
fn color_of(v: &Value) -> Option<Rgb> {
    match v {
        Value::String(s) => Rgb::parse_hex(s),
        Value::Array(a) if a.len() == 3 => {
            let c: Vec<f64> = a.iter().map(Value::as_f64).collect::<Option<_>>()?;
            c.iter().all(|x| x.is_finite()).then(|| Rgb::from_unit([c[0], c[1], c[2]]))
        }
        _ => None,
    }
}

/// A palette as any side sends it (module docs); what isn't a colour is skipped. Never fails:
/// a value that holds no colours is an empty palette.
pub fn parse_value(v: &Value) -> Vec<Rgb> {
    match v {
        Value::Array(a) => a.iter().filter_map(color_of).take(MAX_COLORS).collect(),
        Value::String(s) => parse_text(s),
        _ => Vec::new(),
    }
}

/// A palette as text: a JSON array, or colours separated by commas, spaces, semicolons or new
/// lines (`#1f77b4, #ff7f0e`).
pub fn parse_text(text: &str) -> Vec<Rgb> {
    if text.len() > MAX_TEXT {
        return Vec::new();
    }
    let t = text.trim();
    if t.starts_with('[')
        && let Ok(v) = serde_json::from_str::<Value>(t)
    {
        return parse_value(&v);
    }
    t.split(|c: char| c == ',' || c == ';' || c.is_whitespace()).filter_map(Rgb::parse_hex).take(MAX_COLORS).collect()
}

/// A list of colours a command was given, every one a colour: the first that isn't is the error.
pub fn parse_strict(v: &Value) -> Result<Vec<Rgb>, String> {
    let Some(list) = v.as_array() else { return Err("colors is a list of #rrggbb".into()) };
    if list.len() > EDIT_MAX_COLORS {
        return Err(format!("a palette holds at most {EDIT_MAX_COLORS} colours, not {}", list.len()));
    }
    list.iter().map(|c| color_of(c).ok_or_else(|| format!("{} isn't a colour: #rrggbb", short(c)))).collect()
}

/// One colour a command was given: `#rrggbb` (or a form [`Rgb::parse_hex`] reads).
pub fn parse_color(v: &Value) -> Result<Rgb, String> {
    color_of(v).ok_or_else(|| format!("{} isn't a colour: #rrggbb", short(v)))
}

fn short(v: &Value) -> String {
    v.to_string().chars().take(40).collect()
}

/// The canonical value: `["#rrggbb", …]`.
pub fn to_value(p: &[Rgb]) -> Value {
    Value::Array(p.iter().map(|c| Value::String(c.hex())).collect())
}

/// What a viewer or a face says of a palette: "palette, 5 colours".
pub fn summary(p: &[Rgb]) -> String {
    match p.len() {
        1 => "palette, 1 colour".into(),
        n => format!("palette, {n} colours"),
    }
}

// ---------- edits (the `palette.*` commands) ----------

/// `c` inserted at `at` (the end when `None` or past it).
pub fn add(p: &mut Vec<Rgb>, at: Option<usize>, c: Rgb) -> Result<usize, String> {
    if p.len() >= EDIT_MAX_COLORS {
        return Err(format!("a palette holds at most {EDIT_MAX_COLORS} colours"));
    }
    let at = at.unwrap_or(p.len()).min(p.len());
    p.insert(at, c);
    Ok(at)
}

/// The colour at `index` taken out.
pub fn remove(p: &mut Vec<Rgb>, index: usize) -> Result<Rgb, String> {
    if index >= p.len() {
        return Err(no_colour(p, index));
    }
    Ok(p.remove(index))
}

/// The colour at `index` replaced.
pub fn set(p: &mut [Rgb], index: usize, c: Rgb) -> Result<(), String> {
    let n = p.len();
    let slot = p.get_mut(index).ok_or_else(|| format!("no colour {index}: the palette has {n}"))?;
    *slot = c;
    Ok(())
}

/// The colour at `from` moved so it ends up at `to` (the others keep their order).
pub fn move_to(p: &mut Vec<Rgb>, from: usize, to: usize) -> Result<(), String> {
    if from >= p.len() {
        return Err(no_colour(p, from));
    }
    if to >= p.len() {
        return Err(no_colour(p, to));
    }
    let c = p.remove(from);
    p.insert(to, c);
    Ok(())
}

fn no_colour(p: &[Rgb], i: usize) -> String {
    format!("no colour {i}: the palette has {}", p.len())
}

// ---------- as an array ----------

/// A palette as the rows of an `(N, 3)` table, r, g, b in 0..1.
pub fn to_rows(p: &[Rgb]) -> Vec<f64> {
    p.iter().flat_map(|c| c.unit()).collect()
}

/// A table's rows as a palette: `values` row-major with `cols` columns, the first three read as
/// r, g, b in 0..1 (a fourth, alpha, is dropped). Fewer than three columns is no palette.
pub fn from_rows(values: &[f64], cols: usize) -> Option<Vec<Rgb>> {
    if cols < 3 {
        return None;
    }
    Some(values.chunks_exact(cols).take(MAX_COLORS).map(|r| Rgb::from_unit([r[0], r[1], r[2]])).collect())
}

// ---------- the swatch strip (a node's thumbnail) ----------

/// The swatch strip's size, a node thumbnail's: `w` across, `h` down.
pub const STRIP: (u32, u32) = (160, 32);

/// A palette as an `(h, w, 4)` RGBA picture: the colours side by side in equal shares of the width
/// (colour `i` from `i * w / n` to `(i + 1) * w / n`, rounded down), opaque. `None` for an empty
/// palette or an empty size.
pub fn strip(p: &[Rgb], w: u32, h: u32) -> Option<Vec<u8>> {
    if p.is_empty() || w == 0 || h == 0 {
        return None;
    }
    let n = p.len() as u64;
    let row: Vec<u8> = (0..u64::from(w))
        .flat_map(|x| {
            let i = usize::try_from((x * n) / u64::from(w)).unwrap_or(0).min(p.len() - 1);
            let [r, g, b] = p[i].0;
            [r, g, b, 255]
        })
        .collect();
    Some(row.repeat(h as usize))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn reads_every_form_and_skips_the_rest() {
        let p = parse_value(&json!(["#1F77B4", "abc", "#ff7f0e", [0, 0.5, 1], "nope", 7, null, "#12345"]));
        assert_eq!(to_value(&p), json!(["#1f77b4", "#aabbcc", "#ff7f0e", "#0080ff"]));
        assert_eq!(parse_value(&json!("#000, #fff;#ff0000\n00ff00")).len(), 4);
        assert_eq!(parse_value(&json!("[\"#010203\"]")), vec![Rgb([1, 2, 3])]);
        assert!(parse_value(&json!({"colors": []})).is_empty());
        assert!(parse_value(&json!("é#fff")).is_empty(), "not ASCII: no colour, no panic");
    }

    #[test]
    fn units_round_and_clamp() {
        assert_eq!(Rgb::from_unit([f64::NAN, -1.0, 2.0]), Rgb([0, 0, 255]));
        assert_eq!(Rgb::from_unit([0.5, 0.25, 1.0 / 255.0]).hex(), "#804001");
        let p = vec![Rgb([10, 20, 30]), Rgb([255, 0, 128])];
        assert_eq!(from_rows(&to_rows(&p), 3), Some(p.clone()));
        assert_eq!(from_rows(&[0.0, 0.0, 0.0, 0.5, 1.0, 1.0, 1.0, 0.5], 4), Some(vec![Rgb([0, 0, 0]), Rgb([255, 255, 255])]));
        assert_eq!(from_rows(&[0.0, 0.0], 2), None);
    }

    #[test]
    fn edits_keep_to_the_palette() {
        let mut p = vec![Rgb([1, 1, 1]), Rgb([2, 2, 2]), Rgb([3, 3, 3])];
        move_to(&mut p, 0, 2).unwrap();
        assert_eq!(p, [Rgb([2, 2, 2]), Rgb([3, 3, 3]), Rgb([1, 1, 1])]);
        assert_eq!(add(&mut p, Some(99), Rgb([9, 9, 9])), Ok(3));
        assert_eq!(remove(&mut p, 1), Ok(Rgb([3, 3, 3])));
        assert!(remove(&mut p, 3).is_err());
        assert!(set(&mut p, 5, Rgb([0, 0, 0])).is_err());
        assert!(move_to(&mut p, 0, 3).is_err());
        let mut full = vec![Rgb([0, 0, 0]); EDIT_MAX_COLORS];
        assert!(add(&mut full, None, Rgb([0, 0, 0])).is_err());
        assert!(parse_strict(&json!(["#000", "x"])).is_err());
    }

    #[test]
    fn the_strip_shares_the_width() {
        let s = strip(&[Rgb([255, 0, 0]), Rgb([0, 0, 255])], 4, 2).unwrap();
        assert_eq!(s.len(), 4 * 2 * 4);
        assert_eq!(&s[0..4], &[255, 0, 0, 255]);
        assert_eq!(&s[8..12], &[0, 0, 255, 255]);
        assert!(strip(&[], 4, 2).is_none());
        assert_eq!(Rgb([250, 250, 250]).ink(), Rgb([0, 0, 0]));
    }
}

#[cfg(test)]
mod fixture {
    use serde_json::Value;

    use super::*;

    /// The shared vectors (`fixtures/palette.json`), which the Python SDK reads too.
    #[test]
    fn the_shared_vectors_hold() {
        let v: Value = serde_json::from_str(include_str!("../fixtures/palette.json")).unwrap();
        for c in v["read"].as_array().unwrap() {
            assert_eq!(to_value(&parse_value(&c["value"])), c["colors"], "{}", c["value"]);
        }
        for c in v["rows"].as_array().unwrap() {
            let values: Vec<f64> = c["values"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
            let got = from_rows(&values, c["cols"].as_u64().unwrap() as usize).map(|p| to_value(&p));
            assert_eq!(got.unwrap_or(Value::Null), c["colors"], "{}", c["values"]);
        }
        for c in v["to_rows"].as_array().unwrap() {
            let rows = to_rows(&parse_value(&c["colors"]));
            assert_eq!(serde_json::to_value(rows).unwrap(), c["values"]);
        }
    }
}
