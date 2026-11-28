//! The text engine: the thin engine PlumCraft's interface is proven on (plan milestone S4). No
//! domain knowledge in the editor, no the research software: a handful of text nodes, plus three that exist for
//! the conformance suite (`text.slow`, which reports progress and honours cancel, `text.gate`, which
//! waits for a file and honours cancel, and
//! `text.fail`).

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

pub mod files;
pub mod pairs;

use std::time::{Duration, Instant};

use plumcraft_engine::{Array, Cx, Data, Engine, Inputs, Node, Outputs};
use plumcraft_proto::catalogue::{Media, NodeDef, PathHint, Port, Socket, WireType, core_types};
use plumcraft_proto::error::NodeError;
use plumcraft_proto::session::EngineInfo;
use serde_json::{Value, json};

pub const TEXT: &str = core_types::TEXT;
pub const STRING: &str = "STRING";
pub const INT: &str = "INT";
pub const FLOAT: &str = "FLOAT";
pub const BOOL: &str = "BOOL";
pub const ENUM: &str = "ENUM";
pub const TABLE: &str = core_types::TABLE;
pub const ARRAY: &str = plumcraft_proto::catalogue::core_types::ARRAY;

/// What the `text` family's nodes do, as the editor shows it with a node's help.
pub const FAMILY: &str = "Nodes that make, change and count text, read and write text files, and convert between text, tables, JSON and arrays.";

/// The largest file `text.load` reads.
const MAX_LOAD: u64 = 64 << 20;
/// The longest text `text.repeat` makes.
const MAX_REPEAT: usize = 64 << 20;

/// A demo graph: a literal through a slow node, replace, upper case and a word count, with a
/// failing branch beside it. The CLI and the viewer open it when given no workflow.
pub const DEMO_WORKFLOW: &str = r#"{
  "version": 1,
  "nodes": {
    "story":  {"kind": "text.literal", "values": {"text": "A corgi naps on a floral carpet.\nThe carpet is red and gold."}},
    "think":  {"kind": "text.slow",    "values": {"seconds": 2.0}},
    "swap":   {"kind": "text.replace", "values": {"find": "corgi", "with": "very good corgi"}},
    "shout":  {"kind": "text.upper"},
    "count":  {"kind": "text.words"},
    "broken": {"kind": "text.fail"},
    "after":  {"kind": "text.lower"}
  },
  "wires": [
    {"from": {"node": "story", "port": "text"}, "to": {"node": "think", "port": "text"}},
    {"from": {"node": "think", "port": "text"}, "to": {"node": "swap",  "port": "text"}},
    {"from": {"node": "swap",  "port": "text"}, "to": {"node": "shout", "port": "text"}},
    {"from": {"node": "swap",  "port": "text"}, "to": {"node": "count", "port": "text"}},
    {"from": {"node": "story", "port": "text"}, "to": {"node": "broken", "port": "text"}},
    {"from": {"node": "broken", "port": "text"}, "to": {"node": "after", "port": "text"}}
  ]
}"#;

/// The same engine written in Python (`python/src/plumcraft_text`), as a mode 2 process: the
/// command and environment that start it from this checkout, under `uv run` (it needs numpy and
/// commonkit; `uv` syncs the project's environment on first use). `$PLUMCRAFT_UV` overrides the
/// `uv` binary.
pub fn python_command() -> (Vec<String>, Vec<(String, String)>) {
    let uv = std::env::var("PLUMCRAFT_UV").unwrap_or_else(|_| "uv".into());
    let project = concat!(env!("CARGO_MANIFEST_DIR"), "/../../python");
    (vec![uv, "run".into(), "--quiet".into(), "--project".into(), project.into(), "python".into(), "-m".into(), "plumcraft_text".into()], Vec::new())
}

