# Battle Frontier

An original creature-catching RPG, made with its own engine and editor. The name is a working title.

**[Play it in your browser](https://battle-frontier.pages.dev)**, with a mouse, keyboard or controller. You can also install it as an app from Chrome or Edge.

## Features

- **Timed battles:** hit and block at the right moment, in fights up to 6v6.
- **Growing moves:** moves level up and change shape.
- **One 3D world:** battles happen right on the map you explore.
- **Day and night** follow the real clock.
- **Built-in editor:** make maps, props and creatures, then send them in for review.

Battles aren't in the public version yet: the game's own creatures and moves are still being made.

## Run it on your computer

You need Rust.

```bash
cargo run -p engine-game --release
```

## Learn more

- [Playing the game](docs/game.md)
- [Using the editor](docs/editor.md)
- [Building and testing](docs/development.md)
- [Contributing](CONTRIBUTING.md): original work only, with signed-off commits
- [All docs](docs/)

## License

- **Code:** MIT or Apache 2.0, your choice ([MIT](LICENSE-MIT), [Apache](LICENSE-APACHE)).
- **Game content:** CC BY-SA 4.0 ([license](content/LICENSE)).
- **Roboto font:** SIL Open Font License 1.1 ([license](crates/game/fonts/OFL.txt)).
