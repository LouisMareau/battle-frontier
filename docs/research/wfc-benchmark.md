# The WFC solver measured: windows, budgets, AC-4 and articulation

Dated 2026-12-12. Card E-359 (item st_f5a7fd13), by Bram Ferro. Replaces the unmeasured 16 ms and 100 ms targets of the vault note `Knowledge/WFC engine design` (section 8, decision D3 sizes from `docs/research/wfc-port-and-windows.md` section G) with measurements, and sets the default budgets in code. Labels: **[F]** measured or read here, **[I]** a decision of this report (reversible), **[?]** not measured.

## Answer in one paragraph

A 16×16×4 window solves in 4 to 11 ms natively and 5 to 13 ms in WebAssembly for kits of 16 to 256 variants, so **the 16 ms target is adopted** for windows up to 16×16×4 (the hardest kit measured reaches 20 ms native and 37 ms in WebAssembly at worst). A 32×32×4 window takes 45 to 130 ms on both targets, so **the 100 ms target is revised**: 32×32×4 is the largest window the tools should allow, its single solve is about 130 ms at worst (no backtracking budget exhausted), and anything larger is time-sliced. Time goes mostly to choosing the next node, not to propagation: `Solver::pick` scans every node each decision, so a solve is O(n²) and a step costs 0.6 µs on 1,024 nodes but 2 to 4 µs on 4,096; plain bitset propagation of the same 32×32×4 solve takes about 5 ms against the solver's 65 ms. **AC-4 is not needed**: an AC-4 prototype was 2.2 to 31 times slower than bitset AC-3 on every grid. **Articulation forcing is not needed**: `Connected` without it adds about 140 backtracks on 16×16×4 and 410 on 32×32×4 (over three runs), no contradiction, and the corridor test of the local re-solve costs one backtrack per corridor cell. Defaults set in code: `Budgets::DEFAULT` = 100,000 steps, 1,000 backtracks a run, 2 restarts (a hopeless 32×32×4 kit now gives up in about 60 ms instead of running for 7 to 18 s), the local re-solve's generic `r_max` 8, and the floors' `r_max` 12 (a 25×25 window round a click lays in about 2 ms).

**Update 2026-12-13 (card E-364, item st_f896615b, by Bram Ferro).** `Solver::pick` now pops a lazy heap instead of scanning every node, and whole-set floor lays get `Budgets::for_cells` (`steps = max(100_000, 32 × cells)`). Re-measured on the same machine, old and new code side by side (section "Re-measured 2026-12-13" below; the 2026-12-12 tables are kept as they were): every spec takes **exactly the same steps, backtracks and restarts** as before, and a **32×32×4 window now solves in 4 to 68 ms natively and 6 to 87 ms in WebAssembly** for every kit that doesn't exhaust its budget, so **"100 ms for any window" is restored** (the 130 ms revision is withdrawn). A **256×256 flagstones lay now completes in about 160 to 170 ms** (240 ms at worst) on both targets, where before it gave up after 100,000 steps in 2.4 to 2.7 s.

## Machine, builds, harness