/// The engine, ready to host.
pub fn engine() -> Engine {
    let info = EngineInfo {
        id: "text".into(),
        name: "Text".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        salt: plumcraft_engine::salt(&format!("rs:plumcraft-text+{}", env!("CARGO_PKG_VERSION")), &plumcraft_engine::code_digest!()),
        ..Default::default()
    };
    let mut e = Engine::new(info)
        .with_acknowledgements(plumcraft_engine::workspace_acknowledgements(Vec::new()))
        .with_wire_type(core_types::text())
        .with_wire_type(WireType { id: STRING.into(), media: Media::Scalar, ..Default::default() })
        .with_wire_type(WireType { id: INT.into(), media: Media::Scalar, ..Default::default() })
        .with_wire_type(WireType { id: FLOAT.into(), media: Media::Scalar, ..Default::default() })
        .with_wire_type(WireType { id: BOOL.into(), media: Media::Scalar, ..Default::default() })
        .with_wire_type(WireType { id: ENUM.into(), media: Media::Scalar, ..Default::default() })
        .with_wire_type(core_types::table())
        .with_wire_type(core_types::array())
        .with_wire_type(core_types::json());
    for w in files::wire_types() {
        e = e.with_wire_type(w);
    }
    for n in nodes().into_iter().chain(files::nodes()).chain(pairs::nodes()) {
        e = e.with_node(n);
    }
    e.with_family("text", "Text", FAMILY).with_building_blocks()
}

