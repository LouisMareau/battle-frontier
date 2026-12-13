//! The detail layer's module fields (`docs/research/auto-detail.md`, findings 20, 21 and 25):
//! `slot`, `needs`, `style`, `max_run` and `count`, each refused with its own words where it's
//! wrong; an edge piece laid as authored and turned round (when its ends differ), a vertex
//! piece one way, every variant weighing the module's weight whole; sockets that are sets of
//! words, mating where they share one. The committed modules read and write back to the very
//! same bytes.

use std::path::Path;

use content::socket::tags_mate;
use content::*;

fn piece(json: &str) -> Module {
    serde_json::from_str(json).unwrap()
}

fn said(m: &Module) -> Vec<String> {
    m.problems(&|id| ["span", "post", "joint"].contains(&id))
}

const SPAN: &str = r#"{ "id": "span", "layer": "detail", "slot": "edge", "mesh": "models/span.glb", "weight": 3,
    "style": "iron", "needs": ["hole_edge"], "sockets": { "start": "rail", "end": "post" } }"#;
const POST: &str = r#"{ "id": "post", "layer": "detail", "slot": "vertex", "mesh": "models/post.glb", "weight": 1,
    "style": "iron", "needs": ["corner"], "sockets": { "join": "rail|post" } }"#;

#[test]
fn the_committed_modules_save_as_they_are() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/data/modules");
    let mut n = 0;
    for e in std::fs::read_dir(&dir).unwrap() {
        let path = e.unwrap().path();
        let was = std::fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
        let m: Module = serde_json::from_str(&was).unwrap();
        assert_eq!(to_text(&m), was, "{}", path.display());
        n += 1;
    }
    assert!(n > 0);
}

#[test]
fn a_detail_piece_reads_and_writes_its_fields() {
    let mut m = piece(SPAN);
    m.needs = vec!["path_side".into(), "cliff_top".into()];
    m.max_run = 2;
    m.count = Some(DetailCount { min: None, max: Some(4), scope: "group".into() });
    let text = to_text(&m);
    assert!(text.contains("\"slot\": \"edge\""), "{text}");
    assert!(text.contains("\"needs\": [\"cliff_top\", \"path_side\"]"), "needs written in order: {text}");
    assert!(text.contains("\"sockets\": {\n    \"start\": \"rail\",\n    \"end\": \"post\"\n  }"), "start, then end: {text}");
    assert!(text.contains("\"max_run\": 2") && text.contains("\"scope\": \"group\"") && !text.contains("\"min\""), "{text}");
    let back: Module = serde_json::from_str(&text).unwrap();
    assert_eq!(to_text(&back), text);
    assert!(said(&piece(SPAN)).is_empty(), "{:?}", said(&piece(SPAN)));
    assert!(said(&piece(POST)).is_empty(), "{:?}", said(&piece(POST)));
}

#[test]
fn what_is_wrong_with_a_detail_piece_is_said() {
    let span = piece(SPAN);
    assert_eq!(said(&Module { slot: String::new(), ..span.clone() }), ["no slot: a detail piece says where it stands (edge, vertex, face or cell)"]);
    assert_eq!(said(&Module { slot: "corner".into(), ..span.clone() }), ["slot \"corner\": no such slot (edge, vertex, face, cell)"]);
    // the faces are the slot kind's
    let mut m = span.clone();
    m.sockets.0.insert("join".into(), "rail".into());
    assert_eq!(said(&m), ["sockets \"join\": no such face (start, end)"]);
    let mut m = span.clone();
    m.sockets.0.remove("end");
    assert_eq!(said(&m), ["sockets: none on end (every face of a detail edge piece has one)"]);
    let cell = Module { slot: "cell".into(), ..span.clone() };
    assert_eq!(said(&cell), ["sockets \"start\": a cell piece has none", "sockets \"end\": a cell piece has none"]);
    assert!(said(&Module { sockets: Faces::default(), ..cell }).is_empty());
    // sockets are words or sets of words, never signed or turned
    for bad in ["rail|", "rail+", "Rail|post", "cap@1", "rail||post"] {
        let mut m = span.clone();
        m.sockets.0.insert("start".into(), bad.into());
        assert_eq!(said(&m), [format!("sockets start: \"{bad}\" is not a socket (names of a-z, 0-9 and _ starting with a letter, joined by |)")]);
    }
    // needs
    let m = Module { needs: vec!["hole_edge".into(), "Cliff".into(), "hole_edge".into()], ..span.clone() };
    assert_eq!(said(&m), ["needs \"Cliff\": not a tag, nor tags any one of which will do (names of a-z, 0-9 and _ starting with a letter, joined by |)", "needs names \"hole_edge\" twice"]);
    assert!(said(&Module { needs: vec!["end|line|corner".into()], ..piece(POST) }).is_empty(), "a need any one of whose tags will do");
    // max_run and count
    assert_eq!(said(&Module { max_run: 2, ..piece(POST) }), ["max_run on a vertex piece: runs are of edge pieces"]);
    assert!(said(&Module { max_run: 2, ..span.clone() }).is_empty());
    let count = |min, max, scope: &str| Some(DetailCount { min, max, scope: scope.into() });
    assert_eq!(said(&Module { count: count(Some(3), Some(2), "group"), ..span.clone() }), ["count: min 3 above max 2"]);
    assert_eq!(said(&Module { count: count(None, Some(2), "floor"), ..span.clone() }), ["count scope \"floor\": group, run, building"]);
    assert_eq!(said(&Module { count: count(Some(1), None, "run"), ..piece(POST) }), ["count scope run on a vertex piece: runs are of edge pieces"]);
    assert!(said(&Module { count: count(Some(1), Some(1), "building"), ..piece(POST) }).is_empty());
    // the detail fields on another layer
    let stroke = Module { id: "rail".into(), layer: ModuleLayer::Stroke, style: "fence".into(), mesh: "m.glb".into(), ..Default::default() };
    assert_eq!(
        said(&Module { slot: "edge".into(), needs: vec!["path_side".into()], max_run: 1, count: count(None, Some(1), "group"), ..stroke }),
        [
            "slot on the stroke layer: only detail modules have one",
            "needs on the stroke layer: only detail modules have it",
            "max_run on the stroke layer: only detail modules have it",
            "count on the stroke layer: only detail and volume modules have it"
        ]
    );
    // a style is a stroke's or a detail piece's
    assert!(said(&Module { style: String::new(), ..span }).is_empty(), "an unstyled detail piece is fine");
}

