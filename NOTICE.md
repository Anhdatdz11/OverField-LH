# Clean-Room & Provenance Notice

## Independent Clean-Room Implementation (`OverField-LH-Core`)

Starting from Milestone **M0-A / M0-B**, **`OverField-LH-Core`** is a **physically isolated, independent clean-room implementation** written from scratch in **Rust (Edition 2024)**.

- **Zero External Server Code:** `OverField-LH-Core` contains zero source code, `.proto` files, SQL schemas, or runtime handlers copied from any external or third-party server implementation.
- **Authoritative Clean-Room Inputs:** All wire protocol definitions, framing contracts, and behavioral specifications in this repository are derived exclusively from:
  1. Original CN `1.1.12.0` Unity IL2CPP client binaries and metadata (`GameAssembly.dll`, `global-metadata.dat`, `dump.cs`).
  2. Compiled game data catalogs (`cn_nov25_compiled`).
  3. The operator's canonical player state archive (`player_state.json`).
  4. Non-code behavioral evidence and owner/QA behavioral contracts.
