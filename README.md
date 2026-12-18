<div align="center">

<img src="docs/readme-assets/mascot-wave.gif" width="112" alt="Mascot dự án đang vẫy tay chào">

# OverField-LH-Core

**Tiếng Việt** &nbsp;·&nbsp; [English](README.en.md)

**Gìn giữ một thế giới, từng hệ thống một.**

Runtime máy chủ độc lập, triển khai theo phương pháp clean-room để bảo tồn **OverField CN `1.1.12.0`**.

[![Milestone: W5.0 BetaTest 1.0](https://img.shields.io/badge/W5.0-BetaTest%201.0-238636?style=flat-square)](CHANGELOG.md)
[![Rust: 1.98.1](https://img.shields.io/badge/Rust-1.98.1-CE422B?style=flat-square&logo=rust&logoColor=white)](rust-toolchain.toml)
[![Edition: 2024](https://img.shields.io/badge/Edition-2024-238636?style=flat-square)](Cargo.toml)
[![SQLite: v3 schema](https://img.shields.io/badge/SQLite-v3%20schema-2776A8?style=flat-square&logo=sqlite&logoColor=white)](crates/lh-store-sqlite)
[![Transport: loopback only](https://img.shields.io/badge/Transport-loopback%20only-238636?style=flat-square)](#kiến-trúc)

[Khởi động nhanh](#khởi-động-nhanh) &nbsp;·&nbsp;
[Kiến trúc](#kiến-trúc) &nbsp;·&nbsp;
[Tài liệu](#tài-liệu) &nbsp;·&nbsp;
[Changelog](CHANGELOG.md) &nbsp;·&nbsp;
[Thông báo clean-room](NOTICE.md)

[![Aiorila-LHLauncher · Coming Soon](https://img.shields.io/badge/Aiorila--LHLauncher-COMING%20SOON-238636?style=for-the-badge)](https://github.com/Anhdatdz11/Aiorila-LHLauncher)

**[Aiorila-LHLauncher →](https://github.com/Anhdatdz11/Aiorila-LHLauncher)** — dự án trình khởi chạy đồng hành của OverField-LH.  
Sắp ra mắt. Chưa sẵn sàng phát hành hoặc tải xuống.

<img src="docs/readme-assets/christmas-key-visual.webp" width="100%" alt="Artwork Giáng sinh của OverField">

<sub>Chúc bạn một mùa lễ hội an lành từ dự án LH-Core. · Artwork quảng bá OverField; xem <a href="docs/readme-assets/ARTWORK.md">nguồn hình ảnh</a>.</sub>

</div>

## Tổng quan

LH-Core là một runtime máy chủ viết bằng Rust, hướng đến việc bảo tồn trải nghiệm chơi cục bộ và trạng thái người chơi của một phiên bản client OverField cụ thể. Runtime kết hợp giao thức protobuf được triển khai theo phương pháp clean-room, mô hình nghiệp vụ định kiểu, bộ catalog để xác thực dữ liệu và lưu trữ SQLite thông qua kết nối TCP chỉ giới hạn trên loopback.

<table>
  <tr>
    <td width="50%" valign="top">
      <strong>Lõi Rust độc lập</strong><br>
      8 crate trong workspace, Rust Edition 2024 và <code>#![forbid(unsafe_code)]</code>.
    </td>
    <td width="50%" valign="top">
      <strong>Hai nhánh, một runtime</strong><br>
      LH Primary cho tài khoản Day-0 mới; LH Fallback cho save được bảo tồn và save cũ.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <strong>Bảo tồn trạng thái người chơi</strong><br>
      Schema SQLite v3, snapshot an toàn với WAL, UID định kiểu và khôi phục dữ liệu <code>v2</code> cũ.
    </td>
    <td valign="top">
      <strong>Vận hành cục bộ</strong><br>
      Đóng khung TCP loopback, quản lý phiên, giới hạn kích thước gói tin và xác thực cục bộ.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <strong>Gameplay dựa trên catalog</strong><br>
      Catalog CN được xác minh, các hệ thống gameplay, onboarding, tiến trình, dungeon và rương.
    </td>
    <td valign="top">
      <strong>Kiểm chứng có thể tái lập</strong><br>
      Kiểm thử tổng hợp ngoại tuyến, kiểm tra parity với catalog/save tùy chọn và dependency cố định.
    </td>
  </tr>
</table>

## Cột mốc hiện tại

**`W5.0-BetaTest-1.0` · 18/12/2026**

Cột mốc này đưa vào luồng onboarding Day-0 bắt đầu từ `SceneGuide 100` và cơ chế kết hợp **LH Primary + LH Fallback**. Các hồ sơ đã được bảo tồn và save được khôi phục từ `v2` vẫn giữ nhánh xử lý tiến trình tương ứng.

- Onboarding khi đăng nhập lần đầu và chuyển tiếp đến Rota.
- Tiến trình, phần thưởng ban đầu theo nguồn gốc tài khoản, xử lý nhiệm vụ và rương theo catalog.
- Kiểm soát gacha, khôi phục save cũ theo cơ chế idempotent và nhận thưởng sự kiện hỗ trợ người mới.

> [!IMPORTANT]
> Đây là một cột mốc beta, không phải tuyên bố đã đạt parity hoàn chỉnh với client thực tế. Kết quả kiểm chứng backend và headless được ghi nhận trong changelog. Kiểm thử đầu cuối trên Unity client, xác minh thao tác nhặt một vật phẩm từ rương và hai node MoonStone chưa ánh xạ vẫn là các giới hạn đang mở.

[Xem chi tiết cột mốc →](CHANGELOG.md)

## Kiến trúc

Lớp policy thuộc ứng dụng Rust độc lập, không phải một máy chủ Python upstream chạy riêng.

```mermaid
flowchart TD
    C["Client OverField CN 1.1.12.0"]
    N["lh-net · Khung TCP và phiên"]
    S["lh-server · Runtime"]
    A["lh-application · Xử lý lệnh"]
    O{"Nguồn gốc onboarding"}
    P["LH Primary · new_day0"]
    F["LH Fallback · Save bảo tồn / cũ"]
    D["lh-domain · Quy tắc gameplay"]
    K["lh-catalog · Dữ liệu cục bộ đã xác minh"]
    DB["lh-store-sqlite · Trạng thái người chơi"]

    C -->|"Loopback TCP"| N --> S --> A --> O
    O -->|"new_day0"| P
    O -->|"Khác / không có origin"| F
    P --> D
    F --> D
    A -.-> K
    A -.-> DB

    classDef primary fill:#163d2d,stroke:#31966a,color:#ffffff;
    class P,F primary;
```

<sub>Sơ đồ khái niệm về luồng runtime và policy. Kiểu dữ liệu dùng chung và protobuf bindings hỗ trợ các lớp liên quan. Chi tiết workspace nằm bên dưới.</sub>

<details>
<summary><strong>Cấu trúc workspace · 8 crate</strong></summary>

| Crate | Trách nhiệm |
| :--- | :--- |
| [`lh-types`](crates/lh-types) | ID định kiểu dùng chung, các tier phân bổ UID và kiểu dữ liệu lõi |
| [`lh-proto`](crates/lh-proto) | Định nghĩa protobuf wire theo phương pháp clean-room và binding command registry trong [`proto/`](proto/) |
| [`lh-catalog`](crates/lh-catalog) | Bộ nạp catalog CN `1.1.12.0` đã biên dịch, xác minh SHA-256 của manifest và tra cứu định kiểu |
| [`lh-domain`](crates/lh-domain) | Mô hình gameplay thuần và quy tắc xác thực chiến đấu, kinh tế, khám phá, thời trang, gacha, kỹ năng sống, tiến trình, scene, settlement và đồng hồ thế giới |
| [`lh-application`](crates/lh-application) | Xử lý lệnh, hệ thống policy kết hợp, onboarding, tiến trình, settlement, dungeon và rương |
| [`lh-store-sqlite`](crates/lh-store-sqlite) | Lưu trữ SQLite v3, snapshot an toàn với WAL và migration `0001..0033` |
| [`lh-net`](crates/lh-net) | Codec đóng khung TCP, transport phiên và giới hạn kích thước gói tin |
| [`lh-server`](crates/lh-server) | Executable máy chủ, TCP/control endpoint, công cụ CLI và bộ integration test |

</details>

## Khởi động nhanh

### 1. Yêu cầu

- **Rust toolchain `1.98.1`**, cố định trong [`rust-toolchain.toml`](rust-toolchain.toml), bao gồm `rustfmt` và `clippy`.
- **Catalog CN `1.1.12.0` đã biên dịch**, do người dùng cung cấp cục bộ. Dữ liệu runtime của game không được phân phối trong repository này.

### 2. Build

```powershell
cargo build --release --bin lh-server
```

Để build ngoại tuyến với dependency đã có trong cache và sử dụng lockfile:

```powershell
cargo build --release --locked --offline --bin lh-server
```

Trên Windows, executable nằm ở `target\release\lh-server.exe`. Các ví dụ dưới đây sử dụng tên lệnh `lh-server`; hãy chạy trực tiếp executable hoặc thêm vào PATH.

### 3. Xác minh catalog

```powershell
lh-server catalog-smoke <PATH_TO_CN_CATALOG>
```

### 4. Chuẩn bị tài khoản và kiểm tra khả năng khởi động

```powershell
# Khởi tạo slot tài khoản Day-0 trống
lh-server init-account-slot --db <PATH_TO_DB> --catalog <PATH_TO_CN_CATALOG> --player-id <PLAYER_ID> --sdk-uid <SDK_UID> --name <PLAYER_NAME>

# Xác minh player label hiện có
lh-server check-boot --db <PATH_TO_DB> --catalog <PATH_TO_CN_CATALOG> --player-label <PLAYER_LABEL>
```

### 5. Khởi chạy máy chủ cục bộ

```powershell
$env:LH_LOGIN_TOKEN = "<LOCAL_LOGIN_TOKEN>"
lh-server serve --db <PATH_TO_DB> --catalog <PATH_TO_CN_CATALOG> --bind 127.0.0.1:11033 --default-player-label <PLAYER_LABEL>
```

<details>
<summary><strong>Xác thực cục bộ và các biến môi trường tùy chọn</strong></summary>

| Biến | Mục đích |
| :--- | :--- |
| `LH_LOGIN_TOKEN` | Bắt buộc khi bật xác thực cục bộ (`LH_LOGIN_ACCOUNT_TYPE`, `LH_LOGIN_SDK_UID` hoặc `--default-player-label`) |
| `LH_LOGIN_PLAYER_NAME` | Ghi đè tên hiển thị mặc định khi tự động khởi tạo Day-0 lần đầu |
| `LH_LOCAL_ACCOUNTS` | Danh sách JSON các tuple `(account_type, sdk_uid, token)` để kiểm thử nhiều tài khoản cục bộ |
| `LH_MIN_PLAYERS_OVERRIDE` | Hỗ trợ giá trị `1` để ghi đè điều kiện số người chơi tối thiểu khi kiểm thử solo |

</details>

## Kiểm thử

### Bộ kiểm thử ngoại tuyến mặc định

Chạy unit test, storage test, protocol test và integration test tổng hợp mà không cần dữ liệu game bên ngoài.

```powershell
cargo test --workspace --locked --offline -- --test-threads=1
```

### Kiểm tra chất lượng

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked --offline -- -D warnings
```

<details>
<summary><strong>Kiểm thử parity mở rộng · catalog ngoài và bản sao save tùy chọn</strong></summary>

Các test có đánh dấu `#[ignore]` kiểm chứng parity với catalog CN `1.1.12.0` đã biên dịch và các bản sao save SQLite cục bộ tùy chọn. Đặt `LH_TEST_CN_CATALOG` trước khi chạy:

```powershell
$env:LH_TEST_CN_CATALOG = "<PATH_TO_CN_CATALOG>"

# Fixture tùy chọn cho kiểm thử save/manifest mở rộng:
# $env:LH_TEST_YOO_MANIFEST   = "<PATH_TO_YOO_MANIFEST>"
# $env:LH_TEST_CANONICAL_SAVE = "<PATH_TO_CANONICAL_SAVE>"
# $env:LH_TEST_V2_LEGACY_SAVE = "<PATH_TO_V2_LEGACY_SAVE>"
# $env:LH_TEST_RICH_SAVE      = "<PATH_TO_RICH_SAVE>"

cargo test --workspace --locked --offline -- --ignored --test-threads=1
```

</details>

## Tài liệu

| Tài liệu | Nội dung |
| :--- | :--- |
| [Changelog](CHANGELOG.md) | Cột mốc beta hiện tại, thay đổi và các giới hạn đã biết |
| [Thông báo clean-room](NOTICE.md) | Thông báo clean-room và nguồn gốc triển khai độc lập |
| [Nguồn hình ảnh](docs/readme-assets/ARTWORK.md) | Nguồn gốc và lưu ý sử dụng artwork trình bày README |
| [Cấu trúc crate](#kiến-trúc) | Tổng quan kiến trúc và vai trò 8 crate trong workspace |

## Clean-room và tài nguyên

LH-Core là dự án bảo tồn độc lập. Repository không phân phối **tài nguyên runtime nguyên bản của game**, catalog đã biên dịch (`cn_nov25_compiled`), client binary (`GameAssembly.dll`, `global-metadata.dat`), YooAsset bundle hoặc cơ sở dữ liệu save người chơi. Người dùng cần tự cung cấp client và catalog đã được sở hữu hợp pháp.

Hình minh họa README chỉ phục vụ trình bày tài liệu, không thuộc runtime hoặc catalog. Artwork và thương hiệu của bên thứ ba vẫn thuộc chủ sở hữu tương ứng; việc sử dụng không đồng nghĩa với liên kết chính thức hoặc bảo trợ. Xem [nguồn hình ảnh](docs/readme-assets/ARTWORK.md) và [NOTICE.md](NOTICE.md).

<div align="center">
  <img src="docs/readme-assets/mascot-wave.gif" width="72" alt="Mascot đang vẫy tay tạm biệt">
  <br>
  <sub>OverField-LH-Core · Dự án bảo tồn độc lập</sub>
</div>
