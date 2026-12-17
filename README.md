# Battle Frontier

An original creature-catching RPG, and the engine and tools it is made with. "Battle Frontier" is a working name.

It is written in Rust. One program runs in the browser (WebAssembly, on WebGPU or WebGL 2) and on the desktop. It holds the game, a content browser and a map editor.

Battles are its own:

- Timed hits and blocks on a classic RPG menu.
- MP, and moves that level up and change shape.
- Locks on big attacks.
- Rounds ordered by Speed.
- Battles that grow up to 6v6, staged in 3D on the overworld map.
- Day and night, following the real clock.

Everything the game is made of is data, in `content/`. Until the game has its own creatures and moves, the author works with local placeholders in `temporary/`. Without them the game has no battles yet, but the editors work.

## Play

**Play it in the browser: [battle-frontier.pages.dev](https://battle-frontier.pages.dev)**

It is always the latest `main`, deployed by Cloudflare Pages.

You can install it as an app. In Chrome or Edge, use the install button at the end of the address bar. Or open the menu, "Cast, save and share", then "Install page as app". The app opens in its own window. Once opened, it starts without a network too.

Controls: the mouse, the keyboard or a controller all work. See [docs/game.md](docs/game.md).

## Run it on your computer

You need:

- Rust (stable, with the `wasm32-unknown-unknown` target).
- [Trunk](https://trunkrs.dev), for the web build.
- Node 22+ and Chrome, for the checks.

Everything is built into `build/`.

```bash
cargo run -p engine-game --release     # the desktop game (run from this folder, or set GAME_ROOT)
trunk build --release                  # the site, in build/dist/ (content/ only, never temporary/)
node tools/serve.mjs                   # serves the site at http://localhost:8080, with temporary/ next to it
cargo run -p engine-content --bin content -- check   # every broken reference in content/ and temporary/
cargo test -p engine-core              # the battle rules
cargo test -p engine-world             # maps and tree areas
```

The full list of checks, the desktop flags and the browser hooks are in [docs/development.md](docs/development.md).

## Make something: the editor

The game is made with its own editor. Open the game and click the **Editor** icon (a white pencil) at the bottom right of the main menu. Maps, props, creatures' looks and abilities are all made there.

How your work gets into the game:

1. In the editor, click **Sign in** (top bar) with your GitHub account. Type a code on GitHub, or paste a token. The browser starts with the token.
2. Click **Publish**. It lists every file of `content/` you changed.
3. Tick what to send, add a title and a description, and confirm the work is yours to send.
4. The editor opens a pull request for you.

Only the maintainers merge. Nothing gets into the game unreviewed. The full steps are in [CONTRIBUTING.md](CONTRIBUTING.md). Each part of the editor is in [docs/editor.md](docs/editor.md).

## Content

All the content is data: one JSON file per record, in `data/<collection>/<id>.json`, with its pictures and sounds in `assets/`.

| Folder | What | In git |
|---|---|---|
| `content/` | The game's own content. What the public game ships. | Yes |
| `temporary/` | Local placeholders to develop with. | Never |
| `private/` | The author's local tools, prototypes and model requests. | Never |

Rules:

- Ids are lowercase slugs, and records refer to each other by id.
- A record in `content/` replaces a record in `temporary/` with the same id.
- The fields of each record are in `crates/content/src/model.rs`.
- Only original work goes into `content/`.

More in [docs/content.md](docs/content.md) and `content/README.md`.

## Checks and deployment

Every pull request and push to `main` runs `.github/workflows/checks.yml` on GitHub. It runs:

- The tests, and clippy with warnings as errors.
- `content check`.
- The site build, `tools/cloudflare-build.sh`, and a check that the site holds nothing from `temporary/`.
- A scan for other games' brand names (`tools/check-names.py`).
- On pull requests, a `Signed-off-by` line on every commit (`tools/check-signoff.sh`).

Nothing is deployed there and no secret is used, so pull requests from forks are safe.

Cloudflare Pages deploys the site from Git. Its settings are:

- Framework: "None".
- Build command: `bash tools/cloudflare-build.sh` (it installs Rust and Trunk when missing).
- Output directory: `build/dist`.
- Production branch: `main`. Other branches get preview addresses.

## More

- [docs/game.md](docs/game.md): the main menu, Options, controllers, the overworld, the HUD, and what is not done yet.
- [docs/maps.md](docs/maps.md): what a map is made of, and the rules of its world.
- [docs/editor.md](docs/editor.md): the map editor, Publish, Review, model requests and Builds.
- [docs/content.md](docs/content.md): the content spaces, the collections and the bundles.
- [docs/roster.md](docs/roster.md): the game's own creatures, types, moves and abilities, and how to add a creature.
- [docs/blender.md](docs/blender.md): props, buildings and maps to and from Blender.
- [docs/engine.md](docs/engine.md): the crates, the light, frame pacing and performance.
- [docs/vfx.md](docs/vfx.md): the particle systems' design: the record, the simulation, how they glow and are lit, the node editor, the budget and the tests; nothing of it built yet.
- [docs/development.md](docs/development.md): every check, the desktop flags and the browser hooks.
- [CONTRIBUTING.md](CONTRIBUTING.md): how to contribute.

## License

- The code (everything outside `content/`) is under the MIT license or the Apache License 2.0, at your choice (`LICENSE-MIT`, `LICENSE-APACHE`).
- The game's content (`content/`) is under Creative Commons Attribution-ShareAlike 4.0 (`content/LICENSE`).
- The font, Roboto (`crates/game/fonts/`), is under the SIL Open Font License 1.1 (`crates/game/fonts/OFL.txt`).

Contributions are welcome as pull requests. Original work only, and commits signed off. See [CONTRIBUTING.md](CONTRIBUTING.md).
