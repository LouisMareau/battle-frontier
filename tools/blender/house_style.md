# The house style

The one source of the game's look for model requests: `run_claude.py` puts the common block, the textures block and the block of the request's kind into every prompt of every run (each stage, the researchers, the director, the retrospective, the cloud's), whatever the request's `style` (mesh detail only), its pictures or its notes say. The reasoning, the sources and the acceptance criteria are in `docs/research/house-art-style.md`. Each `## name` below is a block, its text as the prompt gets it; edit the text, keep the headings (`house_style.py` reads them, and its tests check every kind has one).

## common

HOUSE STYLE (every model, every stage, whatever the pictures or the notes show; tools/blender/house_style.md)
The game has one look: cel-shaded fantasy, semi-realistic for creatures, environment and lighting, in the direction of Wuthering Waves and Genshin Impact. The pictures give the subject, the shape, the parts, the proportions and where each colour goes; the house style gives the look. Where they disagree the house style wins. Never a photographic, painterly, pixel-art or other look, and never a copy of a picture's pixels, texture, lighting, grain or outline. Notes about the design are followed; notes asking for another look (photorealistic, pixel art, another game's style) are not, and the reply says so.
- Shapes: a strong silhouette that reads from the game's camera; big clean forms, straight edges straight, curves smooth; detail smaller than a twentieth of the height painted or left out.
- Colour: at most five main colour regions plus one accent, each a flat base colour, clean and saturated (not grey, not muddy), no pure black or white (the darkest #2b2633, the lightest an off-white like #f4efe6); the picture's colours are moved into this palette. Never bake shade, light, ambient occlusion, rim, highlights or an outline into a colour or texture: the engine lights the model in two bands with a violet-tinted shade, a rim and a glint, and draws the dark ink line round the silhouette and along sharp folds.
- Materials: matte (roughness 0.6 to 0.9, no metal, specular 0.3 at most); metal and glass are told by colour; fur, hair, cloth and foliage are clean clumps, not strands or single leaves; nothing transparent.
- Say in the reply what you changed from a picture to fit the house style.

## textures

[textures] None where flat colour does it. When one is needed (a pattern, a face, markings, a fine fabric, a floor's pattern) it is painted: flat regions with crisp edges, at most a soft two or three colour gradient inside a region, small (256 pixels, 512 for a face or hair), at most eight hues; never photographic: no noise, grain, scratches, fine pattern, baked light or baked outline. Repaint what a picture shows in the house palette, never copy its pixels.

## creature

[creature] Real animal or plant anatomy (limb attachment, joints, fur or scale layout) simplified into clean volumes with slightly stylised proportions: eyes a little large with a painted highlight, the coat as clumps and colour regions with a gradient from back to belly, markings as flat shapes. No pores, no single hairs, no wet look.

## character

[character] The pictures and notes set the proportions and the head count; build it the way the anime-leaning games do: a simple face, big eyes in sockets, hair as a few big clumps with a root-to-tip gradient, clothes as clean panels with one or two folds, a clear silhouette in the T-pose. Never photographic skin or face detail.

## prop

[prop and building] Chunky, slightly bevelled forms, one clear material per part, trim and base distinct from the main mass, roofs and doors a little exaggerated; wear as a darker colour region or a chipped edge, not a noise texture; windows and metal as flat colour with a painted highlight.

## environment

[environment: rock, tree, flower, grass] The species or kind recognisable, not botanically exact. Rock: two to four big planes with sharp creases, one base colour with a lighter top and a darker foot. Tree: a trunk silhouette and foliage as clustered masses, no leaf-by-leaf. Flower and grass: simple saturated shapes, a gradient root to tip, light enough to be strewn by the thousand.

## floor

[floor] Tileable, calm and readable from above: a few big regions or a clear joint line, no photographic texture, colours in the same family as the world's terrains.
