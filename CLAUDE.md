# Defenestrate

A toy Wayland compositor you walk around in. Read `docs/design.md` for how it
should look and feel, and `docs/architecture.md` for how it is built.

## Commands

Inside `nix develop` (or direnv):

- `cargo run -- PATH`: open it in a window
- `cargo test --workspace`: includes tests that run the real program headlessly
- `cargo clippy --workspace --all-targets -- -D warnings`
- `nix fmt`
- `nix flake check`: all of the above in a sandbox. Run it before a PR. New
  files must be known to git (`git add -N`) or the flake does not see them.

## Seeing a change

Look at a picture rather than guessing:

    cargo run -- PATH --headless --do "windows 1; look -90 0; click; wait 600" --screenshot /tmp/shot.png

`key t`, `room PATH` (wait until you are there) and `look X Y` cover most of
getting around. The steps are listed in `crates/defenestrate/src/backend/headless.rs`. While
walking, a typed T opens another terminal, so check that a click hit its window
before typing.

`crates/defenestrate/tests/little_app` is an app with a menu and a dialog, for
tests that need one.

## Rules

- `crates/world` stays free of Wayland and GPU dependencies.
- The user's files change only when they drop one into a filing cabinet (move or
  copy) or into the trash can. Only `crates/defenestrate/src/disk.rs` does that.
  It never overwrites and never deletes for good, except the original of a move
  to another disk, once its copy is complete. Tests that reach it use temporary
  directories and their own `XDG_DATA_HOME`.
- niri is GPL and this is MIT: learn from it, but do not copy its code.
