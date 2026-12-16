//! The game's item ball (`docs/research/gatherable-items.md`, criterion 8): a container that
//! blocks the way while it holds its item, its emptied look a prop with nothing to it that
//! doesn't, so a ball taken is gone and walked through. Both records write back to the very
//! same bytes, and the pickup sound they go with is there.

use std::path::Path;

use content::*;

fn root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

#[test]
fn the_item_ball_is_a_container_gone_once_taken() {
    let c = disk::load(root());
    let ball = c.props.get("item_ball").expect("the item ball");
    assert_eq!((ball.category.as_str(), ball.blocks, ball.footprint, ball.emptied.as_deref()), ("container", true, [1, 1], Some("item_ball_taken")));
    assert!(!ball.parts.is_empty(), "something to see while it holds its item");
    let taken = c.props.get("item_ball_taken").expect("its emptied look");
    assert_eq!((taken.category.as_str(), taken.blocks, taken.parts.len(), taken.model.as_deref()), ("container", false, 0, None), "nothing to see, nothing in the way");
    let problems: Vec<String> = c.validate().into_iter().filter(|p| p.contains("item_ball")).collect();
    assert!(problems.is_empty(), "{problems:?}");
    for id in ["item_ball", "item_ball_taken"] {
        let was = std::fs::read_to_string(root().join(format!("content/data/props/{id}.json"))).unwrap().replace("\r\n", "\n");
        assert_eq!(to_text(c.props.get(id).unwrap()), was, "{id}: read and written as it is");
    }
    assert!(root().join("content/assets/sounds/pickup.wav").is_file(), "the pickup sound");
}
