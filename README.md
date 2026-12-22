# Engine Project Launcher v2.0.2

A Windows x64 project library written in Rust with egui, eframe and wgpu on DirectX 12. The executable contains the artwork and uses the Windows Segoe UI fonts.

## Running the launcher

Download [EngineProjectLauncher.exe](https://github.com/epicman482/EngineProjectLauncher/releases/download/V2.0.2/EngineProjectLauncher.exe) and open it from a writable folder. A DirectX 12 capable Windows installation is required. The original WPF launcher can stay in its existing folder.

The first launch looks for `%LOCALAPPDATA%\EngineProjectLauncher\settings.json` and reads the original cache location. It imports the project, engine and custom plugin JSON files into a separate library. Import does not change the original files or the original startup entry. To import another folder, use **Settings → General → Import library**. Existing items with the same plugin ID and path take precedence.

Rust settings and the default library live in `%LOCALAPPDATA%\EngineProjectLauncherRust`. The launcher keeps one instance per profile and replaces the library file atomically. **Move library** changes the location of `epl-library.json`. Keep a custom cache drive available at startup.

## Startup and animations

The startup animation plays each time the launcher opens. The sidebar slides in, a blue line follows the corner across the header, and the navigation buttons appear in sequence. Returning users land on the dashboard.

On a new profile with no previous library, choose drives or add folders in **Scan for projects** and select **Start scan**. Drives start unchecked. **Not now** opens the dashboard. The prompt stays dismissed on future launches even if the library remains empty.

Click, press Space or press Esc to skip the intro. Esc also dismisses the scan prompt once it is open. **Settings → Appearance → Replay welcome animation** reopens the sequence without resetting the library.

When you return to the library, its menu slides in from the left and cards slide in from the right. The header, shared search controls and scrollbars stay in place. The launcher reads the Windows **Animation effects** preference at startup. With effects off, the scan prompt and page changes appear immediately.

## Using the library

- **Deep Scan (All)** searches selected drives or folders for all registered applications. **Add User Projects** scans one application or defines a custom file extension, thumbnail and optional editor executable. Selecting only the folders that hold projects and editors speeds up discovery.
- The scanner visits each included folder once per scan and can search four volumes concurrently. It skips junctions, symbolic links, generated content and common vendor caches. Changes are staged until completion. Stopping the scan discards the staged results. Favourites, privacy flags, tags, launch history and editor choices follow each project by plugin ID and path.
- The scan card stays at the bottom of the sidebar. It cycles between active drives every four seconds. Use the arrows to check another drive, including queued and completed drives. Each drive has its own folder, project and editor counts. The percentage estimates the share of folder branches searched. Large branches may take longer, and 100% is reserved for completion.
- **Ctrl+F** focuses search. Filters apply immediately. Click the star to favourite a card or the eye to hide its contents. Private projects are excluded from recents and text search. The privacy setting masks the interface. The local JSON remains readable.
- Open a card to view the folder size, tag a project with comma-separated labels, reveal its folder or choose an editor. Ambiguous engine versions require an explicit choice. Unity receives `-projectPath`. Unreal and custom applications receive the project file, with Windows file associations available when no editor is linked. Verify the editor path before confirming launch.
- **Remove from library** changes only the cache. **Move to Recycle Bin** checks for a dedicated Unreal or Unity directory, other indexed projects, protected paths and links. It targets only the individual file for custom projects. It is disabled for engine installations. Cancel any Windows prompt that offers permanent deletion.
- **Settings → Appearance** selects dark or light mode. **Settings → General** controls the separate Windows sign-in entry for this build.

## Updating

**Settings → Updates → Check for updates** requests the [latest stable GitHub release](https://github.com/epicman482/EngineProjectLauncher/releases/latest). Only newer semantic versions are offered. Select **Download** and then **Install and restart**. The launcher verifies the byte count, GitHub-provided SHA-256 digest and embedded Windows product version. The digest checks transfer integrity. The release repository is the source of trust.

The updater keeps the old executable beside the new one as `EngineProjectLauncher.v2.0.2.bak` when upgrading from this build. If necessary, close the app, move the newer executable aside, and rename that backup to `EngineProjectLauncher.exe`. No project data is stored in the executable.

## Development and packaging

Use Rust 1.89 or later with the Windows MSVC toolchain, C++ build tools and Windows SDK resource compiler. The project builds independently of Visual Studio's original launcher solution.

```powershell
cargo run --locked
cargo fmt --all -- --check
cargo clippy --locked --release --all-targets -- -D warnings
cargo test --locked --release
cargo test --locked --release capture_ui -- --ignored
cargo test --locked --release capture_motion -- --ignored
cargo test --locked --release capture_scan_card -- --ignored
cargo test --locked --release live_check -- --ignored --nocapture
.\package.ps1
```

The optional capture tests render synthetic data into `screenshots` through DirectX 12. Set `EPL_CAPTURE_SEQUENCE=1` to have `capture_motion` render the full 50 fps sequence into `target/intro`. The live test contacts the public release API without installing an update. Other tests use temporary libraries, synthetic project trees and disposable binaries.

For a new release, update the version in `Cargo.toml`, refresh `Cargo.lock`, run the tests, and build with `package.ps1`. Attach the resulting standalone `dist\EngineProjectLauncher.exe` to the matching stable release, for example `V2.0.2`. Keep the asset name unchanged and mark that release latest. Packaging does not publish to GitHub.