- **[F]** Intel Core Ultra 7 270K Plus, 31.4 GB RAM, Windows 11 Home 10.0.26300; rustc 1.99.0; trunk 0.21.14; Chrome 158.0.8127.109 (headless through `tools/cdp.mjs`, WebGPU flags of the other checks).
- **[F]** Native: `cargo test --release -p engine-world --test wfc_bench -- --ignored --nocapture` (release profile: opt-level 3, thin LTO), clock `Instant`. WebAssembly: `trunk build --release`, then `node tools/wfcbench.mjs` (Chrome port 9537), clock `performance.now()` (the page's, 0.1 ms resolution: sub-millisecond WebAssembly times are coarse).
- **[F]** One harness for both: `world::wfc_bench` (outside `wfc`, since it reads a clock the solver never does) solves each spec of `crates/world/tests/fixtures/wfc_bench.json` from its seeds; the app's `wfcbench:` command runs it in the page. The step, backtrack and restart counts are the same on both targets for every spec (the solver is deterministic across targets).
- **[F]** Grids: 6 directions (±x, ±z, ±y), every cell joined both ways; random kits (`wfc_bench::kit`): each ordered pair allowed per direction with the stated density, every variant allowed beside itself (so a solution exists), weights 1 to 8. "MaxRun on every row": no more than 2 of the kit's first quarter in a row along every x row. "Connected ground": the first half of the kit walkable, open every way, the ground layer one piece with its two far corners walkable. Unless stated, budgets are generous (50 M steps, 100,000 backtracks a run, 5 restarts) to see the natural cost; "default budgets" uses `Budgets::DEFAULT`.
- **[F]** The floors rows go through the whole facade (`floors::lay` via `golden::lay`: content, graph, tables, pins, solve), on the project's only real set (the flagstones of `content/data/props`, weights 1.5, 1.5, 2, 3) and the rimmed marble set of the tests; the facade does not return the solver's counts, so only times are given.

## Measured

Times in ms per solve (mean and max over the runs); steps, backtracks and restarts summed over the runs; ns/step = total time / total steps.

### Native (release)

| spec | runs | solved | contradiction | budget | ms mean | ms max | steps | backtracks | restarts | ns/step |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| grid 16x16x4, 16 variants | 3 | 3 | 0 | 0 | 4.35 | 4.39 | 20634 | 0 | 0 | 632 |
| grid 16x16x4, 64 variants | 3 | 3 | 0 | 0 | 5.06 | 5.14 | 17801 | 0 | 0 | 852 |
| grid 16x16x4, 256 variants | 3 | 3 | 0 | 0 | 9.11 | 9.22 | 17283 | 0 | 0 | 1582 |
| grid 16x16x4, 64 variants, density 20 | 3 | 3 | 0 | 0 | 10.71 | 14.14 | 151543 | 2408 | 0 | 212 |
| grid 16x16x4, 64 variants, MaxRun on every row | 3 | 3 | 0 | 0 | 6.05 | 6.12 | 27127 | 0 | 0 | 669 |
| grid 16x16x4, 64 variants, Connected ground | 3 | 3 | 0 | 0 | 6.72 | 6.79 | 20336 | 142 | 0 | 992 |
| grid 32x32x4, 16 variants | 3 | 3 | 0 | 0 | 58.89 | 59.21 | 83953 | 0 | 0 | 2105 |
| grid 32x32x4, 64 variants | 3 | 3 | 0 | 0 | 65.13 | 65.49 | 72422 | 0 | 0 | 2698 |
| grid 32x32x4, 256 variants | 3 | 3 | 0 | 0 | 81.26 | 81.45 | 69891 | 0 | 0 | 3488 |
| grid 32x32x4, 64 variants, density 20 | 3 | 3 | 0 | 0 | 6868.85 | 17774.80 | 45932349 | 604249 | 6 | 449 |
| grid 32x32x4, 64 variants, MaxRun on every row | 3 | 3 | 0 | 0 | 79.56 | 80.03 | 109222 | 0 | 0 | 2185 |
| grid 32x32x4, 64 variants, Connected ground | 3 | 3 | 0 | 0 | 105.41 | 106.33 | 81437 | 409 | 0 | 3883 |
| floors flagstones 16x16 | 5 | 5 | 0 | 0 | 0.54 | 0.63 | | | | |
| floors flagstones 32x32 | 5 | 5 | 0 | 0 | 4.86 | 5.03 | | | | |
| floors flagstones 64x64 | 5 | 5 | 0 | 0 | 65.55 | 68.17 | | | | |
| floors marble rims 32x32 | 5 | 5 | 0 | 0 | 0.87 | 0.91 | | | | |
| window 5x5 (r 2, one click), flagstones | 20 | 20 | 0 | 0 | 0.04 | 0.06 | | | | |
| window 17x17 (r 8), flagstones | 10 | 10 | 0 | 0 | 0.63 | 0.67 | | | | |
| window 25x25 (r 12), flagstones | 10 | 10 | 0 | 0 | 2.18 | 2.25 | | | | |
| grid 16x16x4, 64 variants, density 20, default budgets | 3 | 3 | 0 | 0 | 13.84 | 20.03 | 146367 | 1818 | 1 | 284 |
| grid 16x16x4, 256 variants, Connected, default budgets | 3 | 3 | 0 | 0 | 14.91 | 15.71 | 19806 | 154 | 0 | 2258 |
| grid 32x32x4, 64 variants, density 20, default budgets | 3 | 0 | 0 | 3 | 56.03 | 62.28 | 300000 | 2601 | 1 | 560 |
| grid 32x32x4, 256 variants, Connected, default budgets | 3 | 3 | 0 | 0 | 128.14 | 131.33 | 79197 | 488 | 0 | 4854 |

### WebAssembly (the built site in Chrome)

| spec | runs | solved | contradiction | budget | ms mean | ms max | steps | backtracks | restarts | ns/step |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| grid 16x16x4, 16 variants | 3 | 3 | 0 | 0 | 5.53 | 9.20 | 20634 | 0 | 0 | 804 |
| grid 16x16x4, 64 variants | 3 | 3 | 0 | 0 | 4.73 | 5.10 | 17801 | 0 | 0 | 798 |
| grid 16x16x4, 256 variants | 3 | 3 | 0 | 0 | 10.67 | 11.80 | 17283 | 0 | 0 | 1852 |
| grid 16x16x4, 64 variants, density 20 | 3 | 3 | 0 | 0 | 12.90 | 16.50 | 151543 | 2408 | 0 | 255 |
| grid 16x16x4, 64 variants, MaxRun on every row | 3 | 3 | 0 | 0 | 4.87 | 5.20 | 27127 | 0 | 0 | 538 |
| grid 16x16x4, 64 variants, Connected ground | 3 | 3 | 0 | 0 | 7.67 | 8.00 | 20336 | 142 | 0 | 1131 |
| grid 32x32x4, 16 variants | 3 | 3 | 0 | 0 | 44.97 | 46.10 | 83953 | 0 | 0 | 1607 |
| grid 32x32x4, 64 variants | 3 | 3 | 0 | 0 | 49.83 | 50.70 | 72422 | 0 | 0 | 2064 |
| grid 32x32x4, 256 variants | 3 | 3 | 0 | 0 | 81.60 | 83.00 | 69891 | 0 | 0 | 3503 |
| grid 32x32x4, 64 variants, density 20 | 3 | 3 | 0 | 0 | 6872.83 | 18080.70 | 45932349 | 604249 | 6 | 449 |
| grid 32x32x4, 64 variants, MaxRun on every row | 3 | 3 | 0 | 0 | 56.80 | 57.20 | 109222 | 0 | 0 | 1560 |
| grid 32x32x4, 64 variants, Connected ground | 3 | 3 | 0 | 0 | 91.13 | 92.50 | 81437 | 409 | 0 | 3357 |
| floors flagstones 16x16 | 5 | 5 | 0 | 0 | 0.96 | 2.60 | | | | |
| floors flagstones 32x32 | 5 | 5 | 0 | 0 | 3.84 | 4.00 | | | | |
| floors flagstones 64x64 | 5 | 5 | 0 | 0 | 47.42 | 48.60 | | | | |
| floors marble rims 32x32 | 5 | 5 | 0 | 0 | 0.72 | 0.80 | | | | |
| window 5x5 (r 2, one click), flagstones | 20 | 20 | 0 | 0 | 0.03 | 0.10 | | | | |
| window 17x17 (r 8), flagstones | 10 | 10 | 0 | 0 | 0.51 | 0.60 | | | | |
| window 25x25 (r 12), flagstones | 10 | 10 | 0 | 0 | 2.46 | 6.70 | | | | |
| grid 16x16x4, 64 variants, density 20, default budgets | 3 | 3 | 0 | 0 | 21.30 | 37.10 | 146367 | 1818 | 1 | 437 |
| grid 16x16x4, 256 variants, Connected, default budgets | 3 | 3 | 0 | 0 | 16.43 | 18.20 | 19806 | 154 | 0 | 2489 |
| grid 32x32x4, 64 variants, density 20, default budgets | 3 | 0 | 0 | 3 | 56.30 | 61.10 | 300000 | 2601 | 1 | 563 |
| grid 32x32x4, 256 variants, Connected, default budgets | 3 | 3 | 0 | 0 | 126.73 | 128.60 | 79197 | 488 | 0 | 4801 |

### AC-3 against AC-4 (native, test-only prototype)

`cargo test --release -p engine-world --lib ac4 -- --include-ignored --nocapture` (`wfc/ac4.rs`). Both engines take the same decisions (the first node with a choice, a drawn variant, no backtracking) and keep the same arc-consistent domains (`ac3_and_ac4_keep_the_same_domains` checks that node by node on 60 random small grids); time in ms per run, mean of 3, set-up in brackets.

| grid | variants | density | decisions | ended | AC-3 ms (set-up) | AC-4 ms (set-up) | AC-4 / AC-3 |
| --- | ---: | ---: | ---: | --- | ---: | ---: | ---: |
| 16x16x4 | 16 | 50 | 922 | solved | 0.58 (0.16) | 1.52 (0.17) | 2.61 |
| 16x16x4 | 64 | 50 | 1023 | solved | 1.25 (0.52) | 12.07 (0.57) | 9.68 |
| 16x16x4 | 256 | 50 | 1024 | solved | 5.27 (2.64) | 162.13 (2.26) | 30.75 |
| 16x16x4 | 64 | 20 | 229 | wipeout | 1.90 (0.53) | 4.34 (0.51) | 2.28 |
| 32x32x4 | 16 | 50 | 3655 | solved | 2.32 (0.71) | 5.83 (0.51) | 2.51 |
| 32x32x4 | 64 | 50 | 4094 | solved | 5.12 (2.08) | 50.33 (2.16) | 9.83 |
| 32x32x4 | 256 | 50 | 4096 | solved | 21.63 (10.80) | 667.11 (8.68) | 30.84 |
| 32x32x4 | 64 | 20 | 891 | wipeout | 8.64 (2.05) | 19.07 (2.15) | 2.21 |

### Re-measured 2026-12-13: the pick heap and whole-set budgets (E-364)

Same machine, toolchain and harness as above; Chrome 158 headless again. "Before" is HEAD `f028de9` (the full scan in `pick`, `floors::lay` under `Budgets::DEFAULT`), exported with `git archive` and built in its own target folder; "after" is the E-364 work folder (the lazy heap of `wfc/solver.rs` and `wfc/store.rs`, `Budgets::for_cells` in `floors::lay`). Both ran the same fixture, which gains one spec, **floors flagstones 256x256** (3 seeds). Native: `cargo test --release -p engine-world --test wfc_bench -- --ignored --nocapture` in each tree; WebAssembly: `trunk build --release`, then `node tools/wfcbench.mjs` in each tree, one after the other. Steps, backtracks and restarts were identical before and after on every grid spec and on both targets (one column each). The floors facade gives no counts; a 256×256 lay before the change is reported "unlaid" by `golden::lay`, which the harness counts as a contradiction, but it is the step budget (`Budget(Steps)` after 100,000 steps; the large-floors test of item st_ebc11535 shows it), so it shows as "0 → 3" solved here.

#### Native (release), before → after

| spec | runs | solved before → after | steps | backtracks | restarts | ms mean before | ms mean after | ms max before | ms max after | ns/step before → after |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| grid 16x16x4, 16 variants | 3 | 3 | 20634 | 0 | 0 | 4.38 | 0.96 | 4.42 | 1.01 | 637 → 140 |
| grid 16x16x4, 64 variants | 3 | 3 | 17801 | 0 | 0 | 5.10 | 1.44 | 5.20 | 1.45 | 860 → 244 |
| grid 16x16x4, 256 variants | 3 | 3 | 17283 | 0 | 0 | 9.28 | 5.31 | 9.55 | 5.38 | 1610 → 922 |
| grid 16x16x4, 64 variants, density 20 | 3 | 3 | 151543 | 2408 | 0 | 11.29 | 8.16 | 15.15 | 10.74 | 224 → 162 |
| grid 16x16x4, 64 variants, MaxRun on every row | 3 | 3 | 27127 | 0 | 0 | 6.52 | 2.60 | 6.82 | 2.62 | 721 → 287 |
| grid 16x16x4, 64 variants, Connected ground | 3 | 3 | 20336 | 142 | 0 | 7.18 | 3.18 | 7.47 | 3.21 | 1059 → 469 |
| grid 32x32x4, 16 variants | 3 | 3 | 83953 | 0 | 0 | 61.15 | 4.00 | 61.66 | 4.09 | 2185 → 143 |
| grid 32x32x4, 64 variants | 3 | 3 | 72422 | 0 | 0 | 66.63 | 6.11 | 67.27 | 6.13 | 2760 → 253 |
| grid 32x32x4, 256 variants | 3 | 3 | 69891 | 0 | 0 | 83.36 | 22.68 | 83.99 | 23.39 | 3578 → 974 |
| grid 32x32x4, 64 variants, density 20 | 3 | 3 | 45932349 | 604249 | 6 | 7128.91 | 4110.12 | 18496.56 | 10852.05 | 466 → 268 |
| grid 32x32x4, 64 variants, MaxRun on every row | 3 | 3 | 109222 | 0 | 0 | 79.66 | 16.60 | 82.72 | 16.98 | 2188 → 456 |
| grid 32x32x4, 64 variants, Connected ground | 3 | 3 | 81437 | 409 | 0 | 109.99 | 41.60 | 111.21 | 43.00 | 4052 → 1533 |
| floors flagstones 16x16 | 5 | 5 | | | | 0.55 | 0.36 | 0.65 | 0.42 | |
| floors flagstones 32x32 | 5 | 5 | | | | 4.98 | 1.38 | 5.19 | 1.42 | |
| floors flagstones 64x64 | 5 | 5 | | | | 66.95 | 5.74 | 69.41 | 6.11 | |
| floors flagstones 256x256 | 3 | 0 → 3 | | | | 2607.43 | 167.40 | 2664.53 | 240.25 | |
| floors marble rims 32x32 | 5 | 5 | | | | 0.93 | 0.98 | 1.09 | 1.15 | |
| window 5x5 (r 2, one click), flagstones | 20 | 20 | | | | 0.03 | 0.04 | 0.07 | 0.08 | |
| window 17x17 (r_max 8), flagstones | 10 | 10 | | | | 0.63 | 0.37 | 0.66 | 0.40 | |
| window 25x25 (r 12), flagstones | 10 | 10 | | | | 2.18 | 0.81 | 2.26 | 0.85 | |
| grid 16x16x4, 64 variants, density 20, default budgets | 3 | 3 | 146367 | 1818 | 1 | 14.53 | 12.34 | 21.63 | 16.43 | 298 → 253 |
| grid 16x16x4, 256 variants, Connected, default budgets | 3 | 3 | 19806 | 154 | 0 | 15.08 | 10.09 | 16.24 | 11.05 | 2284 → 1529 |
| grid 32x32x4, 64 variants, density 20, default budgets | 3 | 0 | 300000 | 2601 | 1 | 58.59 | 34.55 | 64.69 | 37.09 | 586 → 346 |
| grid 32x32x4, 256 variants, Connected, default budgets | 3 | 3 | 79197 | 488 | 0 | 134.09 | 66.19 | 136.46 | 67.80 | 5079 → 2507 |

#### WebAssembly (the built site in Chrome), before → after

| spec | runs | solved before → after | steps | backtracks | restarts | ms mean before | ms mean after | ms max before | ms max after | ns/step before → after |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| grid 16x16x4, 16 variants | 3 | 3 | 20634 | 0 | 0 | 5.77 | 2.47 | 7.00 | 3.20 | 838 → 359 |
| grid 16x16x4, 64 variants | 3 | 3 | 17801 | 0 | 0 | 4.70 | 2.03 | 4.70 | 2.20 | 792 → 343 |
| grid 16x16x4, 256 variants | 3 | 3 | 17283 | 0 | 0 | 13.50 | 9.70 | 14.20 | 9.70 | 2343 → 1684 |
| grid 16x16x4, 64 variants, density 20 | 3 | 3 | 151543 | 2408 | 0 | 13.23 | 14.40 | 16.60 | 20.70 | 262 → 285 |
| grid 16x16x4, 64 variants, MaxRun on every row | 3 | 3 | 27127 | 0 | 0 | 6.17 | 3.70 | 6.40 | 4.10 | 682 → 409 |
| grid 16x16x4, 64 variants, Connected ground | 3 | 3 | 20336 | 142 | 0 | 7.77 | 5.50 | 8.40 | 6.20 | 1146 → 811 |
| grid 32x32x4, 16 variants | 3 | 3 | 83953 | 0 | 0 | 45.83 | 5.87 | 46.60 | 6.30 | 1638 → 210 |
| grid 32x32x4, 64 variants | 3 | 3 | 72422 | 0 | 0 | 51.33 | 9.30 | 52.00 | 9.50 | 2126 → 385 |
| grid 32x32x4, 256 variants | 3 | 3 | 69891 | 0 | 0 | 84.70 | 40.03 | 85.10 | 40.10 | 3636 → 1718 |
| grid 32x32x4, 64 variants, density 20 | 3 | 3 | 45932349 | 604249 | 6 | 6893.60 | 5190.67 | 18129.30 | 13803.80 | 450 → 339 |
| grid 32x32x4, 64 variants, MaxRun on every row | 3 | 3 | 109222 | 0 | 0 | 58.07 | 17.10 | 58.60 | 17.30 | 1595 → 470 |
| grid 32x32x4, 64 variants, Connected ground | 3 | 3 | 81437 | 409 | 0 | 93.37 | 50.10 | 94.80 | 50.90 | 3439 → 1846 |
| floors flagstones 16x16 | 5 | 5 | | | | 0.96 | 0.84 | 2.60 | 2.60 | |
| floors flagstones 32x32 | 5 | 5 | | | | 3.86 | 1.42 | 4.00 | 1.60 | |
| floors flagstones 64x64 | 5 | 5 | | | | 39.64 | 5.28 | 41.30 | 5.50 | |
| floors flagstones 256x256 | 3 | 0 → 3 | | | | 2376.13 | 159.67 | 2402.00 | 233.30 | |
| floors marble rims 32x32 | 5 | 5 | | | | 0.70 | 0.76 | 0.80 | 0.90 | |
| window 5x5 (r 2, one click), flagstones | 20 | 20 | | | | 0.03 | 0.04 | 0.10 | 0.20 | |
| window 17x17 (r_max 8), flagstones | 10 | 10 | | | | 0.56 | 0.34 | 0.70 | 0.50 | |
| window 25x25 (r 12), flagstones | 10 | 10 | | | | 1.72 | 0.72 | 1.80 | 0.90 | |
| grid 16x16x4, 64 variants, density 20, default budgets | 3 | 3 | 146367 | 1818 | 1 | 14.77 | 14.10 | 20.30 | 19.20 | 303 → 289 |
| grid 16x16x4, 256 variants, Connected, default budgets | 3 | 3 | 19806 | 154 | 0 | 15.47 | 12.93 | 15.70 | 13.00 | 2343 → 1959 |
| grid 32x32x4, 64 variants, density 20, default budgets | 3 | 0 | 300000 | 2601 | 1 | 56.07 | 40.83 | 61.60 | 41.50 | 561 → 408 |
| grid 32x32x4, 256 variants, Connected, default budgets | 3 | 3 | 79197 | 488 | 0 | 128.40 | 85.00 | 131.50 | 86.80 | 4864 → 3220 |

#### What changed

- **[F] Same search, less time.** Steps, backtracks and restarts are identical on all 16 grid specs on both targets, which is what the pick-order test (`the_pick_order_is_pinned`) and the unchanged golden already said: the heap picks the same node as the scan.
- **[F] Windows.** A 32×32×4 window that solves without exhausting its budget now takes **4 to 68 ms natively and 6 to 87 ms in WebAssembly** (worst: 256 variants with `Connected` under the default budgets, 67.8 ms native, 86.8 ms WebAssembly), against 61 to 136 ms and 46 to 132 ms before. The 16×16×4 windows take 1 to 16 ms native and 2 to 21 ms WebAssembly at worst (the density-20 kit), so the 16 ms target holds natively and is met in WebAssembly by every kit but density 20 (20.7 ms max, the same kit as before). Small kits gain most (32×32×4 with 16 variants: 15× native, 8× WebAssembly); 256-variant kits gain 2 to 4×, since their time is propagation, not picking.
- **[F] Step cost no longer grows with n.** On kits that don't backtrack, a step costs about 140 to 250 ns natively on both 1,024 and 4,096 nodes for 16 and 64 variants (before: 640 to 860 ns, then 2,200 to 2,800 ns). The O(n²) of finding 2 is gone.
- **[F] Floors.** Flagstones lay 64×64 in about 5.5 ms (12× faster natively, 7.5× in WebAssembly), and **256×256 in 167 ms mean, 240 ms max natively and 160 ms mean, 233 ms max in WebAssembly**, where it used to give up after 100,000 steps in 2.4 to 2.7 s. The large-floors test (`crates/world/tests/large_floors.rs`, release) lays the same floor through `floors::lay` alone in 80 ms under 2,097,152 budget steps. Marble rims and the 5×5 click window are unchanged (within the clock's resolution); the 25×25 window at r 12 is 2.4 to 2.7× faster.
- **[F] Hard kits.** The density-20 32×32×4 kit under generous budgets still needs 45.9 M steps (4.1 s mean natively, 5.2 s in WebAssembly); under the default budgets it gives up in 35 to 41 ms instead of 56 to 59 ms.

## Findings

1. **[F] Steps to milliseconds.** A step is not a fixed cost: it is 0.2 to 1.9 µs on a 16×16×4 window and 1.6 to 4.9 µs on 32×32×4, on both targets (WebAssembly within about ±30 % of native, sometimes faster: Chrome's compiler against thin-LTO native code). Cheap steps (210 to 560 ns) are backtracking runs, which revise more and decide less. For budgets, read **1 µs a step at 1,000 nodes, 4 µs at 4,000** as the upper calibration.
2. **[F] Where the time goes.** `Solver::pick` (`wfc/solver.rs:454`) scans all nodes and works out each one's entropy at every decision, and a solve makes about one decision a node, so a solve is O(n²): steps per node stay near 17 to 27 but ns/step triples from 1,024 to 4,096 nodes. Plain bitset propagation of the same decisions (the AC-3 table) takes 5 ms where the solver takes 65 ms on 32×32×4 with 64 variants. **[I]** A priority structure for the entropy order (a bucket queue or a heap keyed by `(entropy >> 6, noise, index)`, updated as domains shrink, trailed) is the next speed-up worth a card: it would bring 32×32×4 near 10 to 20 ms. Not done here (it touches the decision order, so the golden hash and the golden cases would be re-pinned). *2026-12-13: done in E-364 as a lazy heap with the same key; it picks the same nodes, so the golden did not move, and 32×32×4 now takes 4 to 23 ms natively (6 to 40 ms in WebAssembly) on kits without constraints or backtracking (section "Re-measured 2026-12-13").*
3. **[F] AC-4 is not needed.** It loses everywhere, by 2.2× on sparse kits and 31× on 256 variants: its per-removal support updates walk every allowed partner one by one, where AC-3 ORs 64 at a time; its counters also take memory (24,000 edges × 256 variants × 2 bytes ≈ 12 MB at 32×32×4). Bitset AC-3 stays.
4. **[F] MaxRun's recheck-all.** A `MaxRun` on every row (32 or 128 constraints) adds 20 to 50 % steps and 15 to 25 % time natively (6.05 against 5.06 ms; 79.6 against 65.1 ms), and 3 to 14 % in WebAssembly (4.87 against 4.73 ms; 56.8 against 49.8 ms). Not worth incremental bookkeeping at these sizes.
5. **[F] Articulation forcing is not needed.** `Connected` on the ground layer raises backtracks from 0 to 142 (16×16×4) and 409 (32×32×4) over three runs, with no contradiction and no budget failure; with 256 variants under the default budgets, 154 and 488. The local re-solve's corridor test (item 4: 8 articulation cells, 50 to 1 against walking) needs about one backtrack per cell. All of that is far inside 1,000 backtracks a run. Revisit only if a kit's walkability is much sparser than half its variants.
6. **[F] Hard kits need the budget.** At density 20 the 32×32×4 grid needed 45.9 M steps, 604,249 backtracks and 6 restarts for three solves (7 s mean, 18 s max). Under `Budgets::DEFAULT` the same solves give up (a `Budget` conflict, nothing proven) after 100,000 steps in 56 ms mean, 62 ms max, on both targets: the editor reports the window unsolved (D2) instead of hanging.
7. **[F] Floors are cheap.** The flagstones lay a 32×32 floor in 4 to 5 ms and a 64×64 in 47 to 66 ms; a click's 5×5 window in 0.04 ms, the 17×17 window at r 8 in 0.5 to 0.6 ms, a 25×25 window at r 12 in 2.2 to 2.5 ms (6.7 ms worst in WebAssembly, the clock's coarse first run).
8. **[F] D3 sizes** (from item 6, `docs/research/wfc-port-and-windows.md` section G): the player build is 20,891,780 bytes raw / 7,442,753 gzip with the solver; leaving the solver and its facades out saves about 205,133 raw / 70,037 gzip (1.0 % / 0.9 %). With this item's benchmark module and command in, the build is 20,925,698 bytes (+33,918). The decision (a Cargo feature or not) is the user's.

## Decisions

- **[I] Targets.** Adopt **16 ms for windows up to 16×16×4** (met by every kit measured but the density-20 one: 20 ms native, 37 ms WebAssembly at worst). Revise **100 ms** to: **32×32×4 is the largest window the tools allow; its solve takes up to about 130 ms (256 variants with `Connected`)**; larger work is time-sliced (`Solver::run(slice)`). After the `pick` speed-up of finding 2, re-measure and restore "100 ms for any window". *2026-12-13: re-measured after E-364; **"100 ms for any window" is restored**: every 32×32×4 kit that solves within its budget takes at most 68 ms natively and 87 ms in WebAssembly, and a hopeless one gives up in at most 42 ms. 32×32×4 stays the largest window the tools allow.*
- **[I] Whole-set lays** *(2026-12-13, E-364)*. `floors::lay` solves under `Budgets::for_cells(cells)` = `DEFAULT` with `steps = max(100_000, 32 × cells)` (`wfc/solver.rs`), identical to `DEFAULT` up to 3,125 cells; flagstones take about 5 steps a cell. A 256×256 floor (2,097,152 steps allowed) lays in about 0.17 s; windows, `GROWTH` and `railings::BUDGETS` keep `DEFAULT`.
- **[I] `Budgets::DEFAULT` = 100,000 steps, 1,000 backtracks a run, 2 restarts** (`wfc/solver.rs`; `Budgets::default()`, `floors::BUDGETS` and `railings::BUDGETS` use it). 100,000 steps is about 3.5 times a 32×32×4 solve without backtracking (24,000 to 36,000 steps a run) and gives up within about 60 ms on the hard kit; at the slowest step measured (4.9 µs) it is at most 0.5 s. 1,000 backtracks covers the hardest 16×16×4 kit measured (about 800 a run; 1 restart under the defaults).
- **[I] `r_max`.** The generic `Growth::default()` keeps r 2, 4, 6, 8 (a 17×17 window by 3 slabs is about a 16×16×4 one). Outdoor floors (`floors::GROWTH`) grow to **r_max 12**: 25×25 cells lay in about 2 ms.

## Not measured

- **[?]** Kits from real modules (F-227's sample kit has 27 variants and no 3D map yet); the random kits stand in for them.
- **[?]** The floors facade's own counts (it returns no `Stats`), and railings (a floor's railing is a few dozen nodes).
- **[?]** Other machines and browsers: one machine, one Chrome.

<!-- checked: working folder of E-359 on 134f1a5 | crates/world/src/wfc/solver.rs, crates/world/src/wfc_bench.rs, crates/world/src/wfc/ac4.rs, crates/world/tests/fixtures/wfc_bench.json, tools/wfcbench.mjs -->
<!-- checked 2026-12-13: E-364 work folder on f028de9 against a git-archive copy of f028de9 | crates/world/src/wfc/solver.rs, crates/world/src/wfc/store.rs, crates/world/src/floors.rs, crates/world/tests/fixtures/wfc_bench.json, crates/world/tests/large_floors.rs, tools/wfcbench.mjs -->
