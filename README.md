# MortgageOS desktop

An installable mortgage origination and servicing app. The core is Rust, the window is Tauri 2, and the screens are HTML, CSS and JavaScript.

> Use made-up data only. Provider connections are mocks, no money moves, and the seeded rules have not been reviewed by counsel.

## Download

The newest Windows (`.exe`), macOS (`.dmg`) and Linux (`.deb`, `.AppImage`) installers are on the [latest build](https://github.com/DinnuDev/MortgageOS/releases/tag/latest-build) page. Every push to `main` that passes its tests replaces them. They are unsigned, so Windows and macOS warn before opening them.

## Layout

| Folder | What it holds |
| --- | --- |
| `crates/domain` | Pure rules: money, calendars, ratios, stage gates, ledger, servicing. No storage or network. |
| `crates/app` | Commands, permissions, encrypted storage, credential vault, sample data, snapshots. |
| `src-tauri` | The desktop shell. One window and one command, `call`. |
| `ui` | The screens. They show what the core sends and hold no lending logic. |
| `crates/devserver` | Serves the screens to a normal browser for tests. Never shipped. |
| `tests/ui` | Browser tests: every page at three widths, and one loan from application to payoff. |

## Run the tests

```sh
cargo test                                   # rules and end-to-end core tests
cargo run -p mos-devserver &                 # http://127.0.0.1:4870 with sample data
npm install playwright && npx playwright install chromium
node tests/ui/crawl.js && node tests/ui/journey.js
```

`journey.js` changes the sample data, so restart the test server before running it again. The test server handles one browser at a time.

`tests/ui/installed.js` drives an installed copy on Linux through `tauri-driver`. Its first lines say what it needs.

## Build the installer

Install the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your system, then:

```sh
npx @tauri-apps/cli@2 build
```

Installers appear in `target/release/bundle`. `.github/workflows/build.yml` builds Windows, macOS and Linux installers on GitHub.

## Where your data lives

One folder in your user profile (`com.mortgageos.desktop`) with two files: `workspace.db`, encrypted with SQLCipher, and `secrets.vault`, where provider credentials are sealed separately. Both open only with your passphrase. **A lost passphrase can't be recovered.** Back up both files together while the app is closed.
