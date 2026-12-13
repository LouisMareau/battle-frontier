//! The solver's fuzz and regression harness (`world::wfc_fuzz`) on its committed specs and
//! seeds, held to the limits in `fixtures/wfc_thresholds.json`, and the tests that prove it
//! bites: an injected solver bug, a breached limit and hand-made bad maps each fail it.
//!
//! `WFC_FUZZ_REPORT=1` prints the table and the limits to commit (`-- --nocapture`);
//! `WFC_FUZZ_CASES=10` runs ten times the maps (a deep run, by hand: its numbers aren't the
//! committed ones, so the limits aren't checked then).

use std::sync::OnceLock;

use content::{Content, ModuleLayer};
use world::kit::Kit;
use world::volume::window;
use world::wfc_fuzz::{check_curves, check_detail, check_thresholds, check_volume, detail_content, limits, run, Fault, Limits, SpecReport, SPECS};
use world::WorldMap;

fn content() -> &'static Content {
    static C: OnceLock<Content> = OnceLock::new();
    C.get_or_init(|| content::disk::load(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))))
}

fn scale() -> u32 {
    std::env::var("WFC_FUZZ_CASES").ok().and_then(|s| s.parse().ok()).unwrap_or(1)
}

/// Every spec run once, unfaulted (shared by the tests).
fn reports() -> &'static Vec<SpecReport> {
    static R: OnceLock<Vec<SpecReport>> = OnceLock::new();
    R.get_or_init(|| SPECS.iter().map(|s| run(s, content(), Fault::None, scale())).collect())
}

fn committed() -> Vec<Limits> {
    limits(include_str!("fixtures/wfc_thresholds.json")).unwrap()
}

/// No panic, every result valid or an explicit conflict, every property held, and the numbers
/// within their committed limits.
#[test]
fn the_harness_holds_on_its_committed_seeds() {
    let started = std::time::Instant::now();
    let reports = reports();
    if std::env::var_os("WFC_FUZZ_REPORT").is_some() {
        for r in reports {
            println!("{}", r.row());
        }
        for r in reports {
            println!("{}", r.proposed());
        }
        println!("fuzz: {:.1} s", started.elapsed().as_secs_f64());
    }
    for r in reports {
        assert!(r.invalid.is_empty(), "{}: {} invalid, first: {:#?}", r.spec, r.invalid.len(), &r.invalid[..r.invalid.len().min(5)]);
        assert!(r.laid > 0, "{}: nothing laid", r.spec);
    }
    // the starter kit never fails a window (design card 9)
    assert_eq!(reports.iter().find(|r| r.spec == "volume_starter").unwrap().unsolved, 0);
    if scale() == 1 {
        check_thresholds(reports, &committed()).unwrap_or_else(|e| panic!("over the committed limits:\n{}", e.join("\n")));
    }
}

/// The limits are what time the harness may take: in all, no more than 5 million steps.
#[test]
fn the_committed_limits_cover_every_spec_within_the_budget() {
    let l = committed();
    for s in SPECS {
        assert!(l.iter().any(|l| l.spec == s.name), "{}: no limits committed", s.name);
    }
    assert!(l.iter().map(|l| l.max_total_steps).sum::<u64>() <= 5_000_000);
}

/// An injected solver bug is caught: a table that lets any piece stand next to any other, and
/// a global rule's propagator left out, each give results the checker refuses.
#[test]
fn an_injected_solver_bug_fails_the_harness() {
    let spec = |name: &str| *SPECS.iter().find(|s| s.name == name).unwrap();
    let loose = run(&spec("volume_random"), content(), Fault::LooseCompat, 1);
    assert!(loose.invalid.iter().any(|e| e.contains("don't mate")), "a loose table went unseen: {:?}", loose.invalid.first());
    let skipped = run(&spec("volume_count"), content(), Fault::SkipCount, 1);
    assert!(skipped.invalid.iter().any(|e| e.contains("not the rule")), "a rule left out went unseen: {:?}", skipped.invalid.first());
    // detail pieces laid where their needs aren't
    let loose = run(&spec("detail_edits"), content(), Fault::LooseDetail, 1);
    assert!(loose.invalid.iter().any(|e| e.contains("stands in no slot that takes it")), "loosened detail pieces went unseen: {:?}", loose.invalid.first());
}

