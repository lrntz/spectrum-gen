# Packaging & releasing Spectrum

Spectrum is a Rust GPU volumetrics app (binary crate, package/bin name
`spectrum`, using wgpu + winit + egui). It must run on Windows, macOS
(including Apple Silicon) and Linux, on Nvidia/AMD/Intel GPUs.

This document describes how to build locally, how the CI/release workflows
package artifacts, and what is still TODO (signing, installers, AppImage...).

> Status: scaffolding. Cargo.toml / src / presets / README are being created
> alongside this file; adjust commands here if the real layout differs
> (e.g. headless smoke-test flag names).

## Prerequisites

- Rust stable with rustfmt + clippy (`rustup default stable`,
  `rustup component add rustfmt clippy`).
- A GPU/driver exposing Vulkan (preferred), Metal (macOS) or D3D12
  (Windows). wgpu picks an adapter at runtime; see
  [Troubleshooting](#troubleshooting) if no adapter is found.

### Linux system dependencies (build)

```sh
sudo apt-get update
sudo apt-get install -y \
  build-essential pkg-config \
  libwayland-dev libwayland-cursor0 libwayland-egl1-mesa \
  libxkbcommon-dev \
  libx11-dev libxcb1-dev libxcb-randr0-dev libxcb-ewmh-dev libxcb-shm0-dev \
  libx11-xcb-dev libxcursor-dev libxi-dev libxrandr-dev libxrender-dev \
  libxext-dev libxfixes-dev libxinerama-dev \
  libgl1-mesa-dev libglu1-mesa-dev libegl1-mesa-dev \
  libvulkan-dev vulkan-tools libvulkan1 mesa-vulkan-drivers \
  libudev-dev
```

(Debian/Ubuntu names; adapt for other distros. The release assets also need
a Vulkan ICD + loader, `vulkan-tools`/`vulkaninfo`, at runtime.)

### Windows

- Visual Studio Build Tools with the MSVC toolchain + Windows SDK
  (provides the linker and D3D12/Vulkan headers used via wgpu/winit).

### macOS

- Xcode Command Line Tools (`xcode-select --install`).

## Build locally

```sh
cargo build --release
```

Output binary:

| OS      | Path                                  |
|---------|---------------------------------------|
| Windows | `target\release\spectrum.exe`         |
| Linux   | `target/release/spectrum`             |
| macOS   | `target/release/spectrum`             |

Checks (same as CI):

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test
```

Headless smoke test (planned CLI; keep in sync with `src/`):

```sh
spectrum --headless --frames 5 --width 640 --height 360 --out smoke
```

## Platform notes

### Windows (`spectrum.exe`)

- The release zip contains `spectrum.exe`, `presets/` and `README`.
- No extra runtime is bundled: the OS provides the Vulkan loader / D3D12.
- TODO: Authenticode code signing (avoids SmartScreen warnings).
- TODO: optional MSI installer (e.g. WiX) once the portable zip is proven.
  The GUI must handle being launched from arbitrary working dirs
  (resolve `presets/` relative to the exe, not CWD).

### macOS (Apple Silicon / arm64 only, prebuilt)

- `macos-latest` GitHub runners are arm64, so CI ships an **arm64-only**
  `spectrum-<version>-macos-arm64.dmg` (see below) instead of the former
  `macos-arm64` tarball. The prebuilt `.dmg` is Apple Silicon only -- there
  is no Intel (x86_64) prebuilt download yet, and Intel Macs cannot run it
  under Rosetta (Rosetta translates x86_64 -> arm64, not the reverse).
  Intel support would need a universal binary in CI (local steps below);
  it is TODO, not shipped.

Release packaging (`.github/workflows/release.yml`, macOS leg only):

1. `Stage package contents` runs as on the other OSes (binary + `presets/`
   + `README` staged under `dist/spectrum-<version>-macos-arm64/`).
2. `Create macOS app bundle (Spectrum.app)`
   (`if: runner.os == 'macOS'`) builds a proper app bundle from the staged
   contents under `dist/dmg-staging/`:

   ```text
   Spectrum.app/
     Contents/
       MacOS/spectrum
       Resources/presets/     (if present in the staged package)
       Info.plist
   README.md                  (if present, at the .dmg root next to the app)
   Applications               -> /Applications (symlink, .dmg root; see step 3)
   ```

   `Contents/Info.plist` sets `CFBundleName` / `CFBundleDisplayName` to
   `Spectrum`, `CFBundleIdentifier` to `com.lrntz.spectrum`,
   `CFBundleVersion` / `CFBundleShortVersionString` from the workflow's
   version step (leading `v` stripped; for `dev-*` workflow_dispatch builds
   it is derived from the `version` in `Cargo.toml` via `grep`; if no
   version can be determined that way either, the step fails -- there is no
   hardcoded fallback version), `CFBundlePackageType` to `APPL`,
   `CFBundleExecutable` to `spectrum`, `LSMinimumSystemVersion` to `11.0`,
   and `NSHighResolutionCapable` to `true`. No app icon is bundled, so
   `CFBundleIconFile` is intentionally omitted. CI validates the plist
   with `plutil -lint`.

   The assembled bundle is then **ad-hoc codesigned** so the signature seals
   the whole bundle -- executable *and* resources (`Info.plist`, `presets/`)
   -- and verified:

   ```sh
   codesign --force --deep --sign - --timestamp=none Spectrum.app
   codesign --verify --deep --strict --verbose=2 Spectrum.app
   ```

   (In the workflow `Spectrum.app` is `dist/dmg-staging/Spectrum.app`,
   quoted as `"${APP_DIR}"`.) This matters: the linker's built-in ad-hoc
   signature covers only the executable, so an assembled-but-unsigned
   bundle fails `codesign --verify` / `spctl` with "code has no resources
   but signature indicates they must be present" (no `_CodeSignature`
   sealing the resources). Signing the bundle fixes verification, but
   ad-hoc (`-`) is **not** notarization: there is no Developer ID identity
   in CI, so Gatekeeper still treats downloads as unnotarized (see TODO
   below). Re-sign/verify a local bundle the same way if you assemble one
   by hand.
3. `Create disk image (.dmg) (macOS)` (`if: runner.os == 'macOS'`) first adds
   an `/Applications` shortcut symlink to the staging folder, then creates
   the disk image from `dist/dmg-staging/` (which contains `Spectrum.app`,
   the symlink, and optionally `README.md`):

   ```sh
   ln -s /Applications dist/dmg-staging/Applications
   hdiutil create -volname Spectrum -srcfolder dist/dmg-staging -ov -format UDZO \
     dist/spectrum-<version>-macos-arm64.dmg
   ```

   The `.dmg` replaces the macOS `.tar.gz`: the matrix `archive_ext` for
   macOS is `dmg`, so the existing `Upload package artifact` step uploads
   `dist/spectrum-<version>-macos-arm64.dmg`, and the publish job picks it
   up via its `dist/spectrum-*.dmg` glob (also included in
   `SHA256SUMS.txt`). Windows still ships `.zip` and Linux still ships
   `.tar.gz` (now `if: runner.os == 'Linux'`).

   Install: open the `.dmg`, then drag `Spectrum.app` onto the
   `Applications` shortcut in the disk image (or copy it to
   `/Applications`; running it from the mounted image also works). The app
   is ad-hoc signed but not notarized (see TODO below), so Gatekeeper may
   require right-click -> Open on first launch.
4. `Verify codesigned app from DMG (macOS)` mounts the finished `.dmg`
   read-only (`hdiutil attach -nobrowse -readonly`, volume `Spectrum` at
   `/Volumes/Spectrum`, paths quoted), runs
   `codesign --verify --deep --strict --verbose=2` on the mounted
   `Spectrum.app`, and detaches via a `trap ... EXIT` handler. This step is
   **hard-failing** (no `continue-on-error`): a bad signature fails the job
   before upload.
5. `Smoke-test app from DMG headless (macOS, best-effort GPU)` mounts the
   `.dmg` read-only the same way, then runs the mounted binary headless from
   an unrelated working directory (`cd /`, so bundle-relative resource/preset
   lookup is exercised, not CWD-relative files):

   ```sh
   "/Volumes/Spectrum/Spectrum.app/Contents/MacOS/spectrum" \
     --headless --preset Campfire --snapshot <tmp>/smoke.png \
     --warmup 30 --width 320 --height 180
   test -s <tmp>/smoke.png
   ```

   The step checks the PNG snapshot exists and is non-empty, then detaches
   via `trap ... EXIT` (an `always()` cleanup step is a backstop). The GPU
   render is **best-effort** (`continue-on-error: true`): hosted macOS
   runners may have no usable GPU adapter, so a render failure does not fail
   the release -- but the codesign verification in step 4 always does.

Universal binary (local build):

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cargo build --release --target aarch64-apple-darwin
cargo build --release --target x86_64-apple-darwin
mkdir -p target/universal-apple-darwin/release
lipo -create -output target/universal-apple-darwin/release/spectrum \
  target/aarch64-apple-darwin/release/spectrum \
  target/x86_64-apple-darwin/release/spectrum
```

TODO (not yet automated):

- App icon: add a `.icns` under `Contents/Resources/` and reference it
  via `CFBundleIconFile` (the `.app` bundle and `presets/` in
  `Contents/Resources/` are already automated, above).
- Full signing/notarization is still TODO and **not possible in CI today**:
  the bundle is only ad-hoc signed (`codesign --sign -`, step 2), which seals
  resources and passes `codesign --verify` but is not a Developer ID
  signature and will not pass Gatekeeper/`spctl` assessment for downloads.
  Doing it properly needs an Apple Developer ID Application certificate +
  private key provided as CI secrets (e.g. `APPLE_CERTIFICATE` /
  `APPLE_CERTIFICATE_PASSWORD`, App Store Connect API key for
  `notarytool`) -- no such certs/secrets exist yet, so none are referenced
  in the workflow. When they do:
  1. Codesign with the Developer ID identity **and** Hardened Runtime,
     e.g. `codesign --force --deep --options runtime --timestamp
     --sign "Developer ID Application: ..." Spectrum.app` (also sign the
     `.dmg` for a stapled-ticket-free install path).
  2. Notarize: `xcrun notarytool submit Spectrum.app.zip --wait`
     (or the `.dmg`), then `xcrun stapler staple Spectrum.app` (and/or the
     `.dmg`) and `xcrun stapler validate` / `spctl --assess --type execute`.
  Until then users may need right-click -> Open on first launch (ad-hoc
  signed, unnotarized). Universal (arm64 + x86_64) prebuilt `.dmg` is also
  TODO -- see the local `lipo` steps below.

### Linux

- The release tarball contains `spectrum`, `presets/` and `README`.
- Runtime needs a Vulkan loader + ICD (e.g. Mesa RADV/ANV, Nvidia driver)
  or a GL fallback via wgpu. `vulkaninfo` should list an adapter.

TODO (not yet implemented):

- `.desktop` entry + icon, e.g.:

  ```ini
  [Desktop Entry]
  Type=Application
  Name=Spectrum
  Comment=GPU volumetrics
  Exec=/path/to/spectrum
  Icon=spectrum
  Categories=Graphics;Science;
  Terminal=false
  ```

- AppImage via `linuxdeploy`/`appimagetool` (bundle the binary and
  non-system libs; note AppImages need FUSE or
  `--appimage-extract-and-run` on some CI systems). Until then, ship the
  `.tar.gz` and document required distro packages.

## CI (`.github/workflows/ci.yml`)

On every push / PR, matrix over `windows-latest`, `ubuntu-latest`,
`macos-latest`:

1. Install Rust stable (+ rustfmt/clippy), install Linux deps on Ubuntu.
2. `cargo fmt --check` and `cargo clippy -- -D warnings` (Linux only, once).
3. `cargo test`, `cargo build --release`.
4. Upload the renamed per-OS binary artifact.
5. Best-effort headless smoke test (`continue-on-error: true`, Windows/macOS
   only -- hosted Linux runners have no GPU/display).

## Releasing (`.github/workflows/release.yml`)

1. Bump `version` in `Cargo.toml` (see [Versioning](#versioning)).
2. Tag and push: `git tag v0.1.0 && git push origin v0.1.0`.
3. The workflow builds Windows/Linux/macOS packages (Windows zip and Linux
   tar.gz containing the binary + `presets/` + `README`; macOS `.dmg`
   containing `Spectrum.app` -- see [macOS](#macos-apple-silicon--arm64-only-prebuilt)),
   generates `SHA256SUMS.txt`, and creates a GitHub Release with all assets
   attached (`softprops/action-gh-release@v2`). A tag `vX.Y.Z` produces
   `spectrum-vX.Y.Z-windows-x86_64.zip`,
   `spectrum-vX.Y.Z-linux-x86_64.tar.gz` and
   `spectrum-vX.Y.Z-macos-arm64.dmg`.
4. `workflow_dispatch` (manual run) builds the same packages as workflow
   artifacts but does **not** publish a Release.

Verify a download:

```sh
sha256sum -c SHA256SUMS.txt        # Linux/macOS
# Windows (PowerShell): Get-FileHash .\spectrum-*.zip -Algorithm SHA256
```

## Versioning

- Semantic Versioning: `vMAJOR.MINOR.PATCH` tags (e.g. `v0.1.0`).
- Pre-releases: `v0.2.0-rc.1` (any tag containing `-` is published as a
  GitHub pre-release).
- The Cargo package `version` must match the tag minus the leading `v`
  (e.g. tag `v0.1.0` <-> `version = "0.1.0"`). Keep them in sync manually
  for now; consider a release script / `cargo-release` later.
- `CHANGELOG.md`: TODO -- start one before the first public release.

## License

TODO -- placeholder:

- `Cargo.toml` already declares `license = "MIT OR Apache-2.0"`, but a
  top-level `LICENSE` file does not exist yet. Add the license text(s)
  (MIT and/or Apache-2.0, with copyright holder/year) and reference them
  from README/PACKAGING before the first public release.
- TODO: third-party license notices for bundled deps (wgpu, winit, egui,
  ...) -- e.g. generate with `cargo about` in CI.
