# Contributing to Cirrus

Thank you for your interest in contributing to Cirrus! We welcome issues, bug reports, documentation improvements, and pull requests. To help us review and merge contributions quickly, please follow the guidelines below.

## Communication & issues
- Search existing issues and pull requests before opening a new one to avoid duplicates.
- When opening an issue, include:
  - A concise title
  - Environment information (platform & OS version such as Windows 11 or macOS 26+, architecture `x64`/`arm64`, Cirrus version/commit, and toolchain versions such as .NET SDK / Xcode if building from source)
  - Steps to reproduce (minimal reproduction preferred)
  - Expected vs actual behavior
  - Relevant logs, stack traces, and screenshots (on macOS, you can export recent logs via `log show --predicate 'subsystem == "com.brandonw3612.Cirrus"' --last 30m`)

## Contributing to the Rust rewrite (`cirrus-rust/`)

The Rust + core-ui rewrite lives in `cirrus-rust/` (see [`cirrus-rust/README.md`](cirrus-rust/README.md) for
the design, upstream mapping and status). Conventions there follow the two upstream references —
brandonw3612/Cirrus for application behavior/review discipline and ghboke/core-ui for the UI/FFI rules:

- **Build & test** (Windows x64, Rust 1.75+ MSVC):
  ```powershell
  cargo test -p cirrus-net --all-features          # crypto / session / api / model / lyrics
  cargo test -p cirrus-player --no-default-features # silent backend, no audio endpoint needed
  .\build.ps1                                       # full app; needs core-ui.lib in vendor/core-ui/lib/
  ```
  If you don't have the toolchain locally, let CI do it: the `cirrus-rust` workflow builds core-ui via
  CMake, compiles the app and uploads a runnable artifact — use it to verify before local setup.
- **FFI discipline (core-ui rules)**: all `extern "C"` declarations live only in `cirrus-rust/crates/core-ui-sys`
  and must match `include/ui_core.h` verbatim (names, parameter types, `#[repr(C)]` field order).
  UI calls are only legal on the UI thread — worker threads must marshal through `core_ui::Window::invoke`.
- **UI text (i18n)**: never hardcode user-facing strings in `cirrus.uix`. Use `{{ $t('key') }}` with keys
  present and aligned in both `ui/lang/zh-CN.lang` and `ui/lang/en-US.lang`. Rust-side labels that reach the
  UI (e.g. `quality.*`, `repeat.*`) push language-pack keys, not localized text.
- **Style**: Rust follows `rustfmt` defaults (`cargo fmt`) and should be clippy-clean
  (`cargo clippy -- -D warnings`); CI reports both and will gate them once the first fix-up pass is done.
- **Review gate (project convention)**: code must pass peer review before it is committed or pushed, and
  CI (build + tests) must pass before a change lands on `main`.

## Repository layout & local build/test
- `src/shared/` — Cross-platform .NET core libraries (models, network, data, playback, application logic).
- `src/windows/` — Windows 11 WinUI application (`Cirrus.Windows.slnx`).
- `src/darwin/` — macOS SwiftUI application (`src/darwin/Cirrus/Cirrus.xcodeproj`) and .NET NativeAOT bridge (`Cirrus.Darwin.slnx`).

Common local commands:
- **macOS bridge** (must be built at least once to generate `lib/swift/CirrusCore` before opening Xcode):
  ```bash
  dotnet publish src/darwin/Cirrus.DarwinBridge/Cirrus.DarwinBridge.csproj -c Debug -r osx-arm64 --self-contained -p:_DotSwiftInAutoPublish=true
  ```
- **macOS unit tests**:
  ```bash
  xcodebuild test -project src/darwin/Cirrus/Cirrus.xcodeproj -scheme Cirrus -destination "platform=macOS"
  ```
- **Windows build**: Open `Cirrus.Windows.slnx` in Visual Studio 2026 or build with `dotnet build Cirrus.Windows.slnx`.
  Restore requires the [`NuGet.Config`](NuGet.Config) at the repo root (CommunityToolkit-Labs feed); it is
  already committed, so a plain `dotnet build` works. Do not remove it — the upstream csproj pins two
  prerelease `CommunityToolkit.Labs.*` packages that are unavailable on nuget.org alone.
- **Windows installer packaging**: `scripts/Build-Installer.ps1 -Platform x64|ARM64` produces a self-signed,
  sideloadable MSIX (with publish profiles in `src/windows/Cirrus/Properties/PublishProfiles/`). The
  `build-installers` workflow runs this for both architectures on every push to `main` and uploads ZIPs.
  Keep the signing certificate subject in sync with the `Publisher` in `Package.appxmanifest`; CI generates
  a matching self-signed cert when no `SIGNING_PFX_BASE64` secret is configured.

## How to contribute code
- Fork the repository and create a topic branch from the default branch. Suggested branch names: `feat/<short>`, `fix/<short>`, `docs/<short>`, `chore/<short>`.
- Keep your branch up-to-date with the upstream default branch.
- Keep changes focused and atomic: one PR should address one logical change.

## Pull request guidelines
- Open a PR from your fork/branch and include in the description:
  - What problem you are solving and why
  - How to build and test your change locally
  - Any backwards-incompatible changes
  - Screenshots or recordings for UI changes
- Use conventional commit-style messages where possible (e.g., `feat(playback): add gapless playback`, `fix(darwin-app): resolve window reopen focus`).
- Link related issues in the PR description (e.g., `Fixes #123`).

## Code style & quality
- Follow existing C# and Swift project conventions. Match surrounding code style.
- **C#**: Run static analysis and formatting with `dotnet format` before submitting.
- **Swift (Darwin)**: Follow the configuration in `src/darwin/Cirrus/.swift-format` (e.g., `swift format --configuration src/darwin/Cirrus/.swift-format --in-place --recursive src/darwin/Cirrus/Cirrus`).
- **Rust (`cirrus-rust/`)**: run `cargo fmt` and keep `cargo clippy -- -D warnings` clean; FFI and i18n rules are listed in the `cirrus-rust/` section above.
- Add unit or integration tests for bug fixes and new features when appropriate.
- Ensure all relevant builds and tests pass locally before submitting a PR.

## Branching & commit conventions
- Branch naming suggestions:
  - `feat/<short-description>`
  - `fix/<short-description>`
  - `docs/<short-description>`
  - `chore/<short-description>`
- Commit message format (recommended):
  - `type(scope): short description`
  - Example: `fix(network): handle connection timeout in client`

## Review & merging
- PRs should pass CI (build + tests) to be merged.
- At least one maintainer review is required for non-trivial changes.
- Maintainers may request changes, tests, or additional documentation before merging.

## Large or breaking changes
- For large or breaking changes, open an issue or RFC describing the design before implementing.
- Provide migration instructions and a plan to maintain backward compatibility where feasible.

## Code of conduct
- Be respectful and professional. Harassment, discrimination, or abusive behavior is not tolerated.
- Report violations to the maintainers.

## PR checklist (for contributors)
- [ ] I have read and followed `CONTRIBUTING.md`.
- [ ] I ran the build locally and verified it compiles.
- [ ] I added/updated tests where appropriate and ensured tests pass.
- [ ] I formatted my code according to project conventions.
- [ ] My PR description explains the change, how to test it, and any backward compatibility impacts.

## License note
This repository currently includes a `LICENSE` file. Please read it before contributing. If the license changes (for example, to restrict commercial use), maintainers will update this document and inform contributors; changing a project's license may require contributor consent for previously merged contributions.

---
Thank you for helping improve Cirrus. Your contributions are appreciated!