<div align="center">

<img src="docs/readme-assets/mascot-wave.gif" width="112" alt="Project mascot waving hello">

# OverField-LH-Core

[Tiếng Việt](README.md) &nbsp;·&nbsp; **English**

**Preserving a world, one system at a time.**

Independent, clean-room server preservation runtime for **OverField CN `1.1.12.0`**.

[![Milestone: W5.0 BetaTest 1.0](https://img.shields.io/badge/W5.0-BetaTest%201.0-238636?style=flat-square)](CHANGELOG.md)
[![Rust: 1.98.1](https://img.shields.io/badge/Rust-1.98.1-CE422B?style=flat-square&logo=rust&logoColor=white)](rust-toolchain.toml)
[![Edition: 2024](https://img.shields.io/badge/Edition-2024-238636?style=flat-square)](Cargo.toml)
[![SQLite: v3 schema](https://img.shields.io/badge/SQLite-v3%20schema-2776A8?style=flat-square&logo=sqlite&logoColor=white)](crates/lh-store-sqlite)
[![Transport: loopback only](https://img.shields.io/badge/Transport-loopback%20only-238636?style=flat-square)](#architecture)

[Quick Start](#quick-start) &nbsp;·&nbsp;
[Architecture](#architecture) &nbsp;·&nbsp;
[Documentation](#documentation) &nbsp;·&nbsp;
[Changelog](CHANGELOG.md) &nbsp;·&nbsp;
[Clean-room Notice](NOTICE.md)

[![Aiorila-LHLauncher · Coming Soon](https://img.shields.io/badge/Aiorila--LHLauncher-COMING%20SOON-238636?style=for-the-badge)](https://github.com/Anhdatdz11/Aiorila-LHLauncher)

**[Aiorila-LHLauncher →](https://github.com/Anhdatdz11/Aiorila-LHLauncher)** — the companion launcher project for OverField-LH.  
Coming soon. Not ready for release or download yet.

<img src="docs/readme-assets/christmas-key-visual.webp" width="100%" alt="OverField Christmas promotional illustration">

<sub>Happy holidays from the LH-Core project. · Seasonal OverField promotional artwork; see <a href="docs/readme-assets/ARTWORK.md">artwork credits</a>.</sub>

</div>

## Overview

LH-Core is a Rust server runtime designed to preserve the local play experience and player state of a specific OverField client version. It combines a clean-room protobuf protocol, typed domain rules, catalog-backed validation and SQLite persistence behind a loopback-only TCP transport.

<table>
  <tr>
    <td width="50%" valign="top">
      <strong>Independent Rust core</strong><br>
      Eight workspace crates, Rust Edition 2024, and <code>#![forbid(unsafe_code)]</code>.
    </td>
    <td width="50%" valign="top">
      <strong>Two paths, one runtime</strong><br>
      LH Primary rules for new Day-0 accounts; LH Fallback for preserved and legacy saves.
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
      Offline synthetic tests, opt-in catalog/save parity probes, and pinned dependencies.
    </td>
  </tr>
</table>

## Current milestone

**`W5.0-BetaTest-1.0` · December 18, 2026**

The current milestone introduces Day-0 onboarding from `SceneGuide 100` and a hybrid **LH Primary + LH Fallback** policy. Preserved profiles and legacy `v2`-recovered saves retain their existing progression path.

- First-login onboarding and the transition into Rota.
- Origin-aware progression and starter rewards; catalog-backed quest and treasure-box handling.
- Gacha authority, idempotent legacy-save recovery and newcomer support event claims.

> [!IMPORTANT]
> This is a beta milestone, not a claim of complete live-client parity. Backend and headless validation are documented in the changelog. End-to-end Unity playtesting, single-item chest pickup verification and two unmapped MoonStone nodes remain open limitations.

[Read the milestone details →](CHANGELOG.md)

## Architecture

The policy layer is part of the independent Rust application, not a separate Python upstream server.

```mermaid
flowchart TD
    C["OverField CN 1.1.12.0 client"]
    N["lh-net · TCP framing & sessions"]
    S["lh-server · runtime"]
    A["lh-application · command handlers"]
    O{"Onboarding origin"}
    P["LH Primary · new_day0"]
    F["LH Fallback · preserved / legacy"]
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
| [`lh-proto`](crates/lh-proto) | Clean-room protobuf wire definitions and command registry bindings in [`proto/`](proto/) |
| [`lh-catalog`](crates/lh-catalog) | Compiled CN `1.1.12.0` catalog loader, SHA-256 manifest verification and typed lookups |
| [`lh-domain`](crates/lh-domain) | Pure gameplay models and validation rules for combat, economy, exploration, fashion, gacha, life skills, progression, scenes, settlement and world clock |
| [`lh-application`](crates/lh-application) | Command handlers, hybrid policy engine, onboarding, progress, settlement, dungeons and chests |
| [`lh-store-sqlite`](crates/lh-store-sqlite) | SQLite v3 persistence, WAL-safe snapshots and migrations `0001..0033` |
| [`lh-net`](crates/lh-net) | TCP framing codec, session transport and packet-size guards |
| [`lh-server`](crates/lh-server) | Executable server, TCP and control endpoints, CLI tools and integration tests |

</details>

## Quick Start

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
<summary><strong>Extended parity tests · external catalog and optional save copies</strong></summary>

Tests marked `#[ignore]` validate parity against an external compiled CN `1.1.12.0` catalog and optional local SQLite save copies. Set `LH_TEST_CN_CATALOG` before running them:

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
| [Clean-room notice](NOTICE.md) | Clean-room boundary and independent implementation provenance |
| [Artwork credits](docs/readme-assets/ARTWORK.md) | Origin and usage notice for README presentation assets |
| [Crate layout](#architecture) | Architecture overview and workspace crate responsibilities |

## Clean-room & asset notice

LH-Core is an independent preservation project. This repository does not distribute original game **runtime assets**, compiled catalogs (`cn_nov25_compiled`), client binaries (`GameAssembly.dll`, `global-metadata.dat`), YooAsset bundles, or player save databases. Supply your own lawfully obtained client and catalog files.

The README illustrations are documentation-only presentation assets and are not part of the runtime or catalog. Third-party artwork and trademarks remain the property of their respective owners; their inclusion does not imply affiliation or endorsement. See [artwork credits](docs/readme-assets/ARTWORK.md) and [NOTICE.md](NOTICE.md).

<div align="center">
  <img src="docs/readme-assets/mascot-wave.gif" width="72" alt="Mascot waving goodbye">
  <br>
  <sub>OverField-LH-Core · Independent preservation project</sub>
</div>
