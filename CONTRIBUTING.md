# Contributing to WinLaunch

A missing app, an unexpected search result or a confusing setup step is a useful contribution. [Search existing issues](https://github.com/boroe0208/winlaunch/issues) or [open a report](https://github.com/boroe0208/winlaunch/issues/new/choose). For a possible vulnerability, use the [private reporting process](SECURITY.md).

## Find a starting point

- **Search** — Add a small example to the tests in [src/search.rs](src/search.rs). Use fictional app names and aliases to show what should rank first.
- **App discovery** — [src/platform/applications.rs](src/platform/applications.rs) reads Windows app sources and merges duplicates. A missing app report helps most when it names the source, such as the Start menu or a configured folder.
- **Keyboard and appearance** — [src/ui](src/ui) handles editing, input, results and settings. [src/app.rs](src/app.rs) creates the reusable window.
- **Windows integration** — [src/platform](src/platform) handles hotkeys, placement, icons and Shell activation.
- **Documentation** — GitHub Pages includes [README.md](README.md) directly. Use absolute GitHub links for repository files in the README so they also work on the site.

Small fixes can go straight to a pull request. For a new feature or dependency, consider opening an issue first. Explain what someone wants to do from the keyboard and how the change affects startup, idle work or local data.

## Build and test

Fork the repository, clone your fork and create a branch. On Windows 10 or 11 x64, install the [Rust stable MSVC toolchain](https://rustup.rs/) and [Visual Studio Build Tools](https://visualstudio.microsoft.com/downloads/#build-tools-for-visual-studio-2022) with Desktop development with C++ and a Windows SDK. GPUI uses the SDK's `fxc.exe` to compile Direct3D shaders.

Run these checks in Developer PowerShell from the repository root. The [Windows workflow](.github/workflows/windows.yml) runs the same checks on pull requests.

```powershell
cargo +stable fmt --all -- --check
cargo +stable clippy --release --locked --all-targets -- -D warnings
cargo +stable test --release --locked
cargo +stable build --release --locked
```

If you use WSL, run Windows Cargo from a checkout on the Windows filesystem. A cross-build alone cannot verify the UI. The ignored inventory test prints local paths. Keep that output private.

For changes to the launcher, quit any running copy with **Alt+Space**, then **Ctrl+Q**. Otherwise the single-instance check can silently close the build you want to test. Run `.\target\release\winlaunch.exe` and check the behavior you changed.

- **Hotkeys and focus** — Open with Alt+Space, type immediately, dismiss with Esc, reopen and click away. Check that the query clears.
- **Results** — Search for an installed app, move with the arrow keys and press Enter. Confirm the intended app opens and the launcher hides.
- **Settings** — Open with Ctrl+Comma, change a value and cancel with Esc. Then save with Enter and check that the value survives a restart.

## Send a pull request

Describe what changed and how you checked it. Mention any Windows behavior you could not test. For performance work, include comparable release measurements and the workload. The [search benchmark](README.md#search-performance) uses synthetic data.

Keep screenshots and examples free of personal paths, installed app inventories and private queries. Follow our [code of conduct](CODE_OF_CONDUCT.md). Contributions are provided under the same [MIT license](LICENSE) as WinLaunch.
