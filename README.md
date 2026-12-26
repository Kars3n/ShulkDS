<p align="center">
  <img src="crates/horizon-client-render/assets/cavernds/title.png" width="480" alt="CavernDS — Dual Screen Edition">
</p>

<p align="center">
  <a href="https://github.com/Kars3n/ShulkDS/releases"><img src="packaging/badges/release.svg" alt="CavernDS releases"></a>
  <a href="https://github.com/Kars3n/ShulkDS/releases"><img src="packaging/badges/downloads.svg" alt="CavernDS downloads"></a>
  <img src="https://img.shields.io/badge/Minecraft-Java%2026.4.1-5D9C3F" alt="Minecraft Java 26.4.1">
  <img src="https://img.shields.io/badge/Rust-stable-B7410E?logo=rust&logoColor=white" alt="Rust">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-LGPL--3.0%20%2F%20MIT-287771" alt="LGPL-3.0 / MIT license"></a>
</p>

# CavernDS

**CavernDS** is the dual-screen Android edition of Cavern for the **AYN Thor** and **Retroid Pocket Duo**. It runs the Java Edition 26.4.1 client in Rust. Play on the upper screen while keeping a map, inventory or settings on the lower touchscreen.

[Kars3n](https://github.com/Kars3n) maintains this independent fork of [ShulkDS 1.1.1](https://github.com/NaiSenshin/ShulkDS/tree/edc2d605698a4b2efbf741ce6f9735b1ab1a18f9) by NaiSenshin and contributors. CavernDS keeps the original dual-screen layout and adds remappable crafting, sprint and quick controls. **Cavern-iOS** is the separate single-screen edition for iPhone and iPad.

> **Not an official Minecraft product. Not approved by or associated with Mojang or Microsoft.** Bring a Microsoft account that owns Minecraft: Java Edition. The app downloads game files on your device. The APK contains no Minecraft jars or prepared game data.

<p align="center">
  <img src="packaging/screenshots/dual_screen.png" alt="Original ShulkDS dual-screen layout on Retroid Pocket Duo" width="600">
</p>

<p align="center">
  <img src="packaging/screenshots/gameplay_map.png" alt="Original ShulkDS gameplay and live minimap" width="290">
  &nbsp;&nbsp;
  <img src="packaging/screenshots/options_quality.png" alt="Original ShulkDS split-screen options and live preview" width="290">
</p>

*These reference screenshots from ShulkDS show the original two-screen layout. CavernDS uses its own launcher icon, title and loading screen.*

## Highlights

- **Dual-screen gameplay** keeps the upper display clear while you manage items and settings below.
- **The lower dashboard** shows the live minimap, compass, time, coordinates, biome and frame rate.
- **Settings previews** let you compare graphics options on the top screen as you make changes below.
- **Controller bindings** let you move or unbind Crafting Menu and Quick Wheel. Quick Actions starts unbound. If two actions share a button, the controls list marks the conflict.
- **Clamshell sleep** supports pause, instant resume or staying active with the lid closed.
- **Console and classic menus** support gamepads and the virtual cursor. Hold to craft or trade repeatedly.
- **Hotbar placement** lets you choose the bottom or top of the lower display, or the classic position on the upper display.
- **Optional graphics features** include Distant Horizons, FSR upscaling and frame generation.
- **In-game updates** look for matching CavernDS APKs in [the fork's releases](https://github.com/Kars3n/ShulkDS/releases).

## Install

This branch is a development build. Use the source instructions below until a signed CavernDS release is available.

1. Back up your worlds before opening them in 26.4.1. Install the ARM64 APK for the AYN Thor.
2. Open CavernDS. If you allow shared storage, the app uses `/sdcard/CavernDS`. Its Android package is `dev.kars3n.cavernds`. You can keep ShulkDS installed. To try an existing save, copy a backup into the CavernDS saves folder.
3. Sign in with Microsoft and leave the app open while it prepares the game files. The inherited sign-in registration identifies itself as Starling. Only use a code you requested in the app.

When updating from 26.4, keep the same package and signing key. CavernDS
prepares the new game files separately from your saves, settings and account.
Allow network access and free space for preparation. Multiplayer uses Java
Edition 26.4.1 (protocol 779). A 26.4 server uses the previous protocol.

## App updates

From the title, open **Options → About & Support → Check for Updates**. The optional
**Auto Updates** check runs at startup. **Tomorrow** snoozes the prompt for 24 hours.
Select **Download** to fetch the APK, then **Install** to open Android’s confirmation.
If Android asks for permission to install from this app, return to CavernDS after
reviewing the prompt. A different signing key requires a compatible build from
the original signer. Keep your installed app and back up your saves.

CavernDS checks the 100 most recent [fork releases](https://github.com/Kars3n/ShulkDS/releases)
for its edition and CPU. Standard builds skip prereleases. Dev and Preview each use
their own APKs. An empty feed, a failed check and an up-to-date installation
have separate messages. Branch commits alone do not trigger updates.

## Build from source

Use Rust 1.90 or later with the `aarch64-linux-android` target, [cargo-ndk](https://github.com/bbqsrc/cargo-ndk), Android SDK 36, Build Tools 36.0.0, NDK 28.2.13676358, JDK 25 and Python 3.10 or later.

```sh
git clone --branch codex/cavernds https://github.com/Kars3n/ShulkDS.git CavernDS
cd CavernDS
python3 packaging/android/build_apk.py --profile fast
```

The build writes `target/android/cavernds-1.1.2-arm64-v8a.apk`. Local builds use a debug key by default. Android requires the same signing identity for in-place updates.

### Preparing a release for the updater

Increase both `VERSION_NAME` and `VERSION_CODE` in `packaging/android/build_apk.py`.
Keep the signing key for each existing package. Build each desired edition with the
same source and version. The standard command above, `--dev` and `--preview` produce
`cavernds-<version>-<abi>.apk`, `cavernds-dev-<version>-<abi>.apk` and
`cavernds-preview-<version>-<abi>.apk`. Keep signing material separate from release assets.

On the fork, attach the matching APKs and generated `target/android/SHA256SUMS.txt`
to a release tagged `v<version>` or `cavernds-v<version>`. The updater checks
GitHub’s SHA-256 digest or the matching checksum from the same release, the byte
count, package ID, app version, increasing version code and signing certificates
before offering the installer. The game version (26.4.1) is separate from the app version.

## Services and support

Contact [Kars3n](https://github.com/Kars3n) about this fork. The multiplayer screen shows your servers without featured listings or hosting ads. The optional short invite service belongs to ShulkDS. The Starling account registration and native build service are external dependencies. Native mod builds replace the game library, so CavernDS accepts only builds marked for its own application ID and version. Standard Starling or ShulkDS libraries are incompatible. Before distributing builds, confirm permission to use those services or provide your own registrations. No endorsement by the upstream projects is claimed.

## License and attribution

On December 23, 2026, Kars3n adapted the [ShulkDS 26.4 branch](https://github.com/Kars3n/ShulkDS/commit/026755d7e81d62a3321dd462f9aa99a8406df480) for CavernDS. Changes cover the branding, app and storage identity, update source and credits. This fork retains the original authors' work and license notices.

The original ShulkDS, [Horizon](https://github.com/horizon-rust/horizon) and [Starling](https://github.com/starling-client/starling) MIT code remains under MIT. The [Horizon 26.4 update](https://github.com/horizon-rust/horizon/commit/fdbb47cf967baeb810516332a19c79716f27cc39) and [26.4.1 changes](THIRD_PARTY_NOTICES.md#horizon-minecraft-2641-update) are LGPL-3.0-or-later. The combined distribution is **LGPL-3.0** and includes contributions from Distant Horizons, Legacy4J and Controlify.

See the [license notice](LICENSE), [LGPL v3](licenses/LGPL-3.0.txt), [GPL v3](licenses/GPL-3.0.txt) and [third-party notices](THIRD_PARTY_NOTICES.md). When distributing a build, provide the matching source, license texts and any required build and relinking information. These licenses do not convey rights to Minecraft or third-party branding.
