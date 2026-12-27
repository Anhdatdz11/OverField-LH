<div align="center">

<img src="docs/readme-assets/mascot-wave.gif" width="112" alt="Project mascot waving hello">

# OverField-LH

### Independent server runtime for OverField CN `1.1.12.0`

**Preserving a world, one system at a time.**

[Tiếng Việt](README.md) &nbsp;·&nbsp; **English**

[![Milestone: W6.0.2](https://img.shields.io/badge/Milestone-W6.0.2-238636?style=flat-square)](CHANGELOG.md)
[![Rust: 1.98.1](https://img.shields.io/badge/Rust-1.98.1-CE422B?style=flat-square&logo=rust&logoColor=white)](rust-toolchain.toml)
[![Edition: 2024](https://img.shields.io/badge/Edition-2024-238636?style=flat-square)](Cargo.toml)
![SQLite: v3 schema](https://img.shields.io/badge/SQLite-v3%20schema-2776A8?style=flat-square&logo=sqlite&logoColor=white)
[![Transport: loopback only](https://img.shields.io/badge/Transport-loopback%20only-238636?style=flat-square)](#architecture)
[![License: Apache-2.0](https://img.shields.io/badge/License-Apache--2.0-blue?style=flat-square)](LICENSE)

[Developer Quick Start](#quick-start) &nbsp;·&nbsp;
[Architecture](#architecture) &nbsp;·&nbsp;
[Documentation](#documentation) &nbsp;·&nbsp;
[Changelog](CHANGELOG.md) &nbsp;·&nbsp;
[Provenance](NOTICE.md)

[![Aiorila-LHLauncher · Download launcher](https://img.shields.io/badge/Aiorila--LHLauncher-Download%20launcher-238636?style=for-the-badge)](https://github.com/Anhdatdz11/Aiorila-LHLauncher/releases)

<a href="https://github.com/Anhdatdz11/Aiorila-LHLauncher">
  <img src="docs/readme-assets/launcher-home.webp" width="100%" alt="Aiorila-LHLauncher preview — open the launcher repository">
</a>

**[Aiorila-LHLauncher →](https://github.com/Anhdatdz11/Aiorila-LHLauncher)** — the launcher for players, now in Beta Test for Windows.

Download the installer from [GitHub Releases](https://github.com/Anhdatdz11/Aiorila-LHLauncher/releases/latest).

---

<img src="docs/readme-assets/christmas-key-visual.webp" width="100%" alt="OverField Christmas promotional illustration">

<sub>Happy holidays from the OverField-LH project. · Seasonal OverField promotional artwork; see <a href="docs/readme-assets/ARTWORK.md">artwork credits</a>.</sub>

</div>

## Overview

OverField-LH is a Rust server runtime designed to preserve the local play experience and player state of a specific OverField client version. It combines a protobuf protocol, typed domain rules, catalog-backed validation and SQLite persistence behind a loopback-only TCP transport.

<table>
  <tr>
    <td width="50%" valign="top">
      <strong>Independent Rust core</strong><br>
      Eight workspace crates, Rust Edition 2024, and <code>#![forbid(unsafe_code)]</code>.
    </td>
    <td width="50%" valign="top">
      <strong>Two paths, one runtime</strong><br>
      New accounts start in the guide space; imported saves keep the progress they have.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <strong>Preserved player state</strong><br>
      SQLite v3 schema, WAL-safe snapshots, typed UID rules and recovery of legacy <code>v2</code> data.
    </td>
    <td valign="top">
      <strong>Local-first transport</strong><br>
      Loopback TCP framing, session handling, packet-size guards and local authentication.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <strong>Catalog-backed gameplay</strong><br>
      Verified CN catalog, gameplay domains, onboarding, progression, and dungeon/chest logic.
    </td>
    <td valign="top">
      <strong>Reproducible validation</strong><br>
      Offline synthetic tests, opt-in checks against a catalog and saves, and pinned dependencies.
    </td>
  </tr>
</table>

## Current milestone

**`W6.0.2` · December 28, 2026**

- **Playing past the daily reset** (05:00 in China, 04:00 in Vietnam) no longer shows "Game version updated" and returns you to the login screen.

**`W6.0.1` · December 28, 2026**

A small patch for `W6.0.0`:

- **Logging in after more than 10 minutes** starts on the Rota plaza, following the limit in the game's data. Coming back sooner, or after a lost connection, still returns to the same place.
- **Catching creatures** can now fail. The less health a creature has, the easier it is to catch. The odds depend on the catcher and are this project's own, because the game does not state them.
- **Dismantling gold gear** returns its top chip in 5% of cases, as the game's data says.

**`W6.0.0` · December 27, 2026**

A renewed core. The `W5.x.x` versions brought the game back to a playable state; this one writes many of their rules again from the game's own data and fixes what came to light on the way:

- **Training dungeons:** each run rolls the number of pieces, then the quality and level of each one. Only the gear and qualities the game shows can drop; the odds are this project's own, because the game does not state them.
- **Training dungeon materials** follow the amounts the game shows. Energy drinks follow the amounts players recorded on the wiki, far more than before.
- **Weapons that must have been owned before** now drop in training dungeons, even if the old one was dismantled.
- **3x runs** give three unrelated rewards instead of repeating the first.
- **Progress counts:** newcomer event tasks, star tree tasks and the achievements of each character. Many of them used to stay at 0.
- **Food has an effect**, and **expeditions can find rifts**. Neither worked before.
- **Gift bags** give everything their description lists. Many gave only part of it or could not be opened.
- **Strengthening gear** no longer inflates its stats.
- **New accounts:** starting items, the order in which features unlock and the guide space chests follow the game's data.
- **Closing the game inside a dungeon** no longer removes gates and chests from the map. Saves that are already stuck recover with the next login.

Existing saves keep everything they own. Strengthened gear returns to its real stats, so a character may be weaker than before.

> [!NOTE]
> Parts of the earlier `W5.x.x` versions had provenance problems. In the early stage, backend work done by AI agents was not reviewed closely enough, and the agents used reference material from outside the project on their own. Those parts had not fully followed a clean-room process and risked falling under the licenses of other projects. The project owner found this in a later review, and `W6.0.0` implements those parts again and moves the project towards a clean-room process.
>
> This is a game preservation project, so "clean room" is defined here in that sense: following the original game as closely as possible, without using code from other server projects and without learning from them.
>
> **Note:** "as closely as possible" means within the project owner's ability. It is not a guarantee that the original experience is restored 100% in the literal sense.

**`W5.2.0` · December 26, 2026**

A large correction of the game rules, so that rewards and skills are closer to the original:

- **Life skills:** proficiency comes from the quests of each level, and skills do what their description says.
- **Fishing:** casts cost energy, fish vary in size, and some species only bite by day or by night.
- **Rewards:** dismantling, training dungeons, expeditions, chests and supply boxes follow the game's own tables.
- **Collection book:** putting furniture and utensils together uses up fragments as in the original; books and documents leave the map once picked up.
- **Faster login** for saves with many posters.

**`W5.1.0` · December 24, 2026**

The first large update after `W5.0-BetaTest-1.0`. It corrects rewards, progress and saved state.

- **Rewards:** events, quests and area level ups only pay once the task is finished, and a request sent twice is not counted twice.
- **Progress:** items you received still count after you spend them, and missed sign-in rewards can be claimed for the days you logged in.
- **Garden:** a piece you lift no longer disappears, furniture counts are right, and the decoration limit grows with the skill.
- **Bag and collection:** inscriptions work, furniture can be claimed with fragments, and documents pay their reading reward.
- **Now saved:** the wish list, the preferred channel and dye slots.

> [!WARNING]
> A save opened with `W5.1.0` or later can no longer be opened with `W5.0-BetaTest-1.0`. Keep a copy if you may want to go back. Launcher 1.1.0 makes one before it updates.

> [!IMPORTANT]
> The project is still in beta and does not fully match the original server. Some achievement groups and friend features are still missing. The changelog has the full list.

[Read the milestone details →](CHANGELOG.md)

### Beta feedback

Players report bugs and send suggestions inside the launcher, using the feedback button on the toolbar.

<p align="center">
  <img src="docs/readme-assets/launcher-feedback.webp" width="100%" alt="Beta test feedback interface preview">
</p>

<details>
<summary>Where to find the feedback button in the launcher</summary>

<img src="docs/readme-assets/feedback-tutorial.gif" width="100%" alt="Launcher toolbar and beta feedback entry point">

</details>

## Architecture

```mermaid
flowchart TD
    C["OverField CN 1.1.12.0 client"]
    N["lh-net · TCP framing & sessions"]
    S["lh-server · runtime"]
    A["lh-application · command handlers"]
    O{"Onboarding origin"}
    P["New account"]
    F["Imported save"]
    D["lh-domain · gameplay rules"]
    K["lh-catalog · verified local data"]
    DB["lh-store-sqlite · player state"]

    C -->|"Loopback TCP"| N --> S --> A --> O
    O -->|"new_day0"| P
    O -->|"other / no origin"| F
    P --> D
    F --> D
    A -.-> K
    A -.-> DB

    classDef primary fill:#163d2d,stroke:#31966a,color:#ffffff;
    class P,F primary;
```

<sub>Conceptual runtime and policy flow; shared types and protobuf bindings support the relevant layers. The full crate layout is listed below.</sub>

<details>
<summary><strong>Workspace structure · 8 crates</strong></summary>

| Crate | Responsibility |
| :--- | :--- |
| [`lh-types`](crates/lh-types) | Shared typed IDs, UID allocation tiers and core value types |
| [`lh-proto`](crates/lh-proto) | Protobuf wire definitions and command registry bindings in [`proto/`](proto/) |
| [`lh-catalog`](crates/lh-catalog) | Compiled CN `1.1.12.0` catalog loader, SHA-256 manifest verification and typed lookups |
| [`lh-domain`](crates/lh-domain) | Pure gameplay models and validation rules for combat, economy, exploration, fashion, gacha, life skills, progression, scenes, settlement and world clock |
| [`lh-application`](crates/lh-application) | Command handlers, hybrid policy engine, onboarding, progress, settlement, dungeons and chests |
| [`lh-store-sqlite`](crates/lh-store-sqlite) | SQLite v3 persistence, WAL-safe snapshots and migrations `0001..0035` |
| [`lh-net`](crates/lh-net) | TCP framing codec, session transport and packet-size guards |
| [`lh-server`](crates/lh-server) | Executable server, TCP and control endpoints, CLI tools and integration tests |

</details>

## Quick Start

The steps below are for developers working directly with the Rust server runtime. For launcher installation instructions, see [Aiorila-LHLauncher](https://github.com/Anhdatdz11/Aiorila-LHLauncher).

### 1. Prerequisites

- **Rust toolchain `1.98.1`**, pinned in [`rust-toolchain.toml`](rust-toolchain.toml), with `rustfmt` and `clippy`.
- A locally supplied, compiled **CN `1.1.12.0` catalog**. Game runtime data is not distributed with this repository.

### 2. Build

```powershell
cargo build --release --bin lh-server
```

For a locked, offline build, with dependencies already cached:

```powershell
cargo build --release --locked --offline --bin lh-server
```

On Windows, the executable is at `target\release\lh-server.exe`. The examples below use `lh-server` as the command name; invoke the executable directly or add it to your PATH.

### 3. Verify the catalog

```powershell
lh-server catalog-smoke <PATH_TO_CN_CATALOG>
```

### 4. Prepare an account and verify boot readiness

```powershell
# Initialize an empty Day-0 account slot
lh-server init-account-slot --db <PATH_TO_DB> --catalog <PATH_TO_CN_CATALOG> --player-id <PLAYER_ID> --sdk-uid <SDK_UID> --name <PLAYER_NAME>

# Verify an existing player label
lh-server check-boot --db <PATH_TO_DB> --catalog <PATH_TO_CN_CATALOG> --player-label <PLAYER_LABEL>
```

### 5. Start the local server

```powershell
$env:LH_LOGIN_TOKEN = "<LOCAL_LOGIN_TOKEN>"
lh-server serve --db <PATH_TO_DB> --catalog <PATH_TO_CN_CATALOG> --bind 127.0.0.1:11033 --default-player-label <PLAYER_LABEL>
```

<details>
<summary><strong>Local authentication and optional environment variables</strong></summary>

| Variable | Purpose |
| :--- | :--- |
| `LH_LOGIN_TOKEN` | Required when local authentication is enabled (`LH_LOGIN_ACCOUNT_TYPE`, `LH_LOGIN_SDK_UID`, or `--default-player-label`) |
| `LH_LOGIN_PLAYER_NAME` | Default display-name override for first-time Day-0 auto-initialization |
| `LH_LOCAL_ACCOUNTS` | JSON list of `(account_type, sdk_uid, token)` tuples for multi-account local testing |
| `LH_CONTROL_TOKEN` | Token that control requests (`/shutdown`, `/local/*`) must send in the `X-LH-Control-Token` header when `--control-bind` is used; without it they are refused |
| `LH_ALLOW_UNAUTHENTICATED_CONTROL` | Set to `1` to drop the token requirement above, for local development only |
| `LH_MIN_PLAYERS_OVERRIDE` | Supports `1` for solo multiplayer-gate override |

</details>

## Testing

### Default offline suite

Runs unit, storage, protocol and synthetic integration tests without external game data.

```powershell
cargo test --workspace --locked --offline -- --test-threads=1
```

### Quality checks

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked --offline -- -D warnings
```

<details>
<summary><strong>Extended tests · external catalog and optional save copies</strong></summary>

Tests marked `#[ignore]` validate against an external compiled CN `1.1.12.0` catalog and optional local SQLite save copies. Set `LH_TEST_CN_CATALOG` before running them:

```powershell
$env:LH_TEST_CN_CATALOG = "<PATH_TO_CN_CATALOG>"

# Optional extended save-copy / manifest fixtures:
# $env:LH_TEST_YOO_MANIFEST   = "<PATH_TO_YOO_MANIFEST>"
# $env:LH_TEST_CANONICAL_SAVE = "<PATH_TO_CANONICAL_SAVE>"
# $env:LH_TEST_V2_LEGACY_SAVE = "<PATH_TO_V2_LEGACY_SAVE>"
# $env:LH_TEST_RICH_SAVE      = "<PATH_TO_RICH_SAVE>"

cargo test --workspace --locked --offline -- --ignored --test-threads=1
```

</details>

## Documentation

| Start here | What it covers |
| :--- | :--- |
| [Changelog](CHANGELOG.md) | Current beta milestone, changes and known limitations |
| [Artwork credits](docs/readme-assets/ARTWORK.md) | Origins and usage notes for README artwork |
| [Provenance](NOTICE.md) | What the rules are based on, and credits |

## Provenance & asset notice

OverField-LH is an independent preservation project. This repository does not distribute original game **runtime assets**, compiled catalogs (`cn_nov25_compiled`), client binaries (`GameAssembly.dll`, `global-metadata.dat`), YooAsset bundles, or player save databases. Supply your own lawfully obtained client and catalog files.

The README illustrations are documentation-only presentation assets and are not part of the runtime or catalog. Third-party artwork and trademarks remain the property of their respective owners; their inclusion does not imply affiliation or endorsement. See [artwork credits](docs/readme-assets/ARTWORK.md) and [NOTICE.md](NOTICE.md).

## Thanks

Thanks to the contributors of [`byzp/of-ps`](https://github.com/byzp/of-ps). That project helped the early stage of OverField-LH, when evidence about the game was still being collected and there was no runtime or backend of its own yet. See [NOTICE.md](NOTICE.md).

<div align="center">
  <img src="docs/readme-assets/mascot-wave.gif" width="72" alt="Mascot waving goodbye">
  <br>
  <sub>OverField-LH · Independent preservation project</sub>
</div>