fn nodes() -> Vec<Box<dyn Node>> {
    vec![
        Box::new(Simple {
            id: "text.literal",
            display: "Text",
            description: "Text typed into the node, as a value other nodes can take.",
            inputs: vec![widget("text", STRING, json!(""), "The text this node gives, typed here")],
            output: (TEXT, "The text as typed"),
            f: |i| ok(json!(s(i, "text"))),
        }),
        Box::new(Simple {
            id: "text.upper",
            display: "Upper case",
            description: "The text in upper case, by Unicode's case rules (ß becomes SS).",
            inputs: vec![socket("text", "The text to change")],
            output: (TEXT, "The text with every letter in upper case"),
            f: |i| ok(json!(s(i, "text").to_uppercase())),
        }),
        Box::new(Simple {
            id: "text.lower",
            display: "Lower case",
            description: "The text in lower case, by Unicode's case rules.",
            inputs: vec![socket("text", "The text to change")],
            output: (TEXT, "The text with every letter in lower case"),
            f: |i| ok(json!(s(i, "text").to_lowercase())),
        }),
        Box::new(Simple {
            id: "text.reverse",
            display: "Reverse",
            description: "The text backwards, one Unicode character (code point) at a time, so a letter and a combining accent after it come apart.",
            inputs: vec![socket("text", "The text to reverse")],
            output: (TEXT, "The text with its characters in reverse order"),
            f: |i| ok(json!(s(i, "text").chars().rev().collect::<String>())),
        }),
        Box::new(Simple {
            id: "text.replace",
            display: "Replace",
            description: "Every occurrence of find in the text replaced by with, case sensitive. An empty find is an error.",
            inputs: vec![
                socket("text", "The text to search"),
                widget("find", STRING, json!(""), "The text to look for, exactly as written (case matters); it must not be empty"),
                widget("with", STRING, json!(""), "What each match becomes; left empty, the matches are deleted"),
            ],
            output: (TEXT, "The text with every match replaced"),
            f: |i| {
                let find = s(i, "find");
                if find.is_empty() {
                    return Err(NodeError::new(NodeError::CONFIG, "find is empty"));
                }
                ok(json!(s(i, "text").replace(&find, &s(i, "with"))))
            },
        }),
        Box::new(Simple {
            id: "text.join",
            display: "Join",
            description: "Two texts joined into one, a then sep then b.",
            inputs: vec![
                socket("a", "The text that comes first"),
                socket("b", "The text that comes second"),
                widget("sep", STRING, json!(" "), "What goes between a and b (a space unless changed; empty joins them directly)"),
            ],
            output: (TEXT, "a, the separator and b as one text"),
            f: |i| ok(json!(format!("{}{}{}", s(i, "a"), s(i, "sep"), s(i, "b")))),
        }),
        Box::new(Simple {
            id: "text.words",
            display: "Word count",
            description: "How many words the text has: runs of characters between spaces, tabs and line breaks (Unicode white space).",
            inputs: vec![socket("text", "The text to count the words of")],
            output: (INT, "The number of words in the text"),
            f: |i| ok(json!(s(i, "text").split_whitespace().count())),
        }),
        Box::new(Simple {
            id: "text.fail",
            display: "Fail",
            description: "Always fails, for seeing how a failed node and the nodes after it look and behave.",
            inputs: vec![socket("text", "Any text; the node fails without reading it")],
            output: (TEXT, "Never given: the node always fails"),
            f: |_| Err(NodeError::new(NodeError::OP, "this node always fails")),
        }),
        Box::new(Slow),
        Box::new(Gate),
        Box::new(Widgets),
        Box::new(Simple {
            id: "text.repeat",
            display: "Repeat",
            description: "The text repeated end to end a number of times. A result over 64 MiB is an error.",
            inputs: vec![
                socket("text", "The text to repeat"),
                Port {
                    name: "times".into(),
                    ty: INT.into(),
                    default: json!(2),
                    min: Some(0.0),
                    max: Some(1e6),
                    tooltip: Some("How many copies to make, 0 to 1,000,000 (0 gives empty text)".into()),
                    ..Default::default()
                },
            ],
            output: (TEXT, "The copies of the text, end to end"),
            f: |i| {
                let text = s(i, "text");
                let times = i.get("times").and_then(Data::json).and_then(Value::as_u64).unwrap_or(2).min(1_000_000);
                let len = usize::try_from(times).ok().and_then(|t| t.checked_mul(text.len())).filter(|n| *n <= MAX_REPEAT);
                if len.is_none() {
                    return Err(NodeError::new(NodeError::CONFIG, format!("the result would exceed {} MiB", MAX_REPEAT >> 20)));
                }
                ok(json!(text.repeat(usize::try_from(times).unwrap_or(0))))
            },
        }),
        Box::new(Simple {
            id: "text.letters",
            display: "Letter counts (a–z)",
            description: "How often each Latin letter a to z appears in the text, upper and lower case counted together, as a table in alphabetical order. Other characters, and letters that don't appear, are left out.",
            inputs: vec![socket("text", "The text to count the letters of")],
            output: (TABLE, "A table with a letter column (a to z) and a count column"),
            f: |i| ok(letters(&s(i, "text"))),
        }),
        Box::new(Simple {
            id: "text.codes",
            display: "Code points",
            description: "The Unicode code point of each character of the text, in order, as a 1-D array of unsigned 32-bit integers.",
            inputs: vec![socket("text", "The text to read the characters of")],
            output: (ARRAY, "One code point for each character, as unsigned 32-bit integers"),
            f: |i| {
                let codes: Vec<u8> = s(i, "text").chars().flat_map(|c| u32::from(c).to_le_bytes()).collect();
                let n = codes.len() as u64 / 4;
                Ok(Data::Array(Array::new("<u4", vec![n], codes)))
            },
        }),
        Box::new(Simple {
            id: "text.load",
            display: "Load text",
            description: "Reads a text file on the engine's machine. A file over 64 MiB, or one that isn't UTF-8, is an error.",
            inputs: vec![Port {
                name: "path".into(),
                ty: STRING.into(),
                default: json!(""),
                path: Some(PathHint { mode: "open".into(), ..Default::default() }),
                tooltip: Some("The text file to read: UTF-8, at most 64 MiB".into()),
                ..Default::default()
            }],
            output: (TEXT, "The file's text"),
            f: |i| {
                let path = s(i, "path");
                if path.is_empty() {
                    return Err(NodeError::new(NodeError::CONFIG, "path is empty"));
                }
                let meta = std::fs::metadata(&path).map_err(|e| NodeError::new(NodeError::CONFIG, format!("{path}: {e}")))?;
                if meta.len() > MAX_LOAD {
                    return Err(NodeError::new(NodeError::CONFIG, format!("{path}: larger than {} MiB", MAX_LOAD >> 20)));
                }
                let bytes = std::fs::read(&path).map_err(|e| NodeError::new(NodeError::OP, format!("{path}: {e}")))?;
                let text = String::from_utf8(bytes).map_err(|_| NodeError::new(NodeError::OP, format!("{path}: not UTF-8 text")))?;
                ok(json!(text))
            },
        }),
    ]
}

