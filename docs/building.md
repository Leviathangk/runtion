# Building from source

Produktive is one Rust crate. It needs Rust 1.100.0 or newer; `rust-toolchain.toml` pins it, so [rustup](https://rustup.rs) installs the right one on first build.

```sh
git clone https://github.com/lassejlv/produktive
cd produktive
cargo build --release
./target/release/produktive
```

The first build compiles Rune and bundled SQLite. The app uses SQLx with a dedicated SQLite connection. Rune’s `native-file-dialog` feature is required in regular builds for folder selection, attachments, covers and exports.

## macOS

Install the Xcode command line tools (`xcode-select --install`). Nothing else.

## Windows

Install the [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with the **Desktop development with C++** workload, then build from a normal terminal.

## Linux

Debian and Ubuntu:

```sh
sudo apt install build-essential pkg-config libxkbcommon-dev libxkbcommon-x11-0 libwayland-dev libx11-dev \
  libxcursor-dev libxi-dev libxrandr-dev libvulkan-dev mesa-vulkan-drivers libfontconfig-dev libdbus-1-dev
```

Fedora:

```sh
sudo dnf install gcc pkgconf libxkbcommon-devel wayland-devel libX11-devel libXcursor-devel \
  libXi-devel libXrandr-devel vulkan-loader-devel mesa-vulkan-drivers fontconfig-devel dbus-devel
```

Install a colour emoji font (`fonts-noto-color-emoji`) to see page icons.

On Wayland the window draws GNOME-style controls and blurs the desktop behind it where the compositor supports it. On X11 it's solid.

## Checks

```sh
python3 scripts/icons.py --check
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked
cargo test --locked --release
cargo test --locked --all-features
cargo build --locked
python3 scripts/check-scenes.py --all
```

To type-check the other platforms from Linux: `cargo xwin clippy --target x86_64-pc-windows-msvc` ([cargo-xwin](https://github.com/rust-cross/cargo-xwin) fetches the Windows SDK), and for macOS `rustup target add aarch64-apple-darwin`, then `cargo clippy --target aarch64-apple-darwin` with `CC_aarch64_apple_darwin=clang` and `CFLAGS_aarch64_apple_darwin="--target=arm64-apple-macos11 -isysroot <MacOSX.sdk>"`.

The standard tests run against isolated workspace fixtures and loopback HTTP servers. They need permission to bind a local port. Run `cargo test --locked -- local::tests tests::local_workspace` to exercise SQLite transactions and sync in temporary folders. On macOS these tests also exercise Foundation file coordination. The test folders bypass iCloud eligibility checks for the two-device scenarios.

Run `cargo test --locked tests::network::outbox` to exercise close, quit, offline relaunch, retry, discard and interrupted uploads with temporary local state. Run the separate synthetic long-page measurement with `cargo test --locked --release -- --ignored --exact tests::long_page_frames --nocapture`.

The [icon catalog check](../README.md#interface-icons) verifies that Outline, Two-tone and Solid cover the same controls. The scene checks switch styles using the Settings controls and verify the selected option, menus, theme contrast, notifications and keyboard hints.

The ignored live tests write to a real workspace. Only run a named test against a disposable integration and page. For example, `cargo test --locked -- --ignored --exact tests::live_writes_round_trip --nocapture` uses `NOTION_TOKEN` to create, edit and trash a page.

## Screenshots without a window

Debug builds can render the sign-in screen and isolated test scenes to PNG. To render with optimizations, build with `cargo build --locked --release --features tooling`. Regular release builds omit Rune’s headless tools and the sample workspace.

```sh
cargo run -- --list-scenes
cargo run -- --snap out/login.png --theme light --scale 2
cargo run -- --snap docs/images/home-dark.png --scene page --theme dark --scale 2
```

`python3 scripts/check-scenes.py` checks signed-out startup, control bounds, accessibility labels, text scaling and toolbar hints. It replays search and verifies that the selected document is Roadmap. It requires a working graphics backend. Add `--all` for every scene, `--binary target/release/produktive` to test an optimized build or `--output out/checks` to keep the PNGs and JSON trees.
