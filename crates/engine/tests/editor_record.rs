//! B195: a node's editor data goes out with its `done` (or `cached`) record, the moment it
//! finishes, as well as in the run's reply, so an editor has it before a slow node downstream
//! lets the run end.

use plumcraft_engine::data::Plane;
use plumcraft_engine::exec::{self, EDITOR_KEY, Memo};
use plumcraft_engine::{CancelToken, Cx, Data, Emit, Engine, Inputs, Node, Outputs};
use plumcraft_proto::catalogue::{NodeDef, Port};
use plumcraft_proto::error::NodeError;
use plumcraft_proto::event::{NodeState, StatusRecord};
use plumcraft_proto::run::{RunReply, RunRequest};
use plumcraft_proto::session::EngineInfo;
use serde_json::json;

/// Sends its editor `{"t.kind": {"value": <its input>}}`.
struct Edited;

impl Node for Edited {
    fn def(&self) -> NodeDef {
        NodeDef {
            id: "t.edited".into(),
            inputs: vec![Port { name: "v".into(), ty: "INT".into(), default: json!(3), ..Default::default() }],
            outputs: vec![Port { name: "out".into(), ty: "INT".into(), ..Default::default() }],
            ..Default::default()
        }
    }

    fn run(&self, i: &Inputs, _: &mut Cx) -> Result<Outputs, NodeError> {
        let v = i.get("v").and_then(Data::json).cloned().unwrap_or(json!(0));
        Ok(Outputs::from([("out".to_owned(), Data::Json(v.clone())), (EDITOR_KEY.to_owned(), Data::Json(json!({"t.kind": {"value": v}})))]))
    }
}

#[derive(Default)]
struct Log(Vec<StatusRecord>);

impl Emit for Log {
    fn status(&mut self, rec: StatusRecord) {
        self.0.push(rec);
    }
}

fn run(e: &Engine, memo: &mut Memo) -> (RunReply, Vec<StatusRecord>) {
    let req: RunRequest = serde_json::from_value(json!({
        "run_id": "r", "generation": 1,
        "graph": {"kind": "inline", "graph": {"version": 1, "nodes": {"n": {"kind": "t.edited", "values": {"v": 7}}}, "wires": []}},
    }))
    .unwrap();
    let plane = Plane { store: None, shm: false, urls: false, max_inline: 1 << 20 };
    let mut log = Log::default();
    let reply = exec::run(e, &req, &mut log, &CancelToken::default(), "test", memo, &plane);
    (reply, log.0)
}

#[test]
fn the_done_and_cached_records_carry_the_nodes_editor_data() {
    let e = Engine::new(EngineInfo { id: "t".into(), salt: "t".into(), ..Default::default() }).with_store(None).with_node(Box::new(Edited));
    let mut memo = Memo::default();
    for want in [NodeState::Done, NodeState::Cached] {
        let (reply, records) = run(&e, &mut memo);
        assert_eq!(reply.nodes["n"].state, want, "{reply:?}");
        let finished = records.iter().find(|r| r.node_id == "n" && r.state == want).expect("the node's finishing record");
        assert_eq!(finished.editor.get("t.kind"), Some(&json!({"value": 7})), "{want:?}: {finished:?}");
        assert_eq!(finished.editor, reply.nodes["n"].editor, "{want:?}: the record's is the reply's");
        assert!(records.iter().filter(|r| r.state != want).all(|r| r.editor.is_empty()), "only the finishing record carries it");
    }
}