fn ok(v: Value) -> Result<Data, NodeError> {
    Ok(Data::Json(v))
}

/// The output port's name for an output type.
fn out_port(ty: &str) -> &'static str {
    match ty {
        INT => "count",
        TABLE => "table",
        ARRAY => "codes",
        _ => "text",
    }
}

/// Letter counts as a table: the Latin letters a–z, case-folded, in alphabetical order. (Rust's
/// `is_alphabetic` and Python's `isalpha` disagree on parts of Unicode, so both engines count
/// a–z and stay identical.)
fn letters(text: &str) -> Value {
    let mut counts: std::collections::BTreeMap<char, u64> = std::collections::BTreeMap::new();
    for c in text.chars().filter(char::is_ascii_alphabetic).map(|c| c.to_ascii_lowercase()) {
        *counts.entry(c).or_default() += 1;
    }
    json!({"columns": [
        {"name": "letter", "type": STRING, "values": counts.keys().map(|c| c.to_string()).collect::<Vec<_>>()},
        {"name": "count", "type": INT, "values": counts.values().collect::<Vec<_>>()},
    ]})
}

fn s(i: &Inputs, k: &str) -> String {
    match i.get(k) {
        Some(Data::Json(Value::String(s))) => s.clone(),
        Some(Data::Json(Value::Null)) | None => String::new(),
        Some(Data::Json(v)) => v.to_string(),
        Some(Data::Array(a)) => format!("array {}", a.dtype),
        Some(Data::Audio(a)) => format!("audio {} Hz", a.sample_rate),
        Some(Data::Blob(b)) => format!("blob {}", b.handle),
        Some(Data::List(l)) => format!("a list of {}", l.items.len()),
    }
}

fn socket(name: &str, tip: &str) -> Port {
    Port { name: name.into(), ty: TEXT.into(), socket: Some(Socket::Socket), tooltip: Some(tip.into()), ..Default::default() }
}

fn widget(name: &str, ty: &str, default: Value, tip: &str) -> Port {
    Port { name: name.into(), ty: ty.into(), default, tooltip: Some(tip.into()), ..Default::default() }
}

fn text_out(tip: &str) -> Port {
    Port { name: "text".into(), ty: TEXT.into(), tooltip: Some(tip.into()), ..Default::default() }
}

/// A one-output node from a function.
struct Simple {
    id: &'static str,
    display: &'static str,
    description: &'static str,
    inputs: Vec<Port>,
    /// The output's type and tooltip.
    output: (&'static str, &'static str),
    f: fn(&Inputs) -> Result<Data, NodeError>,
}

impl Node for Simple {
    fn def(&self) -> NodeDef {
        let (ty, tip) = self.output;
        NodeDef {
            id: self.id.into(),
            display: self.display.into(),
            category: vec!["Text".into()],
            description: self.description.into(),
            inputs: self.inputs.clone(),
            outputs: vec![Port { name: out_port(ty).into(), ty: ty.into(), tooltip: Some(tip.into()), ..Default::default() }],
            family: "text".into(),
            ..Default::default()
        }
    }