/// A breached limit fails, naming the spec and the metric; a spec with no limits fails too.
#[test]
fn a_threshold_breach_fails_the_harness() {
    let reports = reports();
    let halved: Vec<Limits> = committed().into_iter().map(|l| Limits { max_p99_steps: l.max_p99_steps / 2, max_total_steps: l.max_total_steps / 2, ..l }).collect();
    let e = check_thresholds(reports, &halved).unwrap_err();
    assert!(e.iter().any(|e| e.starts_with("volume_starter: p99 steps")), "{e:?}");
    assert!(e.iter().any(|e| e.contains("total steps")), "{e:?}");
    // the curves layer's steps are guarded too, not only the volumes'
    assert!(e.iter().any(|e| e.starts_with("curves_styles: p99 steps")), "{e:?}");
    assert!(e.iter().any(|e| e.starts_with("curves_styles: total steps")), "{e:?}");
    // and the detail layer's
    assert!(e.iter().any(|e| e.starts_with("detail_edits: p99 steps")), "{e:?}");
    assert!(e.iter().any(|e| e.starts_with("detail_edits: total steps")), "{e:?}");
    let rates: Vec<Limits> = committed().into_iter().map(|l| Limits { max_unsolved_permille: 0, max_refused_permille: 0, ..l }).collect();
    let e = check_thresholds(reports, &rates).unwrap_err();
    assert!(e.iter().any(|e| e.starts_with("volume_count: unsolved rate")), "{e:?}");
    assert!(e.iter().any(|e| e.starts_with("detail_edits: refused rate")), "{e:?}");
    let missing: Vec<Limits> = committed().into_iter().filter(|l| l.spec != "curves_styles").collect();
    assert_eq!(check_thresholds(reports, &missing).unwrap_err(), ["curves_styles: no limits in the thresholds file"]);
    let missing: Vec<Limits> = committed().into_iter().filter(|l| l.spec != "detail_edits").collect();
    assert_eq!(check_thresholds(reports, &missing).unwrap_err(), ["detail_edits: no limits in the thresholds file"]);
    assert!(limits(r#"{"specs": [{"spec": "x", "max_unsolved_permille": 0, "max_refused_permille": 0, "max_p99_steps": 1, "max_total_steps": 1}]}"#).is_err(), "a limit needs its why");
}

/// The checkers aren't vacuous: hand-made bad maps each fail them.
#[test]
fn the_checkers_refuse_bad_maps() {
    let c = content();
    let kit = Kit::of(c, ModuleLayer::Volume).unwrap();
    let house = WorldMap::from_record(c.maps.get("block_house").unwrap());
    assert_eq!(check_volume(&house, &kit, None), Vec::<String>::new());
    // a piece taken away, one that doesn't fill its blocks, one where no block is
    let mut gone = house.clone();
    let i = gone.modules.iter().position(|p| p.layer == ModuleLayer::Volume).unwrap();
    gone.modules.remove(i);
    assert!(check_volume(&gone, &kit, None).iter().any(|e| e.starts_with("no piece")));
    let mut wrong = house.clone();
    let i = wrong.modules.iter().position(|p| p.layer == ModuleLayer::Volume && p.module != "solid").unwrap();
    wrong.modules[i].module = "solid".into();
    wrong.modules[i].turn = 0;
    wrong.modules[i].flip = false;
    assert!(check_volume(&wrong, &kit, None).iter().any(|e| e.contains("doesn't fill")), "{:?}", check_volume(&wrong, &kit, None));
    let mut stray = house.clone();
    let mut p = stray.modules.iter().find(|p| p.layer == ModuleLayer::Volume).unwrap().clone();
    p.at = [40, 40];
    stray.modules.push(p);
    assert!(check_volume(&stray, &kit, None).iter().any(|e| e.contains("where no block is")));
    // two pieces that fill their blocks but don't mate: every variant of each node's code
    // tried at one node until a neighbour refuses it
    let mut found = false;
    'outer: for i in (0..house.modules.len()).filter(|&i| house.modules[i].layer == ModuleLayer::Volume) {
        let at = &house.modules[i];
        let code = kit.variants()[kit.index_of(&at.module, at.turn, at.flip).unwrap() as usize].occupancy;
        for v in kit.variants().iter().filter(|v| v.occupancy == code) {
            let mut m = house.clone();
            (m.modules[i].module, m.modules[i].turn, m.modules[i].flip) = (v.module.clone(), v.turn, v.flip);
            if check_volume(&m, &kit, None).iter().any(|e| e.contains("don't mate")) {
                found = true;
                break 'outer;
            }
        }
    }
    assert!(found, "no piece of the house refuses a neighbour");
    // strokes: a laid fence, then a piece taken, a piece turned, a piece left where no stroke is
    let mut m = WorldMap::new("t", "Test", 24, 6, "grass");
    m.level.fill(0);
    m.strokes = vec![content::Stroke { style: "fence".into(), points: vec![[1, 1], [21, 1]], ..Default::default() }];
    m.modules = world::stroke_layer::lay(&m, c).unwrap().modules;
    assert_eq!(check_curves(&m, c), Vec::<String>::new());
    let mut gone = m.clone();
    gone.modules.remove(3);
    assert!(check_curves(&gone, c).iter().any(|e| e.starts_with("no fence piece")));
    let mut turned = m.clone();
    turned.modules[3].turn = (turned.modules[3].turn + 1) % 4;
    assert!(!check_curves(&turned, c).is_empty());
    let mut no_posts = m.clone();
    for p in no_posts.modules.iter_mut().filter(|p| p.module == "fence_post") {
        p.module = "fence_run".into();
    }
    assert!(check_curves(&no_posts, c).iter().any(|e| e.contains("without a post")), "{:?}", check_curves(&no_posts, c));
    let mut stray = m.clone();
    stray.modules[3].at = [5, 4];
    assert!(check_curves(&stray, c).iter().any(|e| e.contains("where no fence goes")));
    // detail: a row of blocks and a path, laid; then a tuft moved off its grass border, a
    // second piece in a slot, a post where a lip doesn't meet it
    let dc = detail_content(c, false);
    let mut m = WorldMap::new("t", "Test", 14, 10, "grass");
    m.level.fill(0);
    m.blocks = (2..7).map(|x| content::Block { at: [x, 2], slab: 0, style: String::new() }).collect();
    m.strokes = vec![content::Stroke { style: "path".into(), points: vec![[1, 13], [25, 13]], ..Default::default() }];
    m.wfc.insert(ModuleLayer::Detail.name().into(), content::Wfc { seed: 7, v: content::WFC_VERSION });
    let kit = world::volume::kit(&dc).unwrap();
    let all: Vec<_> = m.blocks.iter().map(|b| (b.at[0], b.at[1], b.slab)).collect();
    assert!(window::relay(&mut m, &window::Rules::new(&kit, &dc), &all).unwrap().is_ok());
    m.modules = world::stroke_layer::lay(&m, &dc).unwrap().modules;
    let laid = world::detail_layer::relay(&mut m, &dc, &[]).unwrap();
    assert!(laid.unlaid.is_empty() && laid.steps > 0, "{laid:?}");
    assert_eq!(check_detail(&m, &dc), Vec::<String>::new());
    let detail = |m: &WorldMap, id: &str| m.modules.iter().position(|p| p.layer == ModuleLayer::Detail && p.module.starts_with(id));
    for id in ["fuzz_lip", "fuzz_kerb", "fuzz_tuft"] {
        assert!(detail(&m, id).is_some(), "no {id} laid: {:?}", m.modules);
    }
    let mut moved = m.clone();
    let i = detail(&moved, "fuzz_tuft").unwrap();
    moved.modules[i].at = [9, 1];
    assert!(check_detail(&moved, &dc).iter().any(|e| e.contains("stands in no slot")), "{:?}", check_detail(&moved, &dc));
    let mut two = m.clone();
    let mut p = two.modules[detail(&two, "fuzz_lip").unwrap()].clone();
    p.module = if p.module == "fuzz_lip" { "fuzz_lip_alt" } else { "fuzz_lip" }.into();
    two.modules.push(p);
    assert!(check_detail(&two, &dc).iter().any(|e| e.starts_with("two pieces")), "{:?}", check_detail(&two, &dc));
    // a post at the row's end (block (6, 2)'s top corner, half cells (14, 4)), its lip taken out
    let mut posted = m.clone();
    posted.modules.retain(|p| !(p.layer == ModuleLayer::Detail && [[14, 5], [13, 4]].contains(&p.at)));
    posted.modules.push(content::ModulePut { layer: ModuleLayer::Detail, at: [14, 4], slab: 1, module: "fuzz_lip_post".into(), turn: 0, flip: false, by_hand: false });
    assert!(check_detail(&posted, &dc).iter().any(|e| e.contains("don't meet")), "{:?}", check_detail(&posted, &dc));
}
