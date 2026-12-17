# House art style for model requests

Date: 2026-12-17 (first version). Author: Marlowe Finch. Card: Locked house art style for model requests (item st_43970aa9).

## Question

Every model request (props, buildings, environment, floors, creatures, characters), its modelling, its textures and any design it produces must come out in one art style: cel-shaded fantasy, semi-realistic for creatures, environment and lighting, toward Wuthering Waves and Genshin Impact, whatever pictures the user gives. We need (1) the written style, concrete enough for an agent to follow and a judge to check, (2) the list of every place in `tools/blender` and the editor where the style can be missed, switched off or overridden, (3) a guide text the pipeline can embed, and (4) acceptance criteria for the implementation slices.

## Answer in one paragraph

The style is a small set of rules an agent can follow: readable big shapes, a limited painted palette with hue-shifted shade (never black, never photographic noise), textures made only of flat regions and soft painted gradients, rough matte materials, two to three light bands and a dark violet-grey ink line (which the engine draws, not the model), and semi-realistic anatomy and nature simplified to clean forms. A reference picture contributes shape, parts, proportions and which colour goes where, and nothing else. The pipeline today is only half locked: every kit finish already forces `toon: true` and the request window has no toon toggle, but (a) the prompt says nothing about palette, textures, materials or how to translate a photo, (b) the breakdown and the `look` stage measure colours off the pictures and the `accurate` styles tell agents to paint textures "from the picture", which lets photographic look through, (c) the anime reference games are named only for characters, (d) the director's criteria (`DIRECTOR_CRITERIA`) judge accuracy to the artwork only and never the style, (e) the only switch left is the asset browser's `toon` tag on a finished prop or creature, and (f) `requests.md` still documents a `--no-toon` flag that does not exist in the code. One more fact shapes the judging: the preview renders are lit evenly in Workbench, on purpose, so a judge cannot see cel bands or ink lines in them; style must be judged on palette, textures, materials and shapes, or a toon preview must be added.

## Findings

### The code today