    fn run(&self, inputs: &Inputs, _cx: &mut Cx) -> Result<Outputs, NodeError> {
        Ok(Outputs::from([(out_port(self.output.0).to_owned(), (self.f)(inputs)?)]))
    }
}

/// Every kind of widget a face can hold, for the editors' inline-edit tests (N4 slice 2): a text,
/// a whole and a fractional number with their ranges, a switch, a choice, several choices,
/// several lines and a colour. It says what it was given, one line a setting (as the Python
/// engine's `widgets_text`).
struct Widgets;

impl Node for Widgets {
    fn def(&self) -> NodeDef {
        let hint = |name: &str, widget: &str, default: Value, tip: &str| Port { widget: Some(widget.into()), ..self::widget(name, STRING, default, tip) };
        NodeDef {
            id: "text.widgets".into(),
            display: "Every widget".into(),
            category: vec!["Text".into(), "Testing".into()],
            description:
                "One setting of every kind a node can have, for testing how an editor shows and edits them. It writes out what it was given, a line for each."
                    .into(),
            inputs: vec![
                socket("text", "The text on the first line, its case set by mode while flag is on"),
                self::widget("label", STRING, json!("hello"), "A line of text, written before the text"),
                Port {
                    min: Some(0.0),
                    max: Some(10.0),
                    step: Some(1.0),
                    ..self::widget("count", INT, json!(3), "A whole number from 0 to 10, written out as count=")
                },
                Port {
                    min: Some(0.0),
                    max: Some(1.0),
                    decimals: Some(2),
                    ..self::widget("amount", FLOAT, json!(0.5), "A number from 0 to 1, written out to two decimals")
                },
                self::widget("flag", BOOL, json!(true), "On, mode sets the text's case; off, the text is left as it is"),
                Port {
                    choices: Some(vec![json!("upper"), json!("lower"), json!("title")]),
                    ..self::widget("mode", ENUM, json!("upper"), "The case to put the text in while flag is on: upper, lower or title")
                },
                hint("tags", "multichoice", json!(""), "Several choices at once, written out as tags="),
                hint("note", "multiline", json!(""), "Several lines of text, written out last"),
                hint("tint", "hexcolor", json!("#3366cc"), "A colour as #rrggbb, written out as tint="),
            ],
            outputs: vec![text_out("What the node was given, a line for each setting")],
            family: "text".into(),
            ..Default::default()
        }
    }

    fn run(&self, inputs: &Inputs, _cx: &mut Cx) -> Result<Outputs, NodeError> {
        let json_of = |k: &str| inputs.get(k).and_then(Data::json).cloned().unwrap_or(Value::Null);
        let text = s(inputs, "text");
        let flag = json_of("flag").as_bool().unwrap_or(true);
        let mode = s(inputs, "mode");
        let shown = if !flag {
            text.clone()
        } else {
            match mode.as_str() {
                "upper" => text.to_uppercase(),
                "lower" => text.to_lowercase(),
                "title" => title_case(&text),
                _ => text.clone(),
            }
        };
        let count = json_of("count");
        let amount = json_of("amount").as_f64().unwrap_or(0.0);
        let out = format!(
            "{}: {shown}\ncount={} amount={amount:.2} flag={} mode={mode}\ntags={} tint={}\n{}",
            s(inputs, "label"),
            count.as_i64().map_or_else(|| count.to_string(), |n| n.to_string()),
            if flag { "on" } else { "off" },
            s(inputs, "tags"),
            s(inputs, "tint"),
            s(inputs, "note"),
        );
        Ok(Outputs::from([("text".to_owned(), Data::Json(json!(out)))]))
    }
}

/// Python's `str.title` for the Latin letters: each run of letters starts upper case, the rest
/// lower.
fn title_case(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let mut in_word = false;
    for c in t.chars() {
        if c.is_alphabetic() {
            if in_word {
                out.extend(c.to_lowercase());
            } else {
                out.extend(c.to_uppercase());
            }
            in_word = true;
        } else {
            out.push(c);
            in_word = false;
        }
    }
    out
}

