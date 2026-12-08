<div align="center">

<img src="design/logos/08-heatmap.svg" alt="chronotile" width="96" height="96">

# Chronotile

**Local usage analytics for [opencode](https://opencode.ai) — cost, tokens, models, agents, tools, skills, and sessions, tiled by day.**

<img alt="tauri 2" src="https://img.shields.io/badge/tauri-2.x-24C8D8?logo=tauri&logoColor=white">
<img alt="react 19" src="https://img.shields.io/badge/react-19-087EA4?logo=react&logoColor=white">
<img alt="rust backend" src="https://img.shields.io/badge/backend-rust-B7410E?logo=rust&logoColor=white">
<img alt="shadcn/ui" src="https://img.shields.io/badge/ui-shadcn%2Fui-101014">
<img alt="license MIT" src="https://img.shields.io/badge/license-MIT-blue">

<img src="design/screenshot.png" alt="Chronotile overview with demo data: stat cards, daily cost and token charts, and a full-year spend heatmap" width="800">

</div>

---

## Why Chronotile?

opencode records every session, message, token, and tool call, and then never shows you any of it.
How much did this month cost? Which model burns the budget? Which project eats the tokens? What
does your agent actually *do* all day? OpenCode already knows. Chronotile turns it into a
dashboard.

> [!IMPORTANT]
> **2.0 is a breaking release.** Chronotile 1.x read OpenCode v1 databases. Chronotile 2 works only
> with **OpenCode v2**, over its HTTP API. OpenCode v2 migrates your v1 history itself, so nothing
> is lost on that side.

- 📊 **Every stat that matters**: spend, tokens (including reasoning and cache), models, agents,
  tools, skills, projects, sessions, errors, all filterable by project and time range.
- ⚡ **Instant on large histories**: an incremental rollup cache answers every query in
  milliseconds, and live events keep it current.
- 💸 **The cost OpenCode recorded**: OpenCode records a cost for every message, subscription and
  OAuth-plan traffic included. Chronotile shows that number. There's no price catalog and no
  estimate.
- 🔒 **Local, with nothing sensitive on disk**: Chronotile talks to your OpenCode services over
  HTTP on your own machine. Its cache holds only aggregates (ids, names, file paths, error types,
  numbers). No conversation content, titles, or transcripts are written to disk. The only other
  network request is the [update check](#data--privacy).

Chronotile is a native desktop app (Tauri 2, Rust backend, React + shadcn/ui frontend). It
auto-detects your default OpenCode service and any [ocp](https://github.com/xterr/ocp) profiles,
and lets you add more by hand: a registration file, or a remote service with URL and password.
A service that isn't running shows as offline. Chronotile never starts one.

## Features

- **Overview**: total cost, token breakdown, cache-hit rate, what prompt caching saved you, how
  each figure compares with the previous period, and a GitHub-style full-year calendar heatmap of
  daily spend or token intensity, with the selected range highlighted and the rest dimmed.
- **Per-model stats**: cost share, daily stacked trends, step/session counts, and median (p50)
  output tokens-per-second and time to first token, measured from your own traffic. Each row
  expands into its individual variants (reasoning effort and friends), each with its own timings;
  the provider is shown as a `provider/model` label.
- **Agent & tool analytics**: which agents spend the money and how fast they answer (agents have
  stable ids, so there's nothing to merge); per-tool call counts, error rates, p50/p95 durations,
  and calls repeated with identical arguments inside one session.
- **Skills**: how often each skill is loaded, split between loaded by an agent and attached by
  you, with the sessions, projects, and first/last use behind each one.
- **Projects & files**: spend and activity per project, with project icons, plus the individual
  files the agent read, edited and wrote most.
- **Live session browser with transcripts**: search by title, expand any session into its subagent
  children, then read the conversation: messages, tool calls with durations, reasoning, shell
  commands, skills, compactions, and errors. Lists and transcripts load live from the API, so
  they're never stored.
- **Reliability**: errors by type, retries, compactions (failures included), turn outcomes
  (succeeded, failed, interrupted), and context-window pressure.
- **Project filter & time ranges**: a searchable project picker and 7d / 30d / 90d / MTD / All
  ranges, persisted across restarts.
- **Multiple services**: the default service and ocp profiles are detected automatically, shown
  with live status, and combined into one view. Add or remove manual entries, switch which
  services count with one click, or rebuild a service's cache on demand.
- **In-app updates** — a silent check at launch prompts you only when a new version exists; trigger
  it yourself from the app menu's **Check for Updates…** or **Settings → Updates**, and install with
  one click. The launch check can be disabled in **Settings → Preferences**.
- **Native polish** — light/dark/system theme with a matching macOS title bar, collapsible icon
  sidebar, and a fixed, no-overscroll shell.

## Install

Grab a build from the [latest release](https://github.com/xterr/chronotile/releases/latest):

| Platform | Artifact |
| --- | --- |
| macOS (Apple Silicon + Intel) | `_macos_universal.dmg` |
| Windows | `_windows_x64-setup.exe` (installer) or `_windows_x64.msi` |
| Linux | `_linux_x86_64.AppImage`, `_linux_amd64.deb`, or `_linux_x86_64.rpm` |

> [!IMPORTANT]
> macOS builds are **not signed or notarized**, so Gatekeeper blocks the first launch. Allow it
> once under **System Settings → Privacy & Security → Open Anyway**, or run
> `xattr -dr com.apple.quarantine /Applications/Chronotile.app`. Right-click → **Open** no longer
> works for unsigned apps on macOS 15 (Sequoia) and later.

Chronotile 2 requires OpenCode v2. 1.x users receive 2.0 through the in-app updater.

### Build from source

```sh
git clone git@github.com:xterr/chronotile.git
cd chronotile
yarn install
yarn tauri build
```

The bundled app lands in `src-tauri/target/release/bundle/` — `.app`/`.dmg` on macOS,
NSIS installer and `.msi` on Windows, `.deb`/`.rpm`/`.AppImage` on Linux.

**Prerequisites:** [Rust](https://rustup.rs) (stable), Node.js ≥ 20 with
[corepack](https://nodejs.org/api/corepack.html) enabled (Chronotile uses Yarn 4), and the
[Tauri platform dependencies](https://v2.tauri.app/start/prerequisites/) for your OS.

## Quick start

1. Start OpenCode v2, then launch Chronotile. It finds services through their registration files
   and syncs their history in the background on first run:
   - the default service: `~/.local/state/opencode/service.json`, plus
     `$XDG_STATE_HOME/opencode/service.json` when that points somewhere else;
   - every [ocp](https://github.com/xterr/ocp) profile:
     `~/.config/ocp/profiles/*/data/state/opencode/service.json` (and the same under
     `$XDG_CONFIG_HOME/ocp`).
2. Add more under **Settings → OpenCode services**: pick a registration file, or add a remote
   service with its URL and password. Services that aren't running show as offline and keep their
   synced history.
3. Pick a project, a time range and the services to include in the top bar; every page follows.
4. Data updates live from OpenCode's event stream, with a 5-minute fallback sync. **Sync now**
   (the refresh button in the top bar) forces one; its menu also rebuilds a single service.

## How it works

Chronotile talks to OpenCode over its HTTP API and keeps a small local cache of aggregates. The
dashboard reads only from that cache:

| What | Where | Notes |
| --- | --- | --- |
| OpenCode services | local registration files or remote URLs | queried over HTTP with the service password; Chronotile never starts one |
| aggregate cache | `~/Library/Application Support/design.xterr.chronotile/cache-v2.db` | ids, model/agent/tool/skill names, file paths, error types and numbers. **No conversation content.** About 8 MB for ~360 sessions across three services in testing |
| manual services | `.../design.xterr.chronotile/services.json` | manually added registration files and remote services |
| refresh | live events + every 5 min + manual | only sessions that changed are re-read |

Each session syncs on its own. When a session changes, Chronotile refetches its messages, folds
them in memory into aggregates, and replaces that session's rows in one transaction. Message
payloads are streamed through memory and dropped, never written. Re-syncing a session can't double
count, because its old rows are swapped out rather than added to. Deletions are reconciled: cached
sessions that no longer exist in OpenCode are removed.

Cost is whatever OpenCode recorded for each message. Chronotile doesn't price anything itself.
Its totals match OpenCode's own `/api/experimental/session/stats` on steps, cost, tokens, prompts
and per-tool outcomes; compaction spend is shown on top, since it's real spend that endpoint leaves
out. The session browser and transcripts aren't cached at all; they load live from the API each
time you open them.

## Pages

| Page | What it shows |
| --- | --- |
| **Overview** | Stat cards with period-over-period change, cache savings, daily cost, daily token mix, full-year heatmap |
| **Activity** | Steps & sessions per day, working-hours punch card |
| **Models** | Cost share donut, stacked daily cost, per-model table with p50 tok/s and p50 time to first token, expandable per variant |
| **Agents** | The same breakdown keyed by agent, with p50 tok/s and time to first token per agent |
| **Tools** | Call counts, error rates, p50/p95 durations, and calls repeated with identical arguments |
| **Skills** | Loads per skill split into loaded-by-agent vs. attached-by-user, with sessions and projects |
| **Projects** | Spend per project, with project icons |
| **Files** | The files touched most, split into reads, edits and writes |
| **Sessions** | Median / p95 / peak session cost, plus a live, searchable session browser with subagent children and a transcript view |
| **Reliability** | Errors by type *and message*, retries, compactions (failures included), turn outcomes, context-window pressure |
| **Settings** | OpenCode services, theme, preferences, updates |

<table>
  <tr>
    <td><img src="design/screenshots/models.png" alt="Models page: cost share, daily cost by model, and a table with one model expanded into its variants"></td>
    <td><img src="design/screenshots/sessions.png" alt="Sessions page: session cost stats and the live session browser with one session's subagents expanded"></td>
  </tr>
  <tr>
    <td><img src="design/screenshots/transcript.png" alt="A session transcript: the prompt, assistant steps with tool calls and durations, and the turn outcome"></td>
    <td><img src="design/screenshots/reliability.png" alt="Reliability page: error and compaction counts, error breakdown, turn outcomes, and context-window pressure"></td>
  </tr>
</table>

Screenshots use invented demo data.

## Data & privacy

Everything stays on your machine. Chronotile only issues read requests to your OpenCode services
and writes only to its own application directory:

```
~/Library/Application Support/design.xterr.chronotile/   # macOS
~/.config|~/.local/share/design.xterr.chronotile/        # Linux
%APPDATA%\design.xterr.chronotile\                       # Windows
├── services.json   # manually added services (0600; remote passwords are stored here)
└── cache-v2.db     # aggregate-only cache (safe to delete; rebuilds)
```

The cache holds ids, model/agent/tool/skill names, file paths, error types, and numbers. No message
text, tool input or output, reasoning, session titles, or transcripts are written to disk. The
first launch of 2.0 also cleans up the 1.x cache and settings files.

No telemetry, no accounts, no analytics. The only network traffic is to the OpenCode services on
your machine (or the ones you configured) and one optional request:

| Request | What it asks for | What it sends | When | Turn it off |
| --- | --- | --- | --- | --- |
| Update check | `releases/latest/download/latest.json` from GitHub | nothing but the request | once at launch, silent unless an update exists, plus **Check for Updates…** | **Settings → Preferences** |

A remote service's password is saved in `services.json` in the app config directory, with `0600`
permissions on macOS and Linux. Turn the launch update check off and the only traffic left is to
your OpenCode services (plus an update check if you trigger one yourself).

## Development

```sh
yarn install
yarn tauri dev       # runs vite + the tauri shell with hot reload
```

Quality gates:

```sh
yarn lint                                                                 # eslint
yarn build                                                                # tsc -b + vite production build
cargo fmt --check --manifest-path src-tauri/Cargo.toml                    # rust formatting
cargo clippy --all-targets --manifest-path src-tauri/Cargo.toml -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml                           # unit tests
```

A few ignored tests sync real services and compare the reads against OpenCode's own numbers. They
need running OpenCode v2 services in [ocp](https://github.com/xterr/ocp) profiles, named with
`CHRONOTILE_SMOKE_PROFILE` and `CHRONOTILE_VERIFY_PROFILES` (defaults: `personal`, and
`personal,work`); see the module docs in `src-tauri/src/sync/`. Run them with
`cargo test --manifest-path src-tauri/Cargo.toml -- --ignored --nocapture`.

The frontend lives in `src/` (React 19, Tailwind 4, shadcn/ui, Recharts, TanStack Query); the backend in
`src-tauri/src/` — `api/` and `sync/` talk to OpenCode, `cache/` holds the aggregate cache and read
layer. Logo proposals and brand assets live in `design/`.

## Releasing

The git tag is the single source of truth. To cut a release:

```sh
git tag 2.0.0            # exact version, no v prefix
git push origin 2.0.0
```

Pushing the tag triggers [`release.yml`](.github/workflows/release.yml): it stamps the tag's version
into `tauri.conf.json`, `package.json`, and the Cargo manifests, builds on macOS (universal —
Apple Silicon + Intel), Windows, and Linux in parallel, generates release notes from the
conventional-commit history with [git-cliff](https://git-cliff.org), and publishes a GitHub Release
with every artifact attached: `.dmg`, `-setup.exe`, `.msi`, `.AppImage`, `.deb`, and `.rpm`. After a
successful release, a follow-up job commits the version bumps and the regenerated `CHANGELOG.md`
back to `main` — no manual version editing anywhere.

Builds are [signed and notarized](https://v2.tauri.app/distribute/sign/macos/) automatically when
the repository has the following secrets: `APPLE_CERTIFICATE` (base64 `.p12` with a *Developer ID
Application* identity), `APPLE_CERTIFICATE_PASSWORD`, and — for notarization — `APPLE_ID`,
`APPLE_PASSWORD` (app-specific password), and `APPLE_TEAM_ID`. These are **not** currently
configured, so published macOS builds ship unsigned (ad-hoc signature only) and Gatekeeper blocks
them on first launch.

In-app updates ship alongside the release when the `TAURI_SIGNING_PRIVATE_KEY` secret (and
`TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, if the key has one) is configured: the workflow then also
builds [updater artifacts](https://v2.tauri.app/plugin/updater/) (`.app.tar.gz` plus `.sig`
signatures for the NSIS, MSI, and AppImage bundles) and publishes a `latest.json` manifest that the
app's **Settings → Updates** check reads. Generate the keypair once with
`yarn tauri signer generate -w ~/.tauri/chronotile.key`; the matching public key lives in
`tauri.conf.json`. Updates apply in place on macOS (universal), Windows (NSIS/MSI), and Linux
(AppImage only — `.deb`/`.rpm` installs update through the package manager).

## Uninstall

```sh
rm -rf /Applications/Chronotile.app                                    # the app
rm -rf ~/Library/Application\ Support/design.xterr.chronotile          # cache + manual services
```

OpenCode and its data are never touched.

## License

[MIT](LICENSE) © xterr
