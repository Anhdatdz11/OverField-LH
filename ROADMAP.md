# Sắp tới có gì

**Tiếng Việt** · [English](#english)

Trang này nói về những thứ đang làm. Chưa có ngày phát hành, và nội dung có thể đổi. Những gì đã xong nằm ở [CHANGELOG.md](CHANGELOG.md).

## Launcher 1.3.0

**Tiến độ:** đã có bản chạy thử, chưa phát hành.

- **Dùng nhiều mod cùng lúc.** Trước đây hai mod cùng sửa một tệp game thì chỉ bật được một. Launcher 1.3.0 tự ghép chúng lại; chỉ khi hai mod sửa đúng cùng một chỗ, nó mới dừng và nói rõ tên mod kia.
- **Chặn mod không khớp với bản game** trước khi vào game, để một mod hỏng không kéo theo các mod khác.

## Backend W7.0.0

**Tiến độ:** đang nghiên cứu, làm song song với W6.

- **Bộ công cụ cho mod (SDK).** Mod sẽ có đường nói chuyện với Backend, thay vì chỉ đổi được phần nhìn thấy trong game.
- **Save vẫn an toàn.** Mod chỉ gửi yêu cầu; việc trừ đồ và phát thưởng vẫn do Backend quyết định. Phần này mặc định tắt và chỉ nhận kết nối từ chính máy bạn.
- **W6 có gì thì W7 có đó.** W6 vẫn được sửa lỗi trong lúc W7 đang làm.

Một mod camera bay tự do đang được chạy thử để dò đường cho SDK. 🐧

---

<a id="english"></a>
# What comes next

This page is about work in progress. There are no release dates, and things may change. What is finished is in [CHANGELOG.md](CHANGELOG.md).

## Launcher 1.3.0

**Progress:** a trial build exists; it is not released yet.

- **Several mods at once.** When two mods changed the same game file, only one of them could be turned on. Launcher 1.3.0 joins them. Only when two mods change the very same part does it stop, and then it names the other mod.
- **Mods that do not match the installed game** are stopped before the game starts, so that one broken mod does not take the others down with it.

## Backend W7.0.0

**Progress:** in research, side by side with W6.

- **A toolkit for mods (SDK).** Mods will be able to talk to the server instead of only changing what you see in the game.
- **Saves stay safe.** A mod can only ask; taking items and giving rewards is still up to the server. This part is off by default and accepts connections only from your own PC.
- **W7 has everything W6 has.** W6 keeps getting fixes while W7 is being made.

A free camera mod is being tried out to find the way for the SDK. 🐧