/// Passes text through once the file `open` names exists: a node that waits for a signal rather
/// than a time, so a check that cancels it or starts another run over it does so while it is
/// certainly working, however busy the machine (the person check's F29 and F36). It says it is
/// waiting (`progress` 0, stage "waiting"), stops on cancel, and gives up with an error after
/// `timeout` seconds. No file named: it passes at once.
struct Gate;

impl Node for Gate {
    fn def(&self) -> NodeDef {
        NodeDef {
            id: "text.gate".into(),
            display: "Gate".into(),
            category: vec!["Text".into(), "Testing".into()],
            description: "Passes the text on once the file open names exists, waiting until then and stopping when cancelled; after timeout seconds it fails. For testing runs that wait on a signal.".into(),
            inputs: vec![
                socket("text", "The text to pass on"),
                self::widget("open", STRING, json!(""), "The path of the file to wait for; left empty, the text passes at once"),
                Port {
                    min: Some(0.0),
                    max: Some(600.0),
                    ..self::widget("timeout", FLOAT, json!(60.0), "How long to wait for the file before failing, in seconds (0 to 600)")
                },
            ],
            outputs: vec![text_out("The same text, once the file exists")],
            family: "text".into(),
            ..Default::default()
        }
    }

    fn run(&self, inputs: &Inputs, cx: &mut Cx) -> Result<Outputs, NodeError> {
        let open = s(inputs, "open");
        let timeout = inputs.get("timeout").and_then(Data::json).and_then(Value::as_f64).unwrap_or(60.0).clamp(0.0, 600.0);
        let start = Instant::now();
        while !open.is_empty() && !std::path::Path::new(&open).exists() {
            if cx.cancelled() {
                return Err(NodeError::cancelled());
            }
            if start.elapsed().as_secs_f64() > timeout {
                return Err(NodeError::new(NodeError::OP, format!("the gate's file never came: {open}")));
            }
            cx.progress(0.0, Some("waiting"));
            std::thread::sleep(Duration::from_millis(20));
        }
        Ok(Outputs::from([("text".to_owned(), Data::Json(json!(s(inputs, "text"))))]))
    }
}

/// Passes text through after `seconds`, reporting progress in tenths and stopping early on
/// cancel: the conformance suite's long node.
struct Slow;

impl Node for Slow {
    fn def(&self) -> NodeDef {
        NodeDef {
            id: "text.slow".into(),
            display: "Slow".into(),
            category: vec!["Text".into(), "Testing".into()],
            description: "Passes the text on after a wait, reporting its progress and stopping when cancelled. For testing long runs.".into(),
            inputs: vec![
                socket("text", "The text to pass on"),
                Port { min: Some(0.0), max: Some(600.0), ..self::widget("seconds", FLOAT, json!(1.0), "How long to wait, in seconds (0 to 600)") },
            ],
            outputs: vec![text_out("The same text, after the wait")],
            family: "text".into(),
            ..Default::default()
        }
    }

    fn run(&self, inputs: &Inputs, cx: &mut Cx) -> Result<Outputs, NodeError> {
        let seconds = inputs.get("seconds").and_then(Data::json).and_then(Value::as_f64).unwrap_or(1.0).clamp(0.0, 600.0);
        let total = Duration::from_secs_f64(seconds);
        let start = Instant::now();
        while start.elapsed() < total {
            if cx.cancelled() {
                return Err(NodeError::cancelled());
            }
            let done = start.elapsed().as_secs_f64() / seconds.max(f64::EPSILON);
            cx.progress(done, Some(&format!("{:.0}%", done * 100.0)));
            std::thread::sleep(Duration::from_millis(10));
        }
        Ok(Outputs::from([("text".to_owned(), Data::Json(json!(s(inputs, "text"))))]))
    }
}
