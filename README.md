# Lumenfin

Lumenfin is a Linux media browser built with Rust and GPUI. It uses libmpv to play video in the GPUI window. The embedded renderer fits each frame to the physical pixels in the window. It keeps the aspect ratio and limits the output to the source display size, 8192 pixels per side and 8192 × 4320 pixels in total. To use a separate mpv player, select **Settings → Use a separate mpv window**.

## Install or update Lumenfin on Linux

Install a C17 compiler, mpv, the libmpv development files and Rust with rustup. The project selects Rust 1.100.1. GPUI needs a graphics driver and the Linux development libraries for Wayland, X11, XKB and fonts.

1. Install Python 3 and `desktop-file-utils`.
2. Run `./scripts/deploy.sh` from the project folder as your usual user.
3. If Lumenfin is open, close it.
4. Open **Lumenfin** from the application menu.

The script builds the release and installs `lumenfin` and `lumenfin-video` in `~/.local/bin`. It updates the menu entry and icon for your user account.

To build only the Linux package, run `./scripts/package.sh`. This updates `dist/` and leaves the installed app unchanged. Keep `lumenfin-video` beside `dist/Lumenfin/lumenfin` when you run the packaged app.

## Run from source

```sh
cargo run --release --locked
```

On first use, Lumenfin installs Cinemeta. Press Ctrl K, type a title and press Enter. Select a poster to see details. Press Esc to return.

## Connect AIOStreams Nightly and TorBox

1. Open **Add-ons**. If Nightly is already installed, go to step 4.
2. In your Nightly configuration, enable TorBox and copy the configured Stremio install link. Keep the link private.
3. Select **Paste and install**. Lumenfin accepts HTTPS and `stremio://` links that end in `/manifest.json`. It also accepts HTTP on loopback.
4. Open a movie and select **Find streams**. For a series, select a season and then **Streams** for an episode.
5. If the list has multiple sources and Lumenfin detects a TorBox source, select **TorBox** to filter the list. Choose a stream to play it.

The filter checks the provider label, host and URL path. If a proxy hides the provider, check **All**. A P2P source uses the local Stremio Service. It bypasses TorBox.

To import an add-on from a private file, use standard input. The optional `--check` flag requests the stream list for IMDb title `tt0133093` and prints counts. It does not request a video.

```sh
target/release/lumenfin --import-addon --check < private-link.txt
```

## Watch and resume

Use **Library** to save a title or add local video files. Use **History** to resume a title. For online media, select a new source after you select Resume. Signed links can expire.

Select **Settings** to choose an audio and subtitle language. Enable autoplay to use a matching stream group from the same add-on for the next episode. If there is no match, choose a source.

Press **D** during embedded playback to open the debug panel. **UI draw FPS** counts different frames that Lumenfin draws. The display can show fewer frames. The status uses the last second of playback and the selected speed. Each drop counter shows drops in the last second and the total. Only recent drops change the counter color. The copied report separates frames skipped during transfer from frames replaced before the UI drew them.

In Lumenfin, click the progress bar to seek. Space pauses, F switches to full screen, A changes audio, J changes subtitles, and Q stops playback. In mpv, Space pauses, F switches to full screen, J changes subtitles, and Q closes the player.

For torrent sources or cast discovery, run Stremio Service on port 11470. Casting sends the playback URL to the selected device. It is available for direct streams that do not require custom headers.

## Local data

Lumenfin writes the library, history, preferences and configured add-on URLs to `$XDG_DATA_HOME/lumenfin/profile.json`. The default is `~/.local/share/lumenfin/profile.json`. The file has mode 0600. It contains unencrypted private links. Do not share it.

## Link a Stremio account

Select **Settings → Link account**. Open the sign-in link and approve the code. Select **Finish**. Lumenfin saves the account key in the same private profile. **Unlink** removes the local key.

**Import library** adds missing titles and playback history. **Send new titles to Stremio** adds new IMDb movie and series titles. These are manual operations. They do not replace existing records or transfer local files. Automatic updates and two-way progress sync are incomplete.

## Verify

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --test no_comments
cargo test --locked -- --include-ignored
cargo build --locked
bash tests/desktop.sh
```

`tests/no_comments.rs` scans Rust, C, Swift, TypeScript/JavaScript, SQL, Shell, and Python sources and forbids comments except `SPDX-License-Identifier:`, `EXTERNAL(<source>): <reason>`, and `ISSUE(<url-or-rfc>): <reason>`. Clippy denies `#[allow(...)]` and any `#[expect(...)]` without a reason.

The ignored tests use public Cinemeta, add-on directories and an unsigned device code. The desktop test needs Xvfb, xdotool, ImageMagick, FFmpeg, Python with PyQt6, mpv and a working graphics driver. It uses a new X11 display and a temporary profile. It installs a local test manifest, searches Cinemeta and plays a generated clip. It checks the saved history after playback.

The live TorBox test is disabled by default. It requires an installed Nightly profile with TorBox. It plays a short muted sample of *The General* (1926) and can affect your provider history and bandwidth. Run it only when you intend to start a real stream.

```sh
cargo test --locked --features live-torbox public_domain_sample -- --ignored --nocapture
```
