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

### macOS (Apple Silicon + Intel)

- `macos-latest` GitHub runners are arm64, so CI currently ships a
  `macos-arm64` tarball. Intel support is not yet in CI.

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

- Bundle as a proper `.app` (`Info.plist`, icon, `presets/` in
  `Contents/Resources/`) instead of shipping a bare CLI binary in a tarball.
- Codesign with Hardened Runtime + Developer ID, notarize with
  `xcrun notarytool submit` and staple (`xcrun stapler staple`), otherwise
  Gatekeeper will block unsigned downloads. Needs Apple Developer
  certificates/secrets in CI (`APPLE_CERTIFICATE`, etc.) -- secrets TBD.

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
3. The workflow builds Windows/Linux/macOS packages (zip / tar.gz containing
   the binary + `presets/` + `README`), generates `SHA256SUMS.txt`, and
   creates a GitHub Release with all assets attached
   (`softprops/action-gh-release@v2`).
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
