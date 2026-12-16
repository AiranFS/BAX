# BAX

**English** · [简体中文](README.zh-CN.md)

BAX is a Windows overlay for *Broken Arrow*. It detects matches from your game logs, looks up player profiles and match reports, and keeps a local history of the people you play with. It uses the game's own data services first and supplements them with BATrace.

**Download the latest stable BAX for Windows x64** as an installer or a portable ZIP. Both include the overlay, desktop window, system tray controls, match reminders, player profiles and post-match analysis. [GitHub Releases](https://github.com/JohnJinHM/BAX/releases/latest)

Choose **Settings → Language** to switch between English and Simplified Chinese. BAX starts in your system language and remembers your choice on this computer. The main window, overlay and replay viewer switch together.

## Experimental build

Start at **My record**. Choose your account and date range, then select a day, map, specialization or teammate to open the matching games in **Match history**. The ranked record includes archived reports that identify you as a participant even when your local log is missing. A match counts once by ID. Win rate uses wins and losses only.

Pin a report to compare two matches, or open a timed event in a replay. Events pause ten seconds early; bookmarks return to the saved time. CSV exports the full filtered result including match IDs. Share cards omit identities, IDs and private notes. Use **Settings** to search for Quick setup, Data health or Lightweight mode.

This branch has a separate local Debug build. Exit the existing tray instance first. Debug uses `%LOCALAPPDATA%\BAX-Debug` by default; an explicit `BAX_DATA_DIR` or a portable data folder takes precedence. [Acceptance checklist and sample walkthrough (Chinese)](docs/validation/experimental-checklist.md)

## Features

- **Match detection.** BAX finds the game logs automatically and distinguishes replay playback from reconnecting to a live match in game version 1.3.0. The overlay stays collapsed during anonymous deck selection, shows players as they connect during loading, and groups them by team when the roster arrives.
- **Player ratings.** See both teams' ELO, levels, ranks and ranked records. Cached profiles appear immediately while BAX fetches updates.
- **Player history.** BAX saves profiles, rating changes and match rosters locally, so you can see how often you've played together. Import older logs to include earlier encounters.
- **Match replay.** Open a `.replay.zip` file from the Match replay tab, or download and play a match from its report. Opening a replay from a player's profile uses that player's perspective.
- **Match clock.** BAX estimates when combat begins. In the matches checked, its estimate was within two seconds of the match report. You can also calibrate the clock against the game screen.
- **In-game overlay.** A compact status bar sits below the lobby ready status in the game menu. The roster stays on the same side from the waiting room through loading (top right by default). The matchup sits beside the game's scoreboard (expand for the clock and reminders), and the post-match summary opens upward from the bottom right. Placement uses the game window size without screen capture. Unlock and drag the header to move each layout separately. Under **Settings → Overlay**, choose menu and roster positions, adjust scale by phase, reset positions or switch to the free sidebar. Lock the overlay to pass mouse input through to the game.
- **Timed reminders.** Set reminders relative to the start of combat. Each one chimes and flashes once per match.
- **Player lookup.** Search BATrace by nickname, in-game ID or Steam64 ID. Opening a result saves the profile and refreshes the player's latest 20 match reports. For players discovered in logs, BAX prompts before the first match-history lookup. Star players, write notes and review their rating history and play styles. You can adjust the radar chart benchmarks in Settings. [How BAX calculates player statistics](docs/reference/battle-analytics.md)
- **Specializations.** Check each player's specialization after a match or see how often they used each one across archived reports. Specialization and aircraft predictions reuse the same opponent history. BAX fetches up to 25 missing reports from the game's STB service per match. [How specialization counts work](docs/reference/player-specializations.md)
- **Aircraft predictions.** Turn on **Show experimental features** in Settings, then enable **Player information → Overlay → Aircraft predictions** for an opening-wave forecast during deployment, followed by likely later aircraft, loadouts and their approximate odds. R-37 and AIM-174 are marked. The estimated full-match nuclear load stays visible, and the overlay stays expanded. Each aircraft shows up to two named weapon icons with counts. Anti-radiation weapons are orange; hover or click for the full loadout. Game-window capture, the top scoreboard, live battle alerts and friendly cooldown timers are temporarily disabled. Post-match rating display has a separate overlay setting.
- **Custom and PvE matches.** Rosters show the actual number of players on each team and list spectators. [Match mode detection](docs/reference/match-modes.md)
- **Updates.** The installed edition downloads signed updates in the background by default. Once the game has closed, exiting BAX installs the update. Settings also lets you turn off automatic updates or update and restart immediately. [Release guide](docs/guides/releases.md)
- **Post-match analysis.** Compare teams, chart cumulative net deployment and losses, and inspect unit lifetimes and deployment waves. Drill down to individual models in the deployment and supply treemaps, or see how much supply each teammate provided to or drew from others.
- **Desktop and tray controls.** Use the main window for detailed player profiles, reminders, clock calibration and settings. The tray menu and global shortcuts control the overlay. By default, **Ctrl+Alt+B** shows or hides it and **Ctrl+Alt+L** locks or unlocks it.
- **Appearance.** Choose **Broken Arrow** (default), **Classic**, **Thermal**, **Orbital**, **Mission Briefing** or **Signal Frame**. Adjust colors, font size, spacing and overlay width. Drag the overlay to snap it to a screen edge. The main window remembers its size and position.
- **Data source status.** Check each service's availability, response time and last check time in Settings.

For the rules behind the single-character player badges and the use of historical STB match reports, see [ADR-0016](docs/adr/0016-player-labels-and-stb-history.md).

## Data sources

| Source | What BAX uses it for |
|---|---|
| Local GameLogs | Detect matches, phases, confirmed rosters, your team and the end of a match |
| `api.brokenarrowgame.tech` | Look up known player IDs, recent match IDs and some career statistics |
| `s3.brokenarrowgame.tech` | Retrieve full reports with results, player statistics and unit loadouts, including missing reports for past opponents |
| [BATrace](https://bot.batrace.top/) | Look up community tags, search by nickname and browse the unit and specialization catalogs |

BAX combines fields from these sources locally, reuses cached results and merges duplicate requests. Each service has its own rate limiting and retry backoff. A failed request leaves existing profiles and archived reports intact. During loading, a numeric player ID lets BAX fetch the profile early. If the log has only a nickname, the overlay displays that name.

Player profiles and ranked and custom match reports have been verified. Some career totals still require a supplementary source. PvE report coverage, official quotas and service guarantees remain unconfirmed. Open **Settings → Data sources → Check data sources** for current results. [Field mapping and caching](docs/reference/batrace-api.md) · [Verified samples and limitations](docs/validation/upstream-api-compatibility.md)

## Technology

BAX targets Windows. It uses Rust for the backend, SQLite for local storage, Tauri for the desktop shell, and Vue 3 with TypeScript for the frontend. [Desktop stack](docs/adr/0001-desktop-stack.md) · [Frontend stack](docs/adr/0006-frontend-stack.md)

## Run from source

Install Rust 1.88 or later, the MSVC build tools and Node.js 22.12 or later. [Development guide](docs/guides/development.md)

```powershell
pwsh -File scripts/build.ps1 -Mode Dev
cargo build --release -p bax-cli
.\target\release\bax.exe logs import   # Optional: include encounters from older logs
.\target\debug\bax-app.exe              # Launch the desktop app in the system tray
```

For a terminal view of the match, run `.\target\release\bax.exe run`.

Use **Settings → Data** to open your data folder, export a single `.db` file or restore a trusted backup on another computer. Backups contain player profiles, notes, matches, reports and settings. Restoring restarts BAX and replaces the full database after saving the current one as `bax-before-import-*.db`.

**Change storage location** copies the database to an empty folder and restarts BAX. The original folder, replay files, caches and diagnostic logs stay in place. Keep `storage-path.json` in the original folder. If the new drive is offline, reconnect it before starting BAX.

By default, the installed edition stores its data in `%LOCALAPPDATA%\BAX`. The portable edition uses the `data` folder beside the executable whether you launch it directly or use the launcher script. To move a portable installation, exit BAX and copy the entire `data` folder beside the new executable, or point `BAX_DATA_DIR` to the folder. Before upgrading an existing database, BAX creates a versioned backup such as `bax.db.v7.bak` in its data folder. Use the matching backup if you return to an older version.

## Build for Windows

```powershell
pwsh -File scripts/build.ps1 -Mode Dev       # Standalone debug executable
pwsh -File scripts/build.ps1 -Mode Portable  # Portable ZIP
pwsh -File scripts/build.ps1 -Mode Installer # NSIS installer
```

For build dependencies, output paths and incremental builds, see the [packaging guide](docs/guides/packaging.md).

## Documentation

The detailed project guides are in Simplified Chinese.

| Document | Contents |
|---|---|
| [Project plan](docs/planning/project-plan.md) | Scope, data sources, technical approach and development order |
| [Architecture overview](docs/architecture/overview.md) | Modules, data flow and repository layout |
| [Architecture decision records](docs/adr/README.md) | Key decisions and their rationale |
| [Validation notes](docs/validation/README.md) | Progress and findings from five feasibility checks |
| [Development guide](docs/guides/development.md) | Setup, builds, tests and the command-line tools |
| [Documentation index](docs/README.md) | Where documents live, how to write them and when to update them |
| [Contributing](CONTRIBUTING.md) | Branches, commits and versioning |

## Acknowledgments

- [零壹ZERONE](https://space.bilibili.com/501523106) created BA-ELO-Overlay, the starting point for BAX's log detection, player lookup and overlay.
- [BATrace](https://bot.batrace.top/) provided the profiles, reports and unit catalog used in early validation and continues to supply community data.
- [VRCX](https://github.com/vrcx-team/VRCX) inspired the way BAX organizes player profiles, notes and encounter history.

## License and attribution

BAX is distributed under the [MIT License](LICENSE). It reimplements the MIT-licensed BA-ELO-Overlay prototype with the original author's permission. For the prototype, game assets and font credits, see [NOTICE.md](NOTICE.md).
