//! What beaten creatures leave (`rules::drops`): each drop rolled on its own, from a seed.

use std::collections::BTreeMap;
use std::sync::Arc;

use content::{ItemDrop, Space};
use rules::battle::{Battle, BattleKind, BattleSetup, Outcome};
use rules::config::{Config, Period};
use rules::dex::Dex;
use rules::drops::{after_battle, chance, defeated, roll, Dropped};
use rules::mon::{create_mon, MonSpec};

mod fixture;

fn drop(item: &str, rate: f64, count: [u16; 2]) -> ItemDrop {
    ItemDrop { item: item.into(), rate, count, ..Default::default() }
}

/// How many of `seeds` rolls of `tables` leave `item`.
fn times(tables: &[&[ItemDrop]], prospecting: u16, item: &str, seeds: u32) -> u32 {
    (0..seeds).filter(|&s| roll(tables, prospecting, s).iter().any(|d| d.item == item)).count() as u32
}

/// A rate of 0 never drops, 100 always does, one in between about as often as it says; the
/// same seed always leaves the same.
#[test]
fn each_drop_comes_as_often_as_its_rate() {
    let never = [drop("fur_tuft", 0.0, [1, 1])];
    let always = [drop("fur_tuft", 100.0, [1, 1])];
    let half = [drop("fur_tuft", 50.0, [1, 1])];
    let tenth = [drop("fur_tuft", 10.0, [1, 1])];
    assert_eq!(times(&[&never], 100, "fur_tuft", 2000), 0);
    assert_eq!(times(&[&always], 100, "fur_tuft", 2000), 2000);
    let n = times(&[&half], 100, "fur_tuft", 2000);
    assert!((900..1100).contains(&n), "50% over 2000 rolls: {n}");
    let n = times(&[&tenth], 100, "fur_tuft", 2000);
    assert!((150..250).contains(&n), "10% over 2000 rolls: {n}");
    // the same seed, the same drops (fixed seeds give fixed answers)
    for s in [1, 7, 42, 123_456] {
        assert_eq!(roll(&[&half, &tenth], 100, s), roll(&[&half, &tenth], 100, s));
    }
    assert_eq!(roll(&[&always], 100, 3), vec![Dropped { item: "fur_tuft".into(), count: 1 }]);
}

/// Each drop of each creature is rolled on its own: two creatures with the same sure drop
/// leave two (one line), and drops of different items come apart, in table order.
#[test]
fn several_creatures_roll_every_drop() {
    let a = [drop("fur_tuft", 100.0, [1, 1]), drop("pebble_chip", 100.0, [1, 1])];
    let b = [drop("fur_tuft", 100.0, [1, 1]), drop("sprig", 0.0, [1, 1])];
    assert_eq!(roll(&[&a, &b], 100, 9), vec![Dropped { item: "fur_tuft".into(), count: 2 }, Dropped { item: "pebble_chip".into(), count: 1 }]);
    assert!(roll(&[], 100, 9).is_empty(), "nothing beaten, nothing left");
    // independent: two 50% drops both come about a quarter of the time, neither about a quarter
    let two = [drop("fur_tuft", 50.0, [1, 1]), drop("sprig", 50.0, [1, 1])];
    let (mut both, mut none) = (0, 0);
    for s in 0..4000 {
        match roll(&[&two], 100, s).len() {
            2 => both += 1,
            0 => none += 1,
            _ => {}
        }
    }
    assert!((850..1150).contains(&both) && (850..1150).contains(&none), "both {both}, none {none}");
}

/// A count range gives every number in it, nothing outside it.
#[test]
fn a_count_range_stays_in_its_bounds() {
    let range = [drop("pebble_chip", 100.0, [1, 3])];
    let mut seen = [0u32; 5];
    for s in 0..600 {
        let d = roll(&[&range], 100, s);
        assert_eq!(d.len(), 1);
        seen[d[0].count as usize] += 1;
    }
    assert_eq!((seen[0], seen[4]), (0, 0), "{seen:?}");
    assert!(seen[1..=3].iter().all(|&n| n > 120), "each of 1, 2, 3 about a third: {seen:?}");
    assert_eq!(roll(&[&[drop("sprig", 100.0, [2, 2])]], 100, 5)[0].count, 2);
}