1. The request's `style` field is mesh detail only: `STYLES = ("smooth", "low_poly", "accurate", "agentic")` in `model_requests.py:200`, and the prompt lines for them (`STYLES`, `FLOOR_STYLES` in `run_claude.py:953-985`) speak of triangles, shapes and closeness to the pictures, never of look. Source: `tools/blender/model_requests.py`, `tools/blender/run_claude.py`. <!-- checked: afa5613 | tools/blender/model_requests.py, tools/blender/run_claude.py -->
2. Toon is already forced for everything a request makes. `kit.finish`, `kit.finish_variant` and `finish_floor_set` put `"toon": True` in the prop's facts (`request_kit.py:1866, 1973, 1999`), `make_character.py:160` does the same, and `settings_lines` appends the `TOON` text to every prompt (`run_claude.py:1067`). The request window has no toon field any more: the Rust test says "toon isn't a setting any more" (`crates/game/src/mapedit/requests.rs:4926-4928`) and `requests.md:87-88` says an old `toon` is read, not written. `FIELDS["toon"] = True` is kept only so old records load (`model_requests.py:120-121`), and `test_run_claude.py:856-860` pins that. <!-- checked: afa5613 | tools/blender/request_kit.py, tools/blender/make_character.py, crates/game/src/mapedit/requests.rs -->
3. There is **no** `--no-toon` flag in any code. It survives only in the usage line of `requests.md:160`. The card's wording ("`--no-toon`, the window's tag") is therefore partly stale; the real remaining switch is in the **asset browser**: a `toon` selectable label on every prop row (`crates/game/src/mapedit/assets.rs:1157-1162`), on every creature row (`assets.rs:1265-1268`) and in the prop inspector (`assets.rs:1484-1487`). Anyone can click it off after the request has finished, and `requests.md:1104-1105` documents this ("the asset browser's toon tag switches it off when it's wanted otherwise"). The prompt text `TOON` also still carries the comment "the game's look, or not (the prop's toon tag)" (`run_claude.py:1003`). <!-- checked: afa5613 | crates/game/src/mapedit/assets.rs, tools/blender/run_claude.py, tools/blender/requests.md -->
4. The prompt text for the toon look is a single weak paragraph: "clear shapes and flat colour regions read best, fine surface detail the light's steps would band left out" (`run_claude.py:1004-1006`), and `requests.md` "The toon look" (line 1099) is five lines. Nothing says anything about palette, value, texture painting, materials, outline or proportions.
5. `STYLE_GAMES = "Granblue Fantasy: Relink, Wuthering Waves, Genshin Impact, Zenless Zone Zero and DragonSword: Awakening"` (`run_claude.py:449`) is used only in the breakdown's research plan and the researchers' `REFERENCES` and `METHODS` charges, and each time for "a character" (`run_claude.py:490, 554, 572`). Environment, props, floors and creatures never get a style reference. Note that three of the five named games are not "semi-realistic" in the card's sense (Relink and DragonSword are closer to full anime); the card names only Wuthering Waves and Genshin Impact, so the list should shrink to those two for the style, with the others allowed as anatomy references for characters only.
6. The breakdown asks for "the style the pictures are drawn in (anime, cartoon, painterly, realistic) and what that asks of the model" (`run_claude.py:480-481`): the opposite of the card, since a realistic picture is asked to give a realistic model.
7. The `LINES` text already tells agents to separate "the design" from "the drawing" and drop light, shade, shine, outlines, ink lines, cel bands and brush texture (`run_claude.py:147-159`); it also says a part's colour is "its lit tone, neither its shine nor its shade". This is the right instinct and covers lighting, but it is written for a drawing's artefacts, not for a photo's (noise, grain, JPEG colour, depth of field, specular highlights from real gloss, wear and dirt), and it says nothing about replacing the picture's colour with the house palette.
8. Places that tell agents to follow the picture's look: the `look` stage ("each colour region measured off the pictures ... its lit tone", `DIRECTOR_CRITERIA["look"]`, `run_claude.py:629-631`); `STYLES["accurate"]` and `FLOOR_STYLES["accurate"]` ("the colours measured off them", "an image texture painted from the picture for what's too fine to model", `run_claude.py:981-985`); `requests.md:944-946` ("a texture painted from the pictures"); the `colours` command used by the prompts to read off exact colours. With a photo this yields a photographic palette and a photographic texture. Source: `tools/blender/run_claude.py`, `tools/blender/requests.md`. <!-- checked: afa5613 | tools/blender/run_claude.py, tools/blender/requests.md -->
9. The materials the kit offers are Principled BSDF with `rough`, `metal`, `glow`, `specular` (`request_kit.py:588-607`, default rough 0.65, specular 0.5; `GLOSSY = rough 0.06, specular 0.9`). The engine draws triangles, base colours and base-colour textures only (`requests.md:945`), so PBR values never reach the game; they affect only the Blender previews. Therefore the style must be carried by base colours and base-colour textures, and `metal`/`GLOSSY` should read only as preview hints.
10. Judging: `DIRECTOR_CRITERIA` has one entry per stage (`study` to `assemble`, `run_claude.py:615-646`); each judges accuracy "against the artwork (the user's pictures and notes: the design, never the drawing's light)" (`run_claude.py:647-649`). No criterion mentions style, palette, texture, outline or cel bands, so an off-style model scores 100 if it matches the pictures. Only a made-in-stages (`agentic`) request is judged at all; the other styles have no director. The `look` and `body`/`dress`/`assemble` stages are the right places to judge style. <!-- checked: afa5613 | tools/blender/run_claude.py -->
11. Every run's prompt is built by `prompt()` (`run_claude.py:1125`) and all templates start from `HEAD` (`run_claude.py:102`), which contains `{settings}` = `settings_lines()`. Cloud runs go through `cloud_text(prompt(...))` (`run_claude.py:1739`) and the research stage builds one prompt per role (`run_claude.py:1636`). So one injection point, `settings_lines` or `HEAD`, reaches every template: PROMPT, LINES_RUN, GO_ON_RUN, AGAIN_RUN, AGAIN_FLOOR_RUN, VARIANTS_RUN, SPLIT_RUN, OUTLINED_RUN, FLOOR_RUN, STUDY_RUN, STUDY_LINES_RUN, STUDY_GO_ON_RUN, BREAKDOWN_RUN, RESEARCHER_RUN, RESEARCH_CLOUD_RUN, REVIEW_RUN, LOOK_RUN, DETAIL_RUN, MERGE_RUN, BODY_RUN, DRESS_RUN, ASSEMBLE_RUN, DIRECTOR_RUN and RETROSPECT_RUN. The `retrospect` and `direct` templates also use it. The existing test already checks `Toon: it's drawn` is in a prompt (`test_run_claude.py:785, 856`), a pattern to extend.
12. The in-game look the style must match is set by the world settings' `Toon` (`crates/content/src/model.rs:1093-1212`): defaults 2 light bands, softness 0.12, shade tinted to `#5c4d8a` at 0.35, rim 0.35, glint 0.3, ink on, ink colour `#2b2633`, ink width 2.5 px at 0.9 opacity, a fold sharper than 50 degrees inked, `color_steps` 0 (smooth) with softness 0.15. The ink lines and the bands are drawn by the renderer from depth, normals and the `toon` vertex flag, not by the model. So a model must supply **clean silhouettes, clear creases and flat colour regions**, and must not bake outlines, bands or shade into its textures (the engine adds them; baked ones would double up). <!-- checked: afa5613 | crates/content/src/model.rs -->
13. The Blender previews are lit evenly on purpose (`run_claude.py` `MODEL` text, "the previews are lit evenly, on purpose") so neither the director nor the user sees bands or ink in `preview_*.png` and `compare.png`. Nothing in `tools/blender` mentions a toon preview; `grep toon tools/blender/run_request.py` finds nothing.
14. The editor's request window pins the same words: `crates/game/src/mapedit/requests/kinds.rs:761` says "Every model is drawn with the toon look." and `requests.md:87` repeats it. The `request_kinds.json` catalogue holds the per-kind user instructions (character, creature, prop, environment with grass, flower, rock, tree, floor); some of them already lean on anime ("anime-like thickness" for eyelashes, brush-stroke hair texture) but none states a style.

