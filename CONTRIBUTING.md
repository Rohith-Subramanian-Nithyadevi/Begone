# Contributing to Begone

Thanks for helping. Bug reports, ideas and pull requests are all welcome.

## Reporting a bug or asking for a feature

Open an [issue](https://github.com/Rohith-Subramanian-Nithyadevi/Begone/issues/new/choose)
and pick a template. For a bug, say which version of Begone you have (Settings → Updates),
your Windows version, what you did, and what happened. The app's log helps a lot: it is
`%LOCALAPPDATA%\Begone\App\begone.log`. Look through it first and remove anything you
don't want to share, such as folder names.

Security problems go through [SECURITY.md](SECURITY.md), not public issues.

## Building

You need Windows 10 or 11, [Rust](https://rustup.rs) 1.85 or newer, and Node.js 20+
(only for the Tauri command-line tool).

```
cargo build --release              # the scanner, begone.exe
cargo test                         # scanner tests

cd app\src-tauri
cargo run                          # the desktop app, built against app\ui
cargo test                         # app tests
cargo clippy --all-targets -- -D warnings
```

`app\ui` is plain HTML, CSS and JavaScript with no build step. Open
`app\ui\index.html` in a browser to see the screens with sample data.

## Pull requests

- Keep one change per pull request, and say what it fixes and how you checked it.
- Run `cargo fmt`, `cargo clippy -- -D warnings` and `cargo test` in both the root and
  `app\src-tauri` before you push. CI runs the same checks.
- Begone must never delete anything without the user choosing it, and everything it
  removes must go through the holding area so it can be put back. Changes that weaken
  this won't be merged.
- Write user-facing text in plain words: say what happens, not how it's implemented.

By contributing you agree that your work is released under the [MIT License](LICENSE).
