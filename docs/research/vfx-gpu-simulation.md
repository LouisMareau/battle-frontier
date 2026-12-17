# VFX: the optional GPU simulation path

Date: 2026-12-17. Status: designed, then built (card F-259); **read "As built (F-259)" below first: it replaces G3, G4 and G6, where the build differs from the design, and G2, G5 and G7 where it says so**. The sections above it are kept as the design was written. Card F-259 (item st_c492d1c2). Builds on `docs/research/vfx-niagara-mapping.md` (D6 "CPU at a fixed step", the user's answer that GPU simulation is in the first cut, **As built (F-255)** and **As built (F-256)**).

## Question

The user asked for GPU simulation in the first cut; the director decided it is an optional accelerator, the CPU step staying the reference and the fallback. What exactly runs on the GPU, how does it share the particle data with the renderers, how are spawns and random numbers fed, how is the capability checked, what does the emitter `sim` field accept, and how do we know the result is right?

## Answer in one paragraph

Add an emitter field `sim` (`"cpu"` default, `"gpu"`). A GPU emitter is **cosmetic only**: its lanes use only a whitelist of modules (the stateless-per-particle ones: initial position, velocity, lifetime, size, colour and rotation, gravity, drag, wind, curl noise, scale and colour by age), it raises no events, receives no handler, uses no ground collision and is not read by gameplay. The CPU `Instance` still **owns the schedule**: it runs the system and emitter lanes, decides how many particles spawn each step (rate remainder, bursts, the frame cap and dormancy included) and hands the GPU a small per-step spawn record (count, step number, seed); the GPU only creates and integrates the particles of those emitters. GPU and CPU are **not bit-equal and need not be**: WGSL has no 64-bit integers, so the splitmix64 `Dice` is replaced by a 32-bit hash (PCG-style) keyed on (instance seed, emitter, particle serial), and the acceptance test is parity within a tolerance on a fixture emitter, never the golden hash. The path is used only when `sim == "gpu"` **and** the device can compute (same style of capability gate as grass, blades and the indirect light); otherwise, and on every WebGL 2 build, the emitter runs on the CPU unchanged, with one log line. The particle buffer is a storage buffer that the particle vertex shader reads in place of the CPU-uploaded instance buffer, so the GPU path must wait for the renderers' instance layout (it exists now: 84 bytes) and gets its own vertex-input variant.

## Findings

1. **The CPU runtime is built and independent of the backend.** `world::vfx_sim`: fixed step 1/60 s (`STEPS_A_SECOND`, `STEP_SECONDS`), at most 4 steps a frame, structure-of-arrays pools (`Particles`: position, velocity, colour, size, rotation, spin, age in steps, lifetime, a per-particle `Dice`, `killed`, base size and colour, `collided`, `on_death`, `on_collision`), `Instance::step`, `Instance::hash` as the state hash, `Effects` handing out the frame cap. <!-- checked: 0d7e7c4+work | crates/world/src/vfx_sim.rs -->
2. **Its randomness is splitmix64 and is baked into the golden.** Every draw comes from a `Dice` (splitmix64), one stream per emitter and one per particle; lattice hashes for curl noise are splitmix64 too (`lattice`, `curl`); `nested_seed` uses it; a test bans libm spellings; the golden and fuzz harness pin the state hash. WGSL has no `u64`, so a GPU port cannot reproduce these streams without emulating 64-bit multiplies (possible with `vec2<u32>` carries but slow, fragile across drivers and pointless since the golden stays on the CPU). <!-- checked: 0d7e7c4+work | crates/world/src/vfx_sim.rs, crates/world/tests/vfx_golden.rs -->
3. **The design already ruled GPU out of the reference role.** D6: two implementations of one random stream and integration order do not stay bit-equal across drivers, so review diffs, golden tests and the editor's scrubbing would disagree between machines. That is why the GPU path is opt-in per emitter and never the default or the golden source. <!-- checked: 3186cd7+work | docs/research/vfx-niagara-mapping.md -->
4. **What the renderers read today.** `render::scene::ParticleInstance` (`pos [f32;3]`, `size [f32;2]`, `rotation f32`, `velocity [f32;3]`, `color [f32;4]`, `uv [f32;4]`; `repr(C)`, Pod) plus a 16-byte per-batch part, 84 bytes in the instance buffer (`ParticleGpu`); `Frame.particles: Vec<ParticleBatch>`; one buffer `particle_buffer` filled each frame and one draw per batch; `crates/render` does not depend on `crates/world`, so the bridge in `crates/game/src/vfx_draw.rs` converts the runtime's `EmitterView` into batches. <!-- checked: 3186cd7+work | crates/render/src/scene.rs, crates/game/src/vfx_draw.rs -->
5. **The render crate's compute pattern and gate.** Grass, blades and the indirect light each have a `can_compute(device)` check on limits (`max_compute_workgroups_per_dimension > 0`, `max_compute_workgroup_size_x >= 64`, `max_storage_buffers_per_shader_stage >= 3`; the light needs storage textures), build a private `Compute` struct of `ComputePipeline`s with `device.create_compute_pipeline`, hold `compute: Option<Compute>`, and have a `disable`-style method that drops it to fall back to the CPU path ("Culled on the CPU from now on"). `gi.rs` has a test that parses the WGSL with naga and lists the compute entry points. <!-- checked: 3186cd7+work | crates/render/src/blades.rs, crates/render/src/grass.rs, crates/render/src/gi.rs -->
6. **WebGL 2 has no compute and no vertex storage reads**, which the code states in `blades.rs` and `gi.rs` headers. The GPU emitters therefore need both compute and storage-buffer reads in the particle vertex stage; the capability probe must test the latter too (`max_storage_buffers_per_shader_stage` for the vertex stage, which the draw of blades already relies on). <!-- checked: 3186cd7+work | crates/render/src/blades.rs, crates/render/src/gi.rs -->
7. **The modules in the catalogue** are 19 (design D2); the spawning, event and ground ones depend on CPU state that the GPU cannot see: `emit_on_death` and `emit_on_collision` raise events the runtime must read back; `kill_below_ground` and `ground_bounce` read a `Ground` trait object (heightfield) the GPU does not hold; `attractor` and `Engine.*` attributes are per-instance inputs the CPU can pass as uniforms. <!-- checked: 0d7e7c4+work | crates/world/src/vfx_sim.rs, crates/content/src/vfx.rs -->

## Decisions

### G1. The `sim` field

`sim` on the emitter (`VfxEmitter`), values `"cpu"` (default, field skipped when `"cpu"` so old files serialise identically) and `"gpu"`. Any other value is refused by the check. It is a **request**, not a promise: the runtime picks the backend (G5). A reusable emitter's `sim` is inherited with `extends` like the other fields, a written value replacing the inherited one.

### G2. What may run on the GPU (the whitelist)

An emitter with `sim: "gpu"` passes the check only if all hold:

- its `particle_spawn` and `particle_update` lanes use only: `initial_position`, `initial_velocity`, `initial_lifetime`, `initial_size`, `initial_color`, `initial_rotation`, `gravity`, `drag`, `wind`, `curl_noise`, `scale_by_age`, `colour_by_age`;
- it has no `emit_on_death`, no `emit_on_collision`, no `kill_below_ground`, no `ground_bounce` and no `attractor` in v1 (the last needs a position the CPU may move; allowed later as a uniform);
- no `on` handler targets it (a driven emitter needs CPU events) and no other emitter's handler lists it as `from`;
- its bound values are constants, `user`, `range` or `curve` of normalised age (a `curve` becomes a small table); an `attr` binding only of `Engine.*` or `System.*` values the CPU can pass in the per-step uniform; no `Particle.*` reads of attributes outside the GPU struct;
- its renderers are `sprite`, `mesh` (not `light`: a light renderer needs the CPU to know positions each frame; `ribbon` is out of the first cut anyway).

The check message names the offending module, e.g. `emitters[1] (sim gpu): module emit_on_death needs the CPU`. Everything else stays CPU. The `Instance::hash` and golden cover only the CPU emitters of a system; a GPU emitter is not part of the state hash.

### G3. Who owns what

- **CPU, unchanged:** the instance clock, the system and emitter lanes, `spawn_rate` and `spawn_burst` (so the rate remainder, bursts, `max_particles`, the frame cap handed out by `Effects`, dormancy beyond `max_distance` and the scalability spawn scale all behave as for a CPU emitter), the anchor and the user parameters.
- **GPU:** only the pool of a GPU emitter: creating each particle (`particle_spawn` lane) and integrating it each step (`particle_update` lane), dying when its age reaches its lifetime.
- **Each step the CPU writes one small record per GPU emitter** into a uniform/storage array: `{ emitter slot, step number, spawn count this step, serial of the first new particle, emitter seed, anchor matrix (the anchor's position and facing), Engine values used (wind, night), inputs resolved from `user` }`. Over the frame's 1 to 4 steps the GPU pass dispatches once per step in order.
- When the frame cap grants fewer spawns the CPU just passes the smaller count: a GPU emitter can never exceed the budget the CPU hands out. Dormancy puts the emitter back at step 0: the CPU sends a `reset` flag and the GPU clears its live count.

### G4. Particle buffer layout shared with the renderers

One storage buffer per GPU emitter (a ring pool of `max_particles`, at most 512 by the runtime's own clamp), structure of arrays or one struct, whichever the shader likes; the draw reads a **draw-ready array of the renderer's 68-byte `ParticleInstance`** that the update kernel writes (position, size, rotation, velocity, colour, uv), so the vertex shader differs from the CPU path only in where the instance comes from (`var<storage, read> instances` indexed by `instance_index`, instead of a vertex buffer). The simulation state the renderer does not need (age, lifetime, spin, base colour and size, seed words) sits in a second buffer private to the compute pass. Dead slots are written with size 0 (a zero-size quad draws nothing) so the draw count is simply the pool's slot count and there is no read-back; this costs some vertex work for dead slots and is fine at 512 slots. The 16-byte per-batch part (facing, glow, flags, soft range) stays per draw, as today, so batches and blend modes do not change. The flipbook uv rect is computed in the update kernel from the age (`flipbook_frame` formula, 32-bit only). Needs: the render crate's `ParticleBatch` gets a variant naming a GPU emitter slot instead of a CPU instance list. Depends on the renderers card (F-256, done) for the layout and on the runtime card (F-255, done) for the lane semantics; nothing left to wait on except the **content field** and the **capability probe**, which are the next items.

### G5. The capability check and the fallback

`render::particles_gpu::can_compute(device)` in the same style as `Gi::can_compute` and `Blades::can_compute`: compute workgroups available, `max_compute_workgroup_size_x >= 64`, storage buffers visible to compute (at least 3) **and** to the vertex stage (at least 1; WebGL 2 reports none). The scene holds `particles_gpu: Option<GpuParticles>`; a method drops it to CPU on a failure (same shape as blades' "culled on the CPU from now on"). A single resolver function, `backend(sim: Sim, can_compute: bool) -> Backend`, is the only place the choice is made, so it is unit-testable without a device: `(Cpu, _) -> Cpu`, `(Gpu, true) -> Gpu`, `(Gpu, false) -> Cpu` plus a one-time `log` line "vfx: emitter X wants the GPU, no compute here: simulating on the CPU". The game asks the renderer once at start-up; on the CPU fallback the emitter's data is exactly what it would be with `sim: "cpu"`, so **the golden tests (always CPU, the capability forced off in tests) are unaffected**, and a user switching the device mid-session (device lost) recreates the pool by replaying from step 0 of the instance, not by migrating state.

Note the web build: whether the browser build ever gets WebGPU first is not decided in the files read (existing uncertainty in the mapping note); the resolver makes the answer irrelevant.

### G6. Randomness and spawn feeding

- **Generator:** a 32-bit counter-based hash (PCG output of `seed ^ emitter ^ serial`, then further words by incrementing a draw index), identical in Rust (a mirror used by the parity test and the CPU reference of the GPU algorithm) and WGSL, so each draw depends on (instance seed, emitter index, particle serial, draw number) and not on thread order. No atomics drive randomness; the only atomic is the spawn counter if the kernel finds free slots itself; simplest is **the CPU assigns the slot range** (the pool is a ring: new particles take the next `count` slots from `first serial % cap`), so no atomics and no read-back.
- **Seed:** the emitter seed handed over is the CPU emitter's own stream seed (`Dice::run` of the system's seed and the emitter's index), truncated to 32 bits twice into two words. So a clip plays the same GPU particles every time on one device and driver; across devices they match to the tolerance below, not bit for bit, because of f32 fused-multiply-add differences.
- **No libm:** the CPU runtime bans libm spellings so that native and WebAssembly agree. The GPU shader uses WGSL `sin`, `cos`, `pow` etc. only where unavoidable (direction table for cones: use the same 256-entry direction table the CPU uses, uploaded as a constant array, so the cone shapes and curl noise need no trig); `exp`/`pow` only for `drag` written as a per-step factor computed by the CPU and passed in (as the CPU does, to confirm in the code).

### G7. Acceptance criteria

1. **Parity:** one fixture cosmetic emitter (a burst of 64, `initial_position` sphere, `initial_velocity` cone, `gravity`, `drag`, `scale_by_age`) run for 90 steps. The CPU reference of the GPU algorithm (the Rust mirror of the PCG draws) and the GPU, same seed, same spawn records: **counts equal at every step; each particle's position within 1e-3 cells and colour within 1e-3 of the mirror**, for particles matched by serial. The mirror, not the existing CPU `Dice` path, is the comparison target because the random streams differ by design (G6); in addition a statistics check that the GPU's and the CPU runtime's output agree in distribution (mean position, spread, lifetime mean) within 5% over 4096 particles, to catch a shape wrongly mapped.
2. **Fallback:** with compute forced off (a test device with WebGL 2 limits, as scene tests already use `webgl_limits()`) a `sim: "gpu"` emitter produces particles identical (state hash) to the same emitter with `sim: "cpu"`, and the log line appears once.
3. **Golden untouched:** `vfx_golden.rs`, `vfx_fuzz.rs`, `vfx_bench.rs` pass unchanged; none of the fixtures uses `sim: "gpu"`.
4. **Check:** the content check rejects `sim: "gpu"` on an emitter with a CPU-only module, an event, a handler or a light renderer, with the message in G2, and rejects a `sim` value other than the two.
5. **Budget:** a GPU emitter counts against the same frame cap and `max_particles` as a CPU one; a test with the cap at 16 shows the GPU emitter never has more than 16 live slots drawn.
6. **Looks:** a screenshot of the fixture on desktop shows the same picture as the CPU (visual tolerance, same glow, same blend) via the existing `tools/vfxlight.mjs` approach; checked by eye or a pixel tolerance.

## As built (F-259)

What the code does at commit `1a4dc4b` plus the work of this card. The user-facing description is in `docs/vfx.md` (**The optional GPU simulation**); this section records how it differs from the design above and why. <!-- checked: 1a4dc4b+work | crates/content/src/vfx.rs, crates/render/src/particles_gpu.rs, crates/render/src/particles_gpu.wgsl, crates/world/src/vfx_sim.rs, crates/game/src/vfx_draw.rs -->

**Built as designed.**
- **G1, the `sim` field:** `"cpu"` (default, written back as written) or `"gpu"`, inherited through `extends`; the check refuses other words.
- **G5, the probe and the resolver:** `particles_gpu::can_compute(device)` (compute workgroups, workgroup x of at least 64, at least 3 storage buffers a stage; wgpu 30 has one storage limit for every stage, so it also covers the vertex-stage read the design asked for), the pure `backend(sim, can_compute)` and `Resolver` with the one-time log line `vfx: emitter <id> wants the GPU, no compute here: simulating on the CPU`. `Resolver::new(false)` keeps tests on the CPU.
- **The CPU step untouched:** the golden, fuzz and bench tests pass as they were, and none uses `"gpu"`.
- **Acceptance 2 (fallback)** and **3 (golden untouched)** hold; **4 (check)** holds with other words than G2's example: `{path}: {why}: sim "gpu" is for cosmetic emitters` (the full list is in `docs/research/vfx-content-model.md`, Finding 17).

**Built differently, and why.**
1. **G2, the whitelist, is two lists in the content crate.** `VFX_GPU_MODULES` (`spawn_rate`, `spawn_burst`, the six `initial_*`, `gravity`, `drag`, `curl_noise`, `wind`, `scale_by_age`, `colour_by_age`) and `VFX_GPU_RENDERERS` (`sprite`, `mesh`); `VfxEmitter::cpu_parts()` lists what keeps an emitter on the CPU. The check does not look at bindings. The game adds its own stricter test, `vfx_draw::gpu_ready`, for what the compute pass can read (below).
2. **G3 and G6, the CPU spawns every particle; the GPU has no random draws.** The design had the GPU create particles with a 32-bit PCG hash. As built, `world::vfx_sim::Instance::set_gpu(e, on)` makes the CPU run each new particle's spawn lane with its own dice, as for any emitter, and hand the result to a pool slot as a `GpuSpawn` (position, speed, colour, size, rotation, spin, lifetime, slot, and the age it dies at, found by the CPU's own end-of-step test). The CPU keeps one count per particle (slot, age, death age), so the caps, the frame budget, `Emitter.Alive` and `done()` behave as on the CPU and a GPU particle starts bit-identical to the CPU's. There is **no PCG and no `u64` problem**, because the GPU draws no random numbers. The one hash it needs, the curl noise's splitmix64, is ported to pairs of 32-bit words. Each emitter keeps its last `GPU_STEPS_KEPT` (16) steps, tagged by clock, and a generation that goes up on `restart`; a renderer that falls behind by more, or sees a new generation, empties its pool. `Effects::set_gpu(id, emitters)` applies to instances played or nested from then on.
3. **G7.1, parity is checked against the CPU runtime itself.** With no second random stream there is no Rust mirror of the PCG draws and no distribution test; the compute pass is compared with the CPU's arithmetic directly (the tolerance is 1e-4 in the tests; Bram Forge's parity run found about a millionth over 180 steps and no gap). The 1e-3 of G7.1 is not needed.
4. **G4, no vertex-stage storage reads.** The design read the instance array in the vertex shader by `instance_index`. As built, each pool's instance buffer is `STORAGE | VERTEX` and the existing particle draws bind it as they bind the CPU's buffer, so the draw path is the CPU's; the instance is the renderers' 84 bytes (the 68 of `ParticleInstance` plus the 16 of the batch), one copy for each of the emitter's renderers. A slot with nothing alive has size 0, which draws nothing. The pool is the emitter's `max_particles` slots, assigned by the CPU, so there are no atomics and no read-back. GPU particles draw in slot order: blended ones are not depth-sorted.
5. **The spawn kernel copies, it does not draw.** `spawn_particles` writes the CPU's `GpuSpawn` records into slots; `update_particles` runs the update lane (`gravity`, `drag`, `curl_noise`, `wind`, `scale_by_age`, `colour_by_age`) by the CPU's formulas, the step's end and the instance write. The drag formula, the design's open question, is the CPU's own: the velocity over 1 plus `amount` times the step, so no `pow` or `exp`.
6. **Where it is called.** The steps are dispatched in `SceneRenderer::prepare`, before any pass, from `Frame.gpu_particles` (`GpuEmitter`); a pool runs only the steps newer than its last, so drawing a frame twice never steps it twice, and is let go when no frame names it. `ParticleSim` exists only where `can_compute` says yes (`particles_on_gpu()`). In the game, `vfx_draw::place_on_gpu` runs when the battle stage or the map editor makes its effects: the `Resolver` decides first, then `gpu_ready` checks the emitter and keeps it on the CPU, with one log line, when it has anything in `cpu_parts`, a range drawn each step, an attribute binding, more than 32 modules (`GPU_OPS`), 32 curves (`GPU_CURVES`) or 8 drawn renderers (`GPU_DRAWS`). The `vfxgpu` page hook counts the emitters on the GPU.
7. **G5, the device-lost recovery** (replay from step 0) was not built; a pool that the renderer drops starts again from the next generation.

**Acceptance, as it stands.**
- 1 (parity): met, within 1e-4 in the render and game tests and about 1e-6 in Bram Forge's 180-step run.
- 2 (fallback): met, a `sim: "gpu"` emitter on WebGL 2 limits plays as the CPU one; `tools/vfxgpucheck.mjs --webgl` checks it in a browser.
- 3 (golden untouched): met.
- 4 (check): met.
- 5 (budget): a GPU emitter counts against the same frame cap and `max_particles`, since the CPU gives the spawns; the cap-at-16 test of G7.5 is **not** written (the tester's list: the frame cap with a GPU emitter, and wind through `set_engine`).
- 6 (looks): the browser check compares the frame change of a GPU fountain and a CPU one; a screenshot comparison to a pixel tolerance was not built.

**Known limits.** A GPU particle that goes non-finite is not killed early (the CPU's count frees it at its lifetime). Blended GPU particles are not sorted. A renderer more than 16 steps behind restarts its pool, a visible pop. The wind reaches a GPU emitter only through `Engine::wind`, which no producer sets yet. Not run: the speed measurement (`tools/perf.mjs` at 4096 and 16384 particles, recommendation 5), so no speed gain is claimed.

## Dependencies on the other cards

- **Particle runtime (F-255, built):** the lane semantics, `Effects` cap, dormancy, the `Instance` API the CPU side keeps using. A small hook is needed: `Instance` must skip creating and stepping the pool of a GPU emitter when the GPU is in use, but still do its lanes and report its spawn count per step; with the fallback it behaves as today. The runtime's `Particles`/`EmitterView` stay unchanged for CPU emitters.
- **Renderers (F-256, built):** `ParticleInstance`, `ParticleBatch`, the instanced draw. They get a GPU-source batch variant; nothing in the CPU path changes.
- **The `sim` field (next item, F-259 content):** can start at once, no dependency on the rest.
- **The probe and resolver (item 3):** can start at once.
- **The compute pass (item 4):** waits for both.

## Uncertainties

- **Whether the web build gets a WebGPU device with vertex-stage storage reads on common browsers** is not decided in the files read; confirm with a page check on Chrome and Edge (`tools/gicheck.mjs` style) once the probe exists. The resolver makes the answer harmless.
- **GPU speed gain is unmeasured.** The CPU's budget is small (design: a few thousand particles); the GPU wins above about that. Measure with `tools/perf.mjs` on the fixture at 4096 and 16384 particles before promising a speed-up; if the gain is nil the field stays useful only as an experiment. Cost: the extra shader and the second code path to keep in step with the CPU formulas.
- **The 32-bit PCG replacing splitmix64** means a GPU emitter looks a little different from its CPU twin (different random scatter, same distribution). This is accepted (G6) but the user should know when an author flips `sim`.
- **The CPU `drag` formula and whether it uses `pow`/`exp`** was not read line by line here; the follow-up engineer must confirm it so the GPU kernel mirrors it exactly.
- **`light` renderers on GPU emitters** are excluded in v1 because particle lights are CPU-chosen (reserved budget); a later option is a CPU read-back of a few particles, not designed here.
- Device lost and mid-session switching: designed as "replay from step 0", not tried.

## Recommendations

1. (Item st_fb8a0947) Add `sim` to `VfxEmitter` (default `"cpu"`, skipped when default; inherited by `extends`) and the G2 check with its messages, tests for default, round trip and each refusal.
2. (Item st_9992f0e5) `render` capability probe for compute plus vertex-stage storage reads, and the `backend(sim, can_compute)` resolver with the one-time log; unit tests for the three cases.
3. (Item st_ef8c7290) The WGSL kernels (`spawn_particles`, `update_particles`), the Rust mirror of the PCG draws in a test-only module, the SoA state buffer and the draw-ready instance buffer, the batch variant reading it by `instance_index`; CPU stays the reference; the CPU hook to skip pools of GPU emitters and hand the spawn record.
4. (Item st_61d15514) Parity test per G7.1 and G7.2, the statistics check, and the screenshot comparison.
5. Before building item 4, measure the CPU cost of the bench scenario at 4096 and 16384 particles with `tools/perf.mjs` and record it here; if the CPU is far inside budget, tell the director the GPU path is a measured nice-to-have.
6. (Item st_d4f9282d) Document `sim` in `docs/vfx.md` and a short note in `docs/engine.md`.

## Changes

- 2026-12-17: first version.
- 2026-12-17: added **As built (F-259)** after the field, the probe and resolver, the compute pass and the parity tests landed; it replaces G3, G4 and G6 where they differ (the CPU spawns every particle, no PCG, the pool's buffer is also a vertex buffer) and answers the drag question.
