//! The kit check at the variant ceiling: `dead_variants` keeps one bit per (variant, face,
//! mate), 12 MiB for 4,096 variants on six faces, where lists of indices took up to 800 MB. A
//! counting allocator measures the peak each call holds above what was held before it, and the
//! test holds it to `BOUND`. One test in its own file, so no other test allocates beside it.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

use content::*;

/// The most the kit check may hold at once at the ceiling: 2.5 times the bits of a six-faced
/// kit (12 MiB), for the variants, their dead marks and the allocator's slack.
const BOUND: usize = 32 << 20;
// six faces of bits at the ceiling are 12 MiB: the bound and the arithmetic move together
const _: () = {
    let max = MODULE_MAX_VARIANTS as usize;
    assert!(max * 6 * max / 8 == 12 << 20);
    assert!((12 << 20) * 5 / 2 <= BOUND);
};

struct Counting;

static NOW: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

fn grew(by: usize) {
    let now = NOW.fetch_add(by, Relaxed) + by;
    PEAK.fetch_max(now, Relaxed);
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            grew(layout.size());
        }
        p
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc_zeroed(layout) };
        if !p.is_null() {
            grew(layout.size());
        }
        p
    }

    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        unsafe { System.dealloc(p, layout) };
        NOW.fetch_sub(layout.size(), Relaxed);
    }

    unsafe fn realloc(&self, p: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let q = unsafe { System.realloc(p, layout, size) };
        if !q.is_null() {
            if size > layout.size() {
                grew(size - layout.size());
            } else {
                NOW.fetch_sub(layout.size() - size, Relaxed);
            }
        }
        q
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// What `f` returns, and the most it held at once above what was held before it.
fn peak_of<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let before = NOW.load(Relaxed);
    PEAK.store(before, Relaxed);
    let out = f();
    (out, PEAK.load(Relaxed) - before)
}

fn stroke(id: String, east: &str) -> Module {
    Module {
        id,
        layer: ModuleLayer::Stroke,
        style: "fence".into(),
        mesh: "models/m.glb".into(),
        sockets: Faces(
            [("north", "w"), ("east", east), ("south", "w"), ("west", "w")]
                .into_iter()
                .map(|(k, v)| (k.into(), v.into()))
                .collect(),
        ),
        ..Default::default()
    }
}

/// A stroke kit of exactly `MODULE_MAX_VARIANTS` variants: 4,092 pieces open all round that
/// meet each other (one variant each, every one a mate of every other), and one whose east
/// socket meets nothing, in its four turns. The four die, each on the face its east turned to.
/// Then a volume kit of as many variants, on six faces.
#[test]
fn the_kit_check_at_the_variant_ceiling_stays_under_its_bound() {
    let max = MODULE_MAX_VARIANTS as usize;
    let mut kit: Vec<Module> = (0..max - 4).map(|i| stroke(format!("p{i:04}"), "w")).collect();
    kit.push(stroke("q".into(), "z-"));
    let variants = layer_variants(&kit, ModuleLayer::Stroke);
    assert_eq!(variants.len(), max);

    let started = Instant::now();
    let (dead, peak) = peak_of(|| dead_variants(&variants));
    eprintln!(
        "dead_variants: {max} variants in {:?}, peak {peak} B",
        started.elapsed()
    );
    let want: Vec<(usize, usize)> = (0..4).map(|t| (max - 4 + t, (1 + t) % 4)).collect();
    assert_eq!(dead, want);
    // four faces of bits for each variant: 4096 * 4 * 4096 / 8 bytes, counted, under the bound
    let bits = max * 4 * max / 8;
    assert!(peak >= bits, "the allocator counted {peak} B, less than the bits ({bits} B)");
    assert!(peak <= BOUND, "dead_variants held {peak} B at the ceiling, past {BOUND} B");

    let started = Instant::now();
    let (said, peak) = peak_of(|| kit_problems(&kit, ModuleLayer::Stroke));
    eprintln!(
        "kit_problems: {max} variants in {:?}, peak {peak} B",
        started.elapsed()
    );
    let toward = ["to the east", "to the south", "to the west", "to the north"];
    let want: Vec<String> = (0..4)
        .map(|t| format!("modules: layer stroke: q (turn {t}, mirror 0) has no mate {}", toward[t]))
        .collect();
    assert_eq!(said, want);
    assert!(peak <= BOUND, "kit_problems held {peak} B at the ceiling, past {BOUND} B");

    // the volume layer's six faces, the bound's own figure: 1,024 lopsided modules of four
    // turns each (the oversized kit's test has one more, and is refused for it)
    let kit: Vec<Module> = (0..max / 4)
        .map(|i| Module {
            id: format!("m{i:04}"),
            mesh: "models/m.glb".into(),
            occupancy: Some(Occupancy {
                low: "0001".into(),
                high: "0000".into(),
            }),
            ..Default::default()
        })
        .collect();
    let variants = layer_variants(&kit, ModuleLayer::Volume);
    assert_eq!(variants.len(), max);
    let started = Instant::now();
    let (dead, peak) = peak_of(|| dead_variants(&variants));
    eprintln!(
        "dead_variants: {max} volume variants in {:?}, peak {peak} B",
        started.elapsed()
    );
    let bits = max * 6 * max / 8;
    assert!(peak >= bits, "the allocator counted {peak} B, less than the bits ({bits} B)");
    assert!(peak <= BOUND, "dead_variants held {peak} B at the ceiling, past {BOUND} B");
    let (said, peak) = peak_of(|| kit_problems(&kit, ModuleLayer::Volume));
    eprintln!("kit_problems: {max} volume variants, peak {peak} B");
    assert_eq!(said.iter().filter(|s| s.contains("has no mate")).count(), dead.len());
    assert!(peak <= BOUND, "kit_problems held {peak} B at the ceiling, past {BOUND} B");
}