### The named games (what is known, and how well)

15. Genshin Impact: no first-party rendering talk was found. What community breakdowns agree on (search summaries, not pages read): a shadow **ramp per material** (a hard-ish but not extreme light-to-shade transition), a second offset shade, a thin dark outline sometimes tinted toward the material colour, a face shadow that is gradient-mapped (first made by Genshin, then copied), anisotropic hair, custom tone mapping, dithering. Sources: https://github.com/Melioli/HoyoToon/wiki/Using-the-Genshin-Shader, https://tianc377.github.io/posts/StylizedCharacterRendering, https://godotshaders.com/?p=2477 (search results; fan reverse engineering, exact numbers are approximations). Not confirmed: any official numbers.
16. Wuthering Waves: "semi-realistic anime", between Genshin's cel shading and grittier looks. In the Kuro Games interview (Epic's store news, search summary) the team stresses **gradients** when reproducing the style in real time and colour grading for a strong filter effect, "setting us apart from the typical flat animation style". A column (Automaton) reports a custom toon/cel implementation that keeps characters looking right under realistic lighting (secondhand, from a commentator). Sources: https://www.unrealengine.com/developer-interviews/exploring-the-post-apocalyptic-charm-of-asg-open-worlds-in-wuthering-waves, https://store.epicgames.com/news/wuthering-waves-interview-kuro-games-launch-struggles-future-plans, https://automaton-media.com/en/column/even-from-a-developers-perspective-wuthering-waves-use-of-unreal-engine-is-borderline-perverse-a-ue4-game-decked-out-in-custom-technology/. Not confirmed: the engine version, any shading parameters, the interview's full text. These pages were only seen as search summaries.
17. What this means for the guide (inference, marked): the two games agree on **flat-to-gradient painted colour, a small number of light steps, thin dark ink, hue-shifted shade and stylised but believable anatomy and nature**. Wuthering Waves adds more gradient and grade; Genshin more flat. The house position (inference) is closer to Wuthering Waves in the gradient (soft painted gradients allowed inside a region, never a hard photographic noise) and to Genshin in the line and the band count (two, at most three). This is a design choice for the user to confirm, not something either game states.

### The risks that a reference picture brings