/// Prospecting raises every chance in proportion, never past certain; under a drop's lock it
/// can't come at all.
#[test]
fn prospecting_raises_chances_and_opens_locks() {
    let tenth = drop("fur_tuft", 10.0, [1, 1]);
    assert_eq!((chance(&tenth, 100), chance(&tenth, 200), chance(&tenth, 50)), (0.1, 0.2, 0.05));
    assert_eq!(chance(&drop("fur_tuft", 80.0, [1, 1]), 300), 1.0, "at most certain");
    let n = times(&[std::slice::from_ref(&tenth)], 200, "fur_tuft", 2000);
    assert!((330..470).contains(&n), "10% at 200 prospecting over 2000 rolls: {n}");
    let locked = ItemDrop { min_prospecting: 150, ..drop("moth_dust", 100.0, [1, 1]) };
    assert_eq!((chance(&locked, 149), chance(&locked, 150)), (0.0, 1.0));
    assert_eq!(times(&[std::slice::from_ref(&locked)], 100, "moth_dust", 500), 0);
    assert_eq!(times(&[std::slice::from_ref(&locked)], 150, "moth_dust", 500), 500);
    // a locked drop still takes its draws: the next drop comes the same, locked or open
    let after = drop("sprig", 100.0, [1, 3]);
    let table = [locked, after];
    for s in 0..200 {
        let sprigs = |prospecting| roll(&[&table], prospecting, s).into_iter().find(|d| d.item == "sprig").map(|d| d.count);
        assert_eq!(sprigs(100), sprigs(150), "seed {s}");
    }
}

/// From a battle: only a battle won leaves anything, and only its knocked-out creatures roll
/// (one caught, still standing, doesn't); the same battle always leaves the same.
#[test]
fn a_battle_won_rolls_its_knocked_out_creatures() {
    let mut c = fixture::content();
    for id in ["nibbler", "pebblet"] {
        let mut cr = c.creatures.get(id).unwrap().clone();
        cr.drops = vec![drop(&format!("{id}_bit"), 100.0, [1, 1])];
        c.creatures.put(cr, Space::Content);
    }
    let dex = Arc::new(Dex::from_content(&c).unwrap());
    let mon = |sp: &str| create_mon(&dex, &MonSpec::new(sp, 10), None, &Config::default());
    let setup = |kind| BattleSetup {
        kind, size: 1, seed: 77, config: Config::default(), period: Period::Day,
        player_name: "You".into(), player_party: vec![mon("brawler")], bag: BTreeMap::new(),
        foe_name: "Foe".into(), foe_party: vec![mon("nibbler"), mon("pebblet"), mon("voltkit")], pool: vec![],
    };
    let mut b = Battle::new(dex.clone(), setup(BattleKind::Trainer));
    assert_eq!(b.seed, 77);
    b.sides[1].party[0].hp = 0;
    b.sides[1].party[1].hp = 0;
    assert!(defeated(&b).is_empty() && after_battle(&b, 100).is_empty(), "not won (yet)");
    for out in [Outcome::Lose, Outcome::Ran] {
        b.outcome = Some(out);
        assert!(after_battle(&b, 100).is_empty(), "{out:?}");
    }
    b.outcome = Some(Outcome::Win);
    // the third (voltkit, no drops) still stands: caught, say
    assert_eq!(defeated(&b), vec![dex.sp("nibbler"), dex.sp("pebblet")]);
    let got = after_battle(&b, 100);
    assert_eq!(got, vec![Dropped { item: "nibbler_bit".into(), count: 1 }, Dropped { item: "pebblet_bit".into(), count: 1 }]);
    assert_eq!(after_battle(&b, 100), got, "the same battle, the same drops");
    // the pebblet caught instead (still standing): only the nibbler's
    b.sides[1].party[1].hp = 5;
    assert_eq!(after_battle(&b, 100), vec![Dropped { item: "nibbler_bit".into(), count: 1 }]);
}