#[test]
fn an_edge_piece_turns_round_and_keeps_its_weight() {
    let span = module_variants(&piece(SPAN));
    assert_eq!(span.iter().map(|v| (v.turn, v.flip, v.weight)).collect::<Vec<_>>(), [(0, false, 3 * 840), (2, false, 3 * 840)]);
    let words = |v: &ModuleVariant| v.faces.iter().map(|f| f.as_ref().map(|t| t.name.clone())).collect::<Vec<_>>();
    assert_eq!(words(&span[0]), [Some("rail".into()), Some("post".into()), None]);
    assert_eq!(words(&span[1]), [Some("post".into()), Some("rail".into()), None], "turned round: its ends swap");
    // the same word at both ends, a vertex piece, a cell piece: one way only
    let mut even = piece(SPAN);
    even.sockets.0.insert("end".into(), "rail".into());
    assert_eq!(module_variants(&even).len(), 1);
    let post = module_variants(&piece(POST));
    assert_eq!(post.len(), 1);
    assert_eq!(words(&post[0]), [None, None, Some("post|rail".into())], "a set, sorted");
    assert_eq!(post[0].weight, 840);
    let cell = Module { slot: "cell".into(), sockets: Faces::default(), ..piece(SPAN) };
    assert_eq!(module_variants(&cell).len(), 1);
    // a socket that isn't one: no variants (the content check says why)
    let mut bad = piece(SPAN);
    bad.sockets.0.insert("start".into(), "rail+".into());
    assert!(module_variants(&bad).is_empty());
}

#[test]
fn socket_sets_mate_where_they_share_a_word() {
    let tag = |s: &str| socket_set(s).map(|w| socket::Tag { name: w.join("|"), sign: None, rot: None }).unwrap();
    let mates = |a: &str, b: &str| tags_mate(ModuleLayer::Detail, Some(&tag(a)), Some(&tag(b)));
    assert!(mates("rail", "rail|post") && mates("rail", "post|rail") && mates("rail|post", "rail"));
    assert!(!mates("plain", "rail|post"));
    assert!(mates("a|b", "b|c") && !mates("a|b", "c|d"));
    assert!(!tags_mate(ModuleLayer::Detail, Some(&tag("rail")), None), "a missing socket meets nothing");
    assert_eq!(socket_set("rail|post|rail"), Some(vec!["post".to_string(), "rail".to_string()]));
    // the other layers' grammar has no sets
    assert!(socket::Tag::parse("rail|post").is_none());
    // a hand-made kit: mating is the same from either side
    let joint = piece(r#"{ "id": "joint", "layer": "detail", "slot": "vertex", "mesh": "m.glb", "weight": 2, "sockets": { "join": "rail" }, "not_next_to": ["span"] }"#);
    let vs: Vec<ModuleVariant> = layer_variants([&piece(SPAN), &piece(POST), &joint], ModuleLayer::Detail);
    assert_eq!(vs.iter().map(|v| (v.module.as_str(), v.turn)).collect::<Vec<_>>(), [("joint", 0), ("post", 0), ("span", 0), ("span", 2)]);
    let mut pairs = 0;
    for a in &vs {
        for b in &vs {
            for (fa, fb) in [(0, 2), (1, 2)] {
                let (Some(x), Some(y)) = (&a.faces[fa], &b.faces[fb]) else { continue };
                let one = a.mates(fa, b);
                let other = tags_mate(ModuleLayer::Detail, Some(y), Some(x)) && !a.not_next_to.contains(&b.module) && !b.not_next_to.contains(&a.module);
                assert_eq!(one, other, "{} {fa} / {} {fb}", a.module, b.module);
                pairs += usize::from(one);
            }
        }
    }
    // the span's rail end and its post end both meet the post; the joint never meets the span
    assert_eq!(pairs, 4);
    // the kit check has nothing to say of a detail kit's mates (a slot may always take none)
    assert!(kit_problems([&piece(SPAN), &piece(POST), &joint], ModuleLayer::Detail).is_empty());
}