18. A photo or realistic picture leaks style in these ways: measured colours (grey-brown, desaturated, noisy), a texture painted from it (grain, scratches, fine pattern, baked light and shadow), real material cues (glossy highlights read as `GLOSSY`, wear, dirt), proportions (true anatomy, no simplification), small detail count (every hair, every stone), and the breakdown's own "style the pictures are drawn in" which tells the later stages to follow it. A pixel-art or painterly picture leaks differently: a pixel grid, dither, brush texture and outlines baked into the colours.
19. No existing check would catch any of it: no test or criterion refers to style (`grep -ri "palette\|cel band\|photo" tools/blender/*.py` finds only the `LINES` text about artist's ways).

## The house style (the guide)

Every rule is written to be followed by an agent and checked by a judge. Numbers are starting points (marked *set*), to be tuned by looking at the first models; they are inferences from the games' look and the engine's toon defaults, not facts about the games.

### Principle

The picture gives the **subject, the shape, the parts, the proportions of what is drawn and where each colour goes**. The house style gives the **look**: how light, colour, surface and line are made. Where the two disagree, the house style wins, and the reply says what was changed.

### Shapes and proportions

- Silhouette first: the model must read from the overworld camera (a top-down three-quarter view, a character about 1.5 cells, a prop a few cells) and in the battle camera; large simple masses, a few big secondary shapes, tertiary detail only where it reads at that distance. A detail smaller than about a twentieth of the model's height is left out or painted, not modelled (*set*).
- Cleaned forms: straight edges are straight, curves are smooth arcs, symmetry is kept where the design is symmetric. Slightly exaggerated key features (eyes, hands, horns, a building's roof) for readability.
- **Creatures** are semi-realistic: true animal or plant anatomy (where the limbs attach, how the joints bend, fur or scale layout) but simplified into clean volumes and slightly stylised proportions (larger head and eyes, clear patterns). Never hyper-detailed muscle, pores or individual hairs.
- **Characters**: the proportions are the design's own (the pictures and notes decide the head count; the game's hero is a 2.5-heads chibi by the user's decision, see the vault note Player character design), drawn with the games' anime-leaning construction: simple faces with large eyes in sockets, hair as a few big strand-clumps with a clear shape, clothing as separate clean panels with a visible fold or two. Never photographic face detail.
- **Props and buildings**: chunky, slightly bevelled, one clear material per part, trim and base distinct from the main mass, roofs and doors exaggerated a little. Wear is told by a darker colour region and a chipped edge, not by a noise texture.
- **Environment**: rocks as a few big faceted-then-smoothed masses with 2 to 4 clear planes, trees as a trunk silhouette and clustered foliage masses (never a leaf-by-leaf photo), flowers and grass as simple, saturated shapes. Semi-realistic means the species is recognisable, not that it is botanically accurate.
- **Floors**: tileable, calm and readable from above; a pattern told by a few big regions or a clear joint line, never a photographic texture; the same palette family as the world's terrains so tiles mix with them.

### Palette and value

- A model uses a **limited palette**: at most about five main colour regions plus one accent (*set*), each a flat base colour. A region's base colour is the picture's colour *moved into the house palette*: more saturated than a photo's, never muddy grey; clean hue, 0.45 to 0.85 saturation for natural subjects, up to 1.0 for accents and magic (*set*).
- **Value structure**: three values read: light, mid, shade. Lit tones sit in the upper-middle of the value range; no pure black (#000000) or pure white (#ffffff) in a base colour (use the ink colour `#2b2633` for darkest, and an off-white such as `#f4efe6` for lightest).
- **Shade is hue-shifted, never black or just darker**: the renderer tints the shade toward `#5c4d8a` (the world's `shadow_color`); base colours must therefore be chosen to look right under that tint, i.e. warm, not already dull. Do not paint shade or light into the base colours (no baked ambient occlusion, shadow, highlights or rim light).
- Day and night: the model has one set of colours; the world's lighting makes day and night. A glowing part uses `glow` for the colour only (its base colour is the glow colour, brighter and more saturated than the rest), never a baked halo.

### Texture painting

- Prefer **no texture**: flat colours per region (one material per colour region) do most of the work and read best through the light bands.
- When a texture is needed (a pattern, a face, markings, a fine fabric, a floor pattern), it is **painted**, not photographic: flat colour regions with clean edges, and at most a **soft two- or three-colour gradient inside a region** (a belly lighter than a back, a leaf tip paler than its base, a sky-to-horizon tint). Hand-painted marks (brush strokes, a few dots, stripes) are allowed when they come from the design.
- A texture is small (for example 256 by 256 pixels; 512 for a character's face and hair) and uses **no more than 8 distinct hues** plus their gradients (*set*), with nearest-neighbour-looking crisp region edges. No noise, no grain, no scratches, no photographic fine pattern, no baked lighting, no baked outline.
- Never copy a picture's pixels into a texture; repaint what it shows in the house palette. A texture traced from a photo is repainted flat first.

### Materials

- Every material is **matte and painted**: base colour only matters in the game. In the Blender preview use `rough` 0.6 to 0.9, `specular` at most 0.3, `metal` 0 (*set*). Metal and glass are told by the colour (cool grey-blue, light accents in a texture region), not by shine; `GLOSSY` is for an eye or a gem highlight only, and then a small hard-edged white or pale region painted in the texture, never a real reflection.
- Fur, hair, cloth and foliage are **clumps with clean edges**, not strands or leaf-by-leaf at photographic count. Hair as cards or tubes with a gradient from root to tip.
- Transparent parts: none (the engine draws no cut-out textures for a model's parts).

### Cel bands and outlines

- The renderer lights the model in **2 light bands** (the default, 3 at most) with a soft step, a tinted shade, a rim and a glint, and draws the **ink**: a line round the silhouette where it stands in front of what's behind it and along folds sharper than 50 degrees, `#2b2633`, about 2.5 px (the Post-processing window's values). Therefore the model must: have **clean, closed silhouettes** and **distinct creases** where it should be inked; avoid thousands of tiny facets that would fill the picture with crease lines (a smooth surface must be smooth-shaded; a hard fold must be a real hard edge); keep thin parts (a blade of grass, a hair strand) thick enough to carry a line or be drawn without one.
- The model does **not** draw its own outline, shade bands, rim light or highlights in its textures or geometry (no inverted-hull outline mesh, no baked cel ramp). The engine does it, the same for every model, so the look stays one.
- A judge sees evenly-lit previews, so it checks this from the base colours and the textures: no baked dark edge, no baked shade gradient, no highlight blobs.

### Translating a reference

Take: the subject, the parts and their count, the silhouette, the proportions (heads, width over height), the markings and where each colour goes, the materials as a word (leather, metal, wood, fur). Drop: the picture's lighting, colour grade, grain, blur, lens, reflections, wear, background, the artist's lines, and any texture. Then re-express every colour, surface and detail in the rules above.

- **A photo of a rock**: keep its silhouette, its two or three main planes and its size; make it 2 to 4 big smooth-faceted masses with sharp creases between them; colour it with one base grey-brown pushed warmer and more saturated plus one lighter top region and one darker foot region (and a moss region if the photo has moss), flat colours, no texture; no cracks or pores unless one big crack is the design; matte.
- **A photo or realistic picture of a creature** (a fox, a lizard): keep the true anatomy, pose and the colour distribution (red back, white belly); simplify the coat to clean clumps and a gradient inside each region; enlarge the eyes slightly; give the eyes a painted highlight; push the palette clean and saturated; no individual hairs, no skin pores, no realistic wetness; fur or scales are cards or colour regions, not a photo texture.
- **A pixel-art picture**: the pixels are the drawing, not the design: smooth the staircase edges into clean curves and straight lines, take each colour cluster as one flat region, drop dither patterns, do not put a grid or dither in a texture.
- **A painterly or concept picture**: keep the shapes, drop brush texture, bleeding edges and baked light; re-paint the colour regions flat with at most a soft gradient.
- **An anime or cartoon picture**: closest to the house style, but still not copied: drop its outlines, cel bands, glints and glow (the engine draws them) and keep the design.
- **A picture whose style conflicts with the notes** (photo plus "make it cute"): the house style wins on look; the notes win on design.

## The guide text the pipeline embeds (about 400 words, one block per kind)

Proposal for one source of truth, e.g. `tools/blender/house_style.md`, loaded by `run_claude.py`. A **common** block goes in every prompt, then the block of the request's kind. Text, verbatim:

```
HOUSE STYLE (every model, every stage, whatever the pictures show; requests.md, "The house style")

The game has one look: cel-shaded fantasy, semi-realistic for creatures, environment and lighting, in the direction of Wuthering Waves and Genshin Impact. The pictures give the subject, the shape, the parts, the proportions and where each colour goes; the house style gives the look. Where they disagree the house style wins. Never a photographic, painterly, pixel-art or other look, and never a copy of a picture's pixels, texture, lighting, grain or outline.
- Shapes: strong silhouette that reads from the game's camera; big clean forms, straight edges straight, curves smooth, detail smaller than a twentieth of the height painted or left out.
- Colour: at most five main colour regions plus one accent, each a flat base colour, clean and saturated (not grey, not muddy), no pure black or white; the picture's colours are moved into this palette. Never bake shade, light, ambient occlusion, rim, highlights or an outline into a colour or texture: the engine lights the model in two bands with a violet-tinted shade, a rim and a glint and draws the dark ink line round the silhouette and along sharp folds.
- Textures: none where flat colour does it; when needed, painted (flat regions with crisp edges, at most a soft two or three colour gradient inside a region, small size, at most eight hues), never photographic: no noise, grain, scratches or fine pattern. Repaint what a picture shows, never copy it.
- Materials: matte (roughness 0.6 to 0.9, no metal, specular 0.3 at most); metal and glass are told by colour; fur, hair, cloth and foliage are clean clumps, not strands or single leaves.
- Say in the reply what you changed from a picture to fit the house style.

[creature] Real animal or plant anatomy (limb attachment, joints, fur or scale layout) simplified into clean volumes with slightly stylised proportions: eyes a little large with a painted highlight, coat as clumps and colour regions with a gradient from back to belly, markings as flat shapes. No pores, no single hairs, no wet look.
[character] The pictures and notes set the proportions and the head count; build it the way the anime-leaning games do: simple face, big eyes in sockets, hair as a few big clumps with a root-to-tip gradient, clothes as clean panels with one or two folds, a clear silhouette in the T-pose. Never photographic skin or face detail.
[prop and building] Chunky, slightly bevelled forms, one clear material per part, trim and base distinct from the main mass, roofs and doors a little exaggerated; wear as a darker colour region or a chipped edge, not a noise texture; windows and metal as flat colour with a painted highlight.
[environment: rock, tree, flower, grass] The species or kind recognisable, not botanically exact. Rock: two to four big planes with sharp creases, one base colour with a lighter top and darker foot. Tree: trunk silhouette and foliage as clustered masses, no leaf-by-leaf. Flower and grass: simple saturated shapes, a gradient root to tip, light enough to be strewn by the thousand.
[floor] Tileable, calm and readable from above: a few big regions or a clear joint line, no photographic texture, colours in the same family as the world's terrains.
```

(That is about 420 words with the five blocks; an engineer may trim to fit the prompt budget but must keep one sentence per bullet.) The same text, shortened to its first paragraph and the Colour and Textures bullets, goes into the **breakdown and research prompts** as "what the style asks of the model" so the breakdown records a picture's style only as information; the `look` stage prompt must say "move the colours measured off the pictures into the house palette" and the `dress`/`assemble` stages "paint textures flat and soft, never from the picture's pixels".

## Every prompt and place that can miss or override the style (inventory)

| # | Where | What it does today | Needed |
| --- | --- | --- | --- |
| P1 | `HEAD` and `settings_lines` (`run_claude.py:102, 1024`) | `TOON` paragraph appended to every prompt | Replace with the guide block (common plus the kind's) |
| P2 | `BREAKDOWN_RUN` (`run_claude.py:480-481`) | Records "the style the pictures are drawn in ... and what that asks of the model" | Record the picture's style as information only; add "and how the house style translates it" |
| P3 | `BREAKDOWN_RUN` research plan (`run_claude.py:490`) and `ROLE_CHARGE` `REFERENCES`, `METHODS` (`run_claude.py:554, 572`) | `{games}` only for characters, "the anime style of {games}" | All kinds; the style is the house style (Wuthering Waves and Genshin Impact first); creature and environment references from those games |
| P4 | `LOOK_RUN` and `DIRECTOR_CRITERIA["look"]` (`run_claude.py:629`) | Colours "measured off the pictures", "its lit tone" | Measured, then moved into the house palette; criterion checks the palette rules |
| P5 | `STYLES["accurate"]`, `FLOOR_STYLES["accurate"]`, `agentic` (`run_claude.py:981-985`) | "colours measured off them", "an image texture painted from the picture" | Say "accurate" is accurate to design and shapes only; textures repainted in the house style |
| P6 | `LINES` (`run_claude.py:147`) | Sorts design from drawing for a drawing's artefacts | Add a photo's artefacts (grain, noise, wear, real gloss, lens, grade) and pixel-art's (grid, dither) |
| P7 | `MODEL`, `BODY_RUN`, `DRESS_RUN`, `ASSEMBLE_RUN` (`run_claude.py:185, 787, 820, 853`) | Material and texture instructions do not mention a look | Reference the guide's Colour, Textures and Materials bullets |
| P8 | `request_kinds.json` features (character, creature, prop, environment varieties, floor) | User instructions per kind, partly anime-leaning | Leave as user text; the guide is injected beside them, never replaced; maybe add a read-only "house style" catalogue feature |
| P9 | `DIRECTOR_RUN` and `DIRECTOR_CRITERIA` (`run_claude.py:615-667`) | Judges accuracy only; no style | Add a house-style criterion to `look`, `body`, `dress`, `assemble` (and `study`'s palette plan if any); an off-style result is graded under the needed grade |
| P10 | `RETROSPECT_RUN` (`run_claude.py:669`) | Learns methods | Add: lessons about style faults the director found |
| P11 | Cloud runs (`cloud_text(prompt(...))`, `run_claude.py:1739`) | Same prompts | Covered by P1; test it |
| O1 | Asset browser `toon` tag on props (`assets.rs:1157-1162`), prop inspector (`assets.rs:1484-1487`) and creatures (`assets.rs:1265-1268`) | Switches toon off on a finished model | Decision D1 below |
| O2 | `Prop.toon` default false for any prop not made by a request (`crates/content/src/model.rs:218`) | Hand-made or imported props are not toon | Out of scope for requests; note it |
| O3 | `FIELDS["toon"]` (`model_requests.py:120-121`) | Old records carry it; read, not written | Keep readable, ignore; never read by the prompts |
| O4 | `requests.md:160` usage line with `--no-toon`; `requests.md:87-88, 1104-1105` | Stale or describes the tag | Fix in the docs item |
| O5 | `request_kit.finish*` facts `"toon": True` (`request_kit.py:1866, 1973, 1999`) | Hard-coded True | Keep; test that no `kit.finish` argument can set it False |
| O6 | The request's `style` field (low_poly, smooth, accurate, agentic) | Mesh detail | Keep as mesh detail; say so in the field's help text and prompt lines; the guide applies to all four |
| O7 | The user's `notes`, `details` and per-kind instructions | Free text: a user can write "make it photorealistic" | Prompt rule: the house style wins over any such wording on look (see D2) |
| O8 | World `Toon` settings (Post-processing window, `crates/content/src/model.rs:1093`) | The player or author can set ink off, bands to 1, etc. | Out of scope: the global look setting, not a request's; the guide quotes its defaults |
| O9 | Evenly-lit Workbench previews (`MODEL` text) | The judge cannot see bands or ink | Decision D3 |

## Open decisions (each with a recommendation)

- **D1: the asset browser's toon tag.** A finished prop can be switched to non-toon by anyone. Recommendation: keep the tag for hand-made props and creatures (the world has non-request content), but for a prop made by a request (it has a `model` from `kit.finish`) show it as a locked label, not clickable, with the hover text "Made by a model request: always the house toon look"; detect by the prop's folder or a `request` marker written by `kit.finish` (an engineer decides how; a new record field must stay round-trippable). Cheaper fallback: leave the tag and only fix the docs. The card says "the request can no longer opt out", which the current code already satisfies for the request itself, so the minimum is the prompt, stale docs and the tag decision. The user should confirm which. **Decided by the user: lock it** ("I want the toon effect to be handled on the game itself so the cell-shading and outline parameters match for all elements"). Implemented by recognising a request's models from the requests the editor has (each one's prop and variants, every tile of its floor set, the creature its model stands for): their tag is lit and disabled in the asset browser and a placed prop's panel, a hand-made prop's still switches, and no record field was added (`Requests::made_props` in `crates/game/src/mapedit/requests.rs`, the tags in `crates/game/src/mapedit/assets.rs`). Making every prop and creature in the game toon, the broader reading of "all elements", is a separate decision: 63 of the 73 props in `content/` and all 7 creatures are not toon today.
- **D2: user words that ask for another look.** A note like "photorealistic" or "pixel art" must not change the look. Recommendation: the guide says "notes about the design are followed; notes about another art style are ignored and said so in the reply".
- **D3: a toon preview for the judge.** The judge sees evenly-lit previews. Recommendation: judge on palette, textures and materials from `materials.py`, the painted textures and the previews' colours (cheap, no engine change); a separate later card may add a toon-lit preview render (Workbench with outline, or the game's renderer through `tools/shot.mjs`).
- **D4: the games list.** Recommendation: the style references are Wuthering Waves and Genshin Impact only, as the card says; keep Granblue Fantasy: Relink, Zenless Zone Zero and DragonSword: Awakening as extra character-construction references (they are still in `STYLE_GAMES` and the existing test pins "Granblue Fantasy: Relink" and "Wuthering Waves"). So split into `HOUSE_GAMES` (two) and keep `STYLE_GAMES` for characters.
- **D5: the hero's proportions.** The approved hero is a 2.5-heads chibi, while "semi-realistic" would suggest 6 to 8 heads. Recommendation: the guide governs rendering, not head count; the pictures and notes set it. No change to the hero.
- **D6: numbers.** The *set* numbers (five regions, 8 hues, 256 px, roughness 0.6 to 0.9) are starting points; judge them against the first five models made under the guide and write the tuned values back here. The slice items can parameterise them in one place (`house_style.py` constants).
- **D7: whether non-agentic styles are judged.** Only the agentic (staged) style has a director. Recommendation: the guide is in every prompt of every style; the judging slice covers staged requests only, and the reply of an unstaged run must list the style changes it made. A light check (a script that reads the finished `.glb`'s textures and base colours for photographic content) could cover the others later.

## Acceptance criteria

Numbered, each checkable (by test unless noted), for the slices.

Slice A (guide into prompts, item st_b204f083):
- A1. One source of truth exists in `tools/blender` (a file or module) with a common block and a block each for creature, character, prop, environment (rock, tree, flower, grass), floor and textures; its text matches the guide text above in substance.
- A2. For every template in the inventory (P1 list in Findings 11) and every kind in `mr.KINDS` and every `style` in `mr.STYLES`, `rc.prompt(...)` contains the common block and that kind's block.
- A3. The `cloud` and `role` prompts and `retrospect` contain it too.
- A4. `BREAKDOWN_RUN` no longer says the style "asks of the model" without the house rule: it says the pictures' style is recorded as information and the model follows the house style.
- A5. `look`, `body`, `dress`, `assemble` prompts say colours are moved into the house palette and textures repainted flat and soft.
- A6. `STYLE_GAMES` usage: the research plan and the researchers' charges name Wuthering Waves and Genshin Impact for every kind, not only characters.
- A7. `STYLES` and `FLOOR_STYLES` no longer say "painted from the picture" without "repainted in the house style".
- A8. The `style` field's help text in the window and in `requests.md` says it is mesh detail only (the window text is the engineer's of slice B if it touches Rust).

Slice B (no opt-out, item st_8901ae02; the item as written assumes a `--no-toon` flag, which the code does not have: scope it to what exists):
- B1. No flag, field or setting of a request turns the house look off: `model_requests.py` accepts no `--no-toon`; a record with `"toon": false` loads and the prompt still carries the guide (a test with an old record).
- B2. `kit.finish`, `finish_variant`, `finish_floor_set` and `make_character.py` always set `toon: true`; no argument overrides it (a test).
- B3. The decision of D1 is implemented: the asset browser's tag for request-made props is locked or removed, with a test (a `crates/game` unit test or a `uiToon_*` browser hook check in `tools/postcheck.mjs`, which already asserts the well and the creature are toon).
- B4. `requests.md:160` no longer mentions `--no-toon`.
- B5. `cargo test -p engine-game`, `cargo clippy --workspace --all-targets -- -D warnings`, `node tools/requestcheck.mjs` and the Python tests pass.

Slice C (judging, item st_95762e57):
- C1. `DIRECTOR_CRITERIA` for `look`, `body`, `dress` and `assemble` each end with a house-style criterion naming the checkable faults: more than six main colour regions; a base colour that is pure black or white or grey and muddy; a texture that is photographic (noise, grain, fine pattern) or has baked shade, light or outline; shine (`GLOSSY` outside an eye or gem); a pixel-art grid or dither; realistic proportions or detail on a creature beyond the simplification rules; the picture's lighting or grade copied.
- C2. The director's template says an off-style result is graded below `GRADE_NEEDED` whatever its accuracy, and names the stage to send it back to (the stage that caused it: `look` for palette, `body`/`dress` for texture and material).
- C3. The `DIRECTED` text the sent-back stage reads includes the guide again (it is in `{settings}`, so a test asserts it).
- C4. A fake off-style verdict file (grade 55, back to `look`) is read by the editor's judgment loop as a send-back, and an on-style one (grade 85) as go on: the existing `mr` judgment functions are used in a test with fake files, no model made.
- C5. `requests.md`'s director section lists the style criterion.

Slice D (tests, item st_5f4f5a00):
- D1. A test over every kind and style asserts A2 for each of the template names.
- D2. A test with a record whose notes say "realistic photo" and whose pictures are described as realistic asserts the prompt still has the guide and the breakdown prompt contains the information-only rule.
- D3. Tests for B1 and B2.
- D4. Tests for C1 to C4.
- D5. The existing pins keep passing, changed only where they pin the old `TOON` text (`test_run_claude.py:785, 856`) or the old research text about characters only (`test_run_claude.py:397-398`).

Slice E (docs, item st_2fb1625d):
- E1. `requests.md` has a section "The house style" holding the guide (or linking this note) and replacing "The toon look" text that says the tag switches it off.
- E2. `requests.md:87-88, 160, 1099-1105` and `docs/editor.md:246` no longer describe an opt-out or `--no-toon`.
- E3. `tools/blender/README.md` and `docs/editor.md` say what `style` means and where the guide is.

Slice F (review, item st_73217f40): the review checks A to E, runs `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, the Python tests and `content check`, and that `git status --porcelain` is clean for the files written.

## Uncertainties

- **The games**: only search summaries were seen, not the pages; no first-party shading parameters exist in what was found. Confirm by reading the Kuro Games interview page and the HoyoToon wiki before quoting numbers anywhere public. The "house position" (Wuthering Waves gradients, Genshin band count) is an inference.
- **The numbers marked *set*** are untested starting points (D6).
- **Whether the engine ever draws a model's base-colour textures with the toon bands in a way that makes soft gradients invisible**: `requests.md` "The toon look" says "a texture's soft gradients too" are left out, which argues for *fewer* gradients than Wuthering Waves uses. Confirm by rendering one painted-gradient test model in the game before fixing the texture rule (a card for the tester).
- **The unstaged styles** have no judge (D7).
- **Cloud runs** build prompts by `cloud_text`; I did not read `cloud_run.py`, only that `run_claude.py:1739` wraps `prompt()`.
- **The editor's request window**: only `requests.rs:4926-4928` and `kinds.rs:761` were read for toon; I did not read the whole window for other style text.

## Recommendations (each small enough for an item)

1. Create `tools/blender/house_style.md` (or `.py`) with the guide text above and load it in `run_claude.py`; inject it in `settings_lines` in place of `TOON` (slice A).
2. Change the breakdown, `look`, `body`, `dress`, `assemble`, `STYLES` and `FLOOR_STYLES` texts as in the inventory P2 to P7 (slice A).
3. Add `HOUSE_GAMES` (Wuthering Waves, Genshin Impact) and use it for every kind in the research plan and charges, keeping `STYLE_GAMES` for characters (slice A, D4).
4. Fix the docs' stale `--no-toon` and the "tag switches it off" sentence; decide D1 with the user and lock or keep the asset browser tag (slice B).
5. Add the style criterion to `DIRECTOR_CRITERIA` and the director template (slice C).
6. Write the tests of D1 to D5 (slice D).
7. A later card: a toon-lit preview render for the judge (D3), and a script that checks a finished `.glb`'s textures for photographic content (D7).
8. A tester card after the first five models: tune the *set* numbers and write them back here (D6).

## Change log

- 2026-12-17: first version (Marlowe Finch).
- 2026-12-17: D1 decided by the user and implemented (Herald).
- 2026-12-17: slice C, the judging, implemented (Herald): `HOUSE_FAULTS` on the look, body, dress and assemble criteria in `tools/blender/run_claude.py`; the director's file gains a third line, `style: house` or `style: off: ...`, and `read_verdict` grades `style: off` under `GRADE_NEEDED` whatever grade is written, so off-style work always goes back.
