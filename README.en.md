<div align="center">

<img src="docs/readme-assets/mascot-wave.gif" width="112" alt="Project mascot waving hello">

# OverField-LH

### Independent server runtime for OverField CN `1.1.12.0`

**Preserving a world, one system at a time.**

[Tiếng Việt](README.md) &nbsp;·&nbsp; **English**

[![Milestone: W6.2.3](https://img.shields.io/badge/Milestone-W6.2.3-238636?style=flat-square)](CHANGELOG.md)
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

**`W6.2.3` · January 2, 2027**

More to discover and to play together:

- **The four chests of the opening test** hold what they held in the original game.
- **Chests of the world** follow the game's own reward tables, with random gear.
- **The star trees and the newcomer event** give exactly the rewards the screen shows. What you missed in the star trees is given when you log in.
- **Limited banners** count their guarantee as the game says: the limited one comes within 70 draws.
- **Treasure maps** lead to a real place and give a reward.
- **Abyss ranking** with titles, for real players only.
- **Dice games** between players who stand together.
- **Scenic spots** give all their photos, also for spots you visited before.
- **Chat** no longer shows a message twice.

> [!IMPORTANT]
> The project is still in beta and does not fully match the original server. Some achievement groups and friend features are still missing.

[Changes in every version](CHANGELOG.md) · [Releases](https://github.com/Anhdatdz11/OverField-LH/releases) · [What comes next](ROADMAP.md#english)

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
| [Changelog](CHANGELOG.md) | Changes in every version and known limitations |
| [What comes next](ROADMAP.md#english) | Progress of Launcher 1.3.0 and Backend W7.0.0 |
| [Artwork credits](docs/readme-assets/ARTWORK.md) | Origins and usage notes for README artwork |
| [Provenance](NOTICE.md) | What the rules are based on, and credits |

## Provenance & asset notice

> [!NOTE]
> Parts of the earlier `W5.x.x` versions had provenance problems. In the early stage, backend work done by AI agents was not reviewed closely enough, and the agents used reference material from outside the project on their own. Those parts had not fully followed a clean-room process and risked falling under the licenses of other projects. The project owner found this in a later review, and `W6.0.0` implements those parts again and moves the project towards a clean-room process.
>
> This is a game preservation project, so "clean room" is defined here in that sense: following the original game as closely as possible, without using code from other server projects and without learning from them.
>
> **Note:** "as closely as possible" means within the project owner's ability. It is not a guarantee that the original experience is restored 100% in the literal sense.

OverField-LH is an independent preservation project. This repository does not distribute original game **runtime assets**, compiled catalogs (`cn_nov25_compiled`), client binaries (`GameAssembly.dll`, `global-metadata.dat`), YooAsset bundles, or player save databases. Supply your own lawfully obtained client and catalog files.

The README illustrations are documentation-only presentation assets and are not part of the runtime or catalog. Third-party artwork and trademarks remain the property of their respective owners; their inclusion does not imply affiliation or endorsement. See [artwork credits](docs/readme-assets/ARTWORK.md) and [NOTICE.md](NOTICE.md).

## Thanks

Thanks to the contributors of [`byzp/of-ps`](https://github.com/byzp/of-ps). That project helped the early stage of OverField-LH, when evidence about the game was still being collected and there was no runtime or backend of its own yet. See [NOTICE.md](NOTICE.md).

<div align="center">
  <img src="docs/readme-assets/mascot-wave.gif" width="72" alt="Mascot waving goodbye">
  <br>
  <sub>OverField-LH · Independent preservation project</sub>
</div>
