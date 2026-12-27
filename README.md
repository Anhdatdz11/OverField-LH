<div align="center">

<img src="docs/readme-assets/mascot-wave.gif" width="112" alt="Mascot dự án đang vẫy tay chào">

# OverField-LH

### Runtime máy chủ độc lập cho OverField CN `1.1.12.0`

**Gìn giữ một thế giới, từng hệ thống một.**

**Tiếng Việt** &nbsp;·&nbsp; [English](README.en.md)

[![Milestone: W6.0.2](https://img.shields.io/badge/Milestone-W6.0.2-238636?style=flat-square)](CHANGELOG.md)
[![Rust: 1.98.1](https://img.shields.io/badge/Rust-1.98.1-CE422B?style=flat-square&logo=rust&logoColor=white)](rust-toolchain.toml)
[![Edition: 2024](https://img.shields.io/badge/Edition-2024-238636?style=flat-square)](Cargo.toml)
![SQLite: v3 schema](https://img.shields.io/badge/SQLite-v3%20schema-2776A8?style=flat-square&logo=sqlite&logoColor=white)
[![Transport: loopback only](https://img.shields.io/badge/Transport-loopback%20only-238636?style=flat-square)](#kiến-trúc)
[![License: Apache-2.0](https://img.shields.io/badge/License-Apache--2.0-blue?style=flat-square)](LICENSE)

[Khởi động nhanh cho dev](#khởi-động-nhanh) &nbsp;·&nbsp;
[Kiến trúc](#kiến-trúc) &nbsp;·&nbsp;
[Tài liệu](#tài-liệu) &nbsp;·&nbsp;
[Changelog](CHANGELOG.md) &nbsp;·&nbsp;
[Nguồn gốc mã](NOTICE.md)

[![Aiorila-LHLauncher · Tải launcher](https://img.shields.io/badge/Aiorila--LHLauncher-T%E1%BA%A3i%20launcher-238636?style=for-the-badge)](https://github.com/Anhdatdz11/Aiorila-LHLauncher/releases)

<a href="https://github.com/Anhdatdz11/Aiorila-LHLauncher">
  <img src="docs/readme-assets/launcher-home.webp" width="100%" alt="Giao diện Aiorila-LHLauncher — bấm để mở repository Launcher">
</a>

**[Aiorila-LHLauncher →](https://github.com/Anhdatdz11/Aiorila-LHLauncher)** — launcher dành cho người chơi, đã có bản Beta Test cho Windows.

Tải bộ cài tại [GitHub Releases](https://github.com/Anhdatdz11/Aiorila-LHLauncher/releases/latest).

---

<img src="docs/readme-assets/christmas-key-visual.webp" width="100%" alt="Artwork Giáng sinh của OverField">

<sub>Chúc bạn một mùa lễ hội an lành từ dự án OverField-LH. · Artwork quảng bá OverField; xem <a href="docs/readme-assets/ARTWORK.md">nguồn hình ảnh</a>.</sub>

</div>

## Tổng quan

OverField-LH là một runtime máy chủ viết bằng Rust, hướng đến việc bảo tồn trải nghiệm chơi cục bộ và trạng thái người chơi của một phiên bản client OverField cụ thể. Runtime kết hợp giao thức protobuf, mô hình nghiệp vụ định kiểu, bộ catalog để xác thực dữ liệu và lưu trữ SQLite thông qua kết nối TCP chỉ giới hạn trên loopback.

<table>
  <tr>
    <td width="50%" valign="top">
      <strong>Lõi Rust độc lập</strong><br>
      8 crate trong workspace, Rust Edition 2024 và <code>#![forbid(unsafe_code)]</code>.
    </td>
    <td width="50%" valign="top">
      <strong>Tài khoản mới và save cũ</strong><br>
      Tài khoản mới đi từ không gian hướng dẫn; save nhập vào giữ nguyên tiến độ đã có.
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
      Kiểm thử tổng hợp ngoại tuyến, kiểm tra với catalog/save tùy chọn và dependency cố định.
    </td>
  </tr>
</table>

## Cột mốc hiện tại

**`W6.0.2` · 28/12/2026**

- **Chơi qua giờ sang ngày mới** (4:00 sáng giờ Việt Nam) không còn bị báo "phiên bản đã cập nhật" và đưa về màn hình đăng nhập.

**`W6.0.1` · 28/12/2026**

Bản vá nhỏ cho `W6.0.0`:

- **Đăng nhập lại sau hơn 10 phút** sẽ bắt đầu ở quảng trường Rota, theo mốc trong dữ liệu game. Vào lại sớm hơn hoặc rớt mạng thì vẫn ở chỗ cũ.
- **Bắt thú** nay có thể hụt. Thú càng ít máu càng dễ bắt, tỷ lệ tùy dụng cụ và là luật riêng của dự án vì game không ghi.
- **Phân giải đồ vàng** cho chip bậc cao nhất với tỷ lệ 5%, theo dữ liệu game.

**`W6.0.0` · 27/12/2026**

Bản thay máu. Các bản `W5.x.x` đưa game chạy lại được; bản này viết lại nhiều luật chơi theo dữ liệu của game và sửa luôn những lỗi tìm thấy trên đường làm:

- **Hầm luyện tập:** mỗi lượt gieo số món, phẩm chất và cấp độ của từng món. Chỉ rơi loại đồ và phẩm chất game có hiện; tỷ lệ là luật riêng của dự án vì game không ghi.
- **Nguyên liệu ở hầm luyện tập** theo đúng số game hiện. Số chai năng lượng theo bảng ghi lại trên Wiki của người chơi, nhiều hơn hẳn trước.
- **Vũ khí cần từng sở hữu** giờ rơi được ở hầm luyện tập, kể cả khi món cũ đã phân giải.
- **Đánh nhân 3** cho ba phần thưởng độc lập, không còn lặp lại phần đầu.
- **Tiến độ được đếm đủ:** nhiệm vụ của sự kiện hỗ trợ tân thủ, nhiệm vụ cây sao và thành tích của từng nhân vật. Trước đây nhiều mục đứng yên ở 0.
- **Món ăn có hiệu ứng**, và **thám hiểm có thể tìm thấy vết nứt**. Trước đây cả hai đều không hoạt động.
- **Túi quà** cho đủ những gì phần mô tả ghi. Nhiều túi từng cho thiếu hoặc không mở được.
- **Cường hóa trang bị** không còn cộng dồn chỉ số sai.
- **Tài khoản mới:** đồ khởi đầu, thứ tự mở khóa chức năng và rương không gian hướng dẫn theo dữ liệu game.
- **Tắt game khi đang ở trong hầm** không còn làm mất cổng và rương trên bản đồ. Save đang bị kẹt sẽ tự hồi phục khi đăng nhập.

Save cũ giữ nguyên mọi thứ đang có. Riêng trang bị đã cường hóa trở về chỉ số thật, nên nhân vật có thể yếu hơn trước.

> [!NOTE]
> Các phiên bản W5 trước đó có phần dính vấn đề về nguồn gốc. Ở giai đoạn đầu, phần backend do AI agent dựng chưa được kiểm tra kỹ, nên agent đã tự ý dùng tài liệu tham khảo ngoài phạm vi dự án. Những phần đó chưa làm trọn clean room và có nguy cơ vướng giấy phép của dự án khác. Sau khi chủ dự án kiểm tra lại và phát hiện, W6 đã triển khai lại chúng và chuyển sang hướng clean room.
>
> Dự án này theo định hướng Game Preservation (bảo tồn game), nên "clean room" ở đây cũng được hiểu theo hướng đó: bám theo game gốc nhất có thể, không dùng mã của dự án máy chủ khác và không học hỏi các dự án máy chủ khác.
>
> **Lưu ý:** "nhất có thể" là trong khả năng của chủ dự án, không phải lời bảo đảm khôi phục 100% trải nghiệm gốc theo nghĩa đen.

**`W5.2.0` · 26/12/2026**

Đợt sửa lớn về luật chơi, để phần thưởng và kỹ năng gần với game gốc hơn:

- **Kỹ năng sống:** độ thành thạo tính theo nhiệm vụ của từng cấp, và các kỹ năng có tác dụng đúng như mô tả.
- **Câu cá:** tốn thể lực, cá có kích thước khác nhau, một số loài chỉ cắn câu ban ngày hoặc ban đêm.
- **Phần thưởng:** phân giải trang bị, hầm luyện tập, thám hiểm, rương và hộp tiếp tế theo bảng của game.
- **Sách sưu tập:** ghép nội thất và dụng cụ trừ mảnh như game gốc; sách và tài liệu nhặt lên là biến mất khỏi bản đồ.
- **Vào game nhanh hơn** với save có nhiều áp phích.

**`W5.1.0` · 24/12/2026**

Bản cập nhật lớn đầu tiên sau `W5.0-BetaTest-1.0`, tập trung sửa phần thưởng, tiến độ và dữ liệu lưu.

- **Phần thưởng:** sự kiện, nhiệm vụ và nâng cấp khu vực chỉ trả thưởng khi đã hoàn thành; yêu cầu gửi lặp không bị tính hai lần.
- **Tiến độ:** vật phẩm đã nhận vẫn được tính sau khi dùng hết; điểm danh nhận bù được những ngày đã đăng nhập.
- **Vườn:** đồ nhấc lên không còn biến mất, số lượng đếm đúng và giới hạn trang trí tăng theo kỹ năng.
- **Túi đồ và sưu tập:** sửa khắc ấn, đổi nội thất bằng mảnh, nhận thưởng khi đọc tài liệu.
- **Nay đã được lưu:** danh sách mong muốn, kênh ưa thích và ô thuốc nhuộm.

> [!WARNING]
> Save đã mở bằng `W5.1.0` trở lên không mở lại được bằng `W5.0-BetaTest-1.0`. Hãy giữ một bản sao nếu bạn có thể muốn quay về. Launcher 1.1.0 tự sao lưu trước khi cập nhật.

> [!IMPORTANT]
> Dự án vẫn ở giai đoạn beta và chưa khớp hoàn toàn với máy chủ gốc. Một số nhóm thành tích và tính năng bạn bè chưa có. Danh sách đầy đủ nằm trong changelog.

[Xem chi tiết cột mốc →](CHANGELOG.md)

### Phản hồi Beta

Người chơi báo lỗi và góp ý ngay trong launcher, bằng nút phản hồi trên thanh công cụ.

<p align="center">
  <img src="docs/readme-assets/launcher-feedback.webp" width="100%" alt="Giao diện gửi phản hồi Beta Test">
</p>

<details>
<summary>Vị trí nút phản hồi trong launcher</summary>

<img src="docs/readme-assets/feedback-tutorial.gif" width="100%" alt="Thanh công cụ và vị trí mở phản hồi Beta trên Launcher">

</details>

## Kiến trúc

```mermaid
flowchart TD
    C["Client OverField CN 1.1.12.0"]
    N["lh-net · Khung TCP và phiên"]
    S["lh-server · Runtime"]
    A["lh-application · Xử lý lệnh"]
    O{"Nguồn gốc onboarding"}
    P["Tài khoản mới"]
    F["Save nhập vào"]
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
| [`lh-proto`](crates/lh-proto) | Định nghĩa protobuf wire và binding command registry trong [`proto/`](proto/) |
| [`lh-catalog`](crates/lh-catalog) | Bộ nạp catalog CN `1.1.12.0` đã biên dịch, xác minh SHA-256 của manifest và tra cứu định kiểu |
| [`lh-domain`](crates/lh-domain) | Mô hình gameplay thuần và quy tắc xác thực chiến đấu, kinh tế, khám phá, thời trang, gacha, kỹ năng sống, tiến trình, scene, settlement và đồng hồ thế giới |
| [`lh-application`](crates/lh-application) | Xử lý lệnh, hệ thống policy kết hợp, onboarding, tiến trình, settlement, dungeon và rương |
| [`lh-store-sqlite`](crates/lh-store-sqlite) | Lưu trữ SQLite v3, snapshot an toàn với WAL và migration `0001..0035` |
| [`lh-net`](crates/lh-net) | Codec đóng khung TCP, transport phiên và giới hạn kích thước gói tin |
| [`lh-server`](crates/lh-server) | Executable máy chủ, TCP/control endpoint, công cụ CLI và bộ integration test |

</details>

## Khởi động nhanh

Phần dưới dành cho nhà phát triển làm việc trực tiếp với runtime Rust. Người chơi có thể xem hướng dẫn cài đặt tại repo [Aiorila-LHLauncher](https://github.com/Anhdatdz11/Aiorila-LHLauncher).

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
| `LH_CONTROL_TOKEN` | Mã mà các lệnh điều khiển (`/shutdown`, `/local/*`) phải gửi trong header `X-LH-Control-Token` khi dùng `--control-bind`; không đặt thì các lệnh này bị từ chối |
| `LH_ALLOW_UNAUTHENTICATED_CONTROL` | Đặt `1` để bỏ yêu cầu mã ở trên, chỉ dùng khi phát triển cục bộ |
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
<summary><strong>Kiểm thử mở rộng · catalog ngoài và bản sao save tùy chọn</strong></summary>

Các test có đánh dấu `#[ignore]` kiểm chứng với catalog CN `1.1.12.0` đã biên dịch và các bản sao save SQLite cục bộ tùy chọn. Đặt `LH_TEST_CN_CATALOG` trước khi chạy:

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
| [Nguồn hình ảnh](docs/readme-assets/ARTWORK.md) | Nguồn gốc và lưu ý sử dụng hình minh họa README |
| [Nguồn gốc mã](NOTICE.md) | Luật chơi dựa vào đâu, và lời ghi công |

## Nguồn gốc và tài nguyên

OverField-LH là dự án bảo tồn độc lập. Repository không phân phối **tài nguyên runtime nguyên bản của game**, catalog đã biên dịch (`cn_nov25_compiled`), client binary (`GameAssembly.dll`, `global-metadata.dat`), YooAsset bundle hoặc cơ sở dữ liệu save người chơi. Người dùng cần tự cung cấp client và catalog đã được sở hữu hợp pháp.

Hình minh họa README chỉ phục vụ trình bày tài liệu, không thuộc runtime hoặc catalog. Artwork và thương hiệu của bên thứ ba vẫn thuộc chủ sở hữu tương ứng; việc sử dụng không đồng nghĩa với liên kết chính thức hoặc bảo trợ. Xem [nguồn hình ảnh](docs/readme-assets/ARTWORK.md) và [NOTICE.md](NOTICE.md).

## Lời cảm ơn

Cảm ơn những người đóng góp cho [`byzp/of-ps`](https://github.com/byzp/of-ps). Dự án đó đã giúp giai đoạn đầu của OverField-LH, khi còn thu thập bằng chứng về game và chưa có runtime hay backend của riêng mình. Xem thêm ở [NOTICE.md](NOTICE.md).

<div align="center">
  <img src="docs/readme-assets/mascot-wave.gif" width="72" alt="Mascot đang vẫy tay tạm biệt">
  <br>
  <sub>OverField-LH · Dự án bảo tồn độc lập</sub>
</div>
