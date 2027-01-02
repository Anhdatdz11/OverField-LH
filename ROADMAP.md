# Sắp tới có gì

**Tiếng Việt** · [English](#english)

Trang này nói về những thứ đang làm. Chưa có ngày phát hành, và nội dung có thể đổi. Những gì đã xong nằm ở [CHANGELOG.md](CHANGELOG.md).

## Backend W6: vẫn cập nhật đều

W6 là bản dành cho mọi người chơi. Tính năng, tối ưu và sửa lỗi nào làm xong thì ra ở W6 trước, không phải đợi W7.

- **Vừa xong:** W6.2.3 trả đúng quà của bốn rương ở màn mở đầu và hầm cốt truyện, và cho rương ngoài thế giới theo bảng của game. Trước đó W6.2.2 trả đúng quà của cây Tinh Vân và sự kiện Tân Binh, kèm bù phần nhận thiếu ở cây Tinh Vân, W6.2.1 sửa bảo hiểm của banner giới hạn theo đúng lời game, W6.2.0 thêm bản đồ kho báu, xếp hạng Vực Sâu, xúc xắc và ảnh ở điểm ngắm cảnh.
- **Tiếp theo:** sửa những gì người chơi báo về, rồi làm tiếp các phần chưa có như bảng hạng bạn bè và hiệu ứng thuốc để người khác cũng thấy.

## Launcher 1.3.0

**Tiến độ:** đang thử những bước cuối, chưa phát hành.

- **Dùng nhiều mod cùng lúc.** Trước đây hai mod cùng sửa một tệp game thì chỉ bật được một. Launcher 1.3.0 tự ghép chúng lại; chỉ khi hai mod sửa đúng cùng một chỗ, nó mới dừng và nói rõ tên mod kia.
- **Chặn mod không khớp với bản game** trước khi vào game, để một mod hỏng không kéo theo các mod khác.
- **Bật, tắt mod ngay trong game** bằng một menu, đổi phím tắt được. Mod nào bị lỗi thì chỉ mod đó bị tắt.
- **Không kèm mod nào.** Launcher chỉ hỗ trợ mod; dùng mod gì là do bạn chọn. Không bật mod thì game giữ nguyên.

## Backend W7.0.0

**Tiến độ:** đang nghiên cứu, làm song song với W6. W7 tập trung vào mod.

- **Cài đặt riêng cho từng mod.** Người làm mod khai báo công tắc, thanh trượt, ô số hay nút bấm; menu trong game tự dựng và tự nhớ giá trị.
- **Bộ công cụ cho mod (SDK).** Mod sẽ có đường nói chuyện với Backend, thay vì chỉ đổi được phần nhìn thấy trong game.
- **Save vẫn an toàn.** Mod chỉ gửi yêu cầu; việc trừ đồ và phát thưởng vẫn do Backend quyết định. Phần này mặc định tắt và chỉ nhận kết nối từ chính máy bạn.
- **Mod cũ vẫn chạy.** Bộ công cụ có thêm gì thì mod đã làm cho bản trước vẫn phải dùng được.
- **W6 có gì thì W7 có đó.**

Một mod camera bay tự do đang được chạy thử để dò đường cho SDK. 🐧

---

<a id="english"></a>
# What comes next

This page is about work in progress. There are no release dates, and things may change. What is finished is in [CHANGELOG.md](CHANGELOG.md).

## Backend W6: updates go on

W6 is the version for every player. Features, improvements and fixes come out in W6 as soon as they are ready, without waiting for W7.

- **Just finished:** W6.2.3 gives the right rewards in the four chests of the opening test and in story dungeons, and lets the chests of the world follow the game's tables. Before it, W6.2.2 gave the right rewards in the star trees and the newcomer event, and what you missed in the star trees, W6.2.1 made limited banners count their guarantee as the game says, and W6.2.0 added treasure maps, the Abyss ranking, dice and the photos of scenic spots.
- **Next:** fixes for what players report, then parts that are still missing, such as the friend ranking and potion effects that other players can see.

## Launcher 1.3.0

**Progress:** in its last trials; it is not released yet.

- **Several mods at once.** When two mods changed the same game file, only one of them could be turned on. Launcher 1.3.0 joins them. Only when two mods change the very same part does it stop, and then it names the other mod.
- **Mods that do not match the installed game** are stopped before the game starts, so that one broken mod does not take the others down with it.
- **Mods can be switched on and off in the game** from a menu, with shortcuts you can change. When a mod breaks, only that mod is switched off.
- **No mods included.** The launcher only supports mods; which ones you use is your choice. Without mods the game stays as it is.

## Backend W7.0.0

**Progress:** in research, side by side with W6. W7 is about mods.

- **Settings for each mod.** Mod makers declare switches, sliders, numbers or buttons; the menu in the game shows them and remembers the values.
- **A toolkit for mods (SDK).** Mods will be able to talk to the server instead of only changing what you see in the game.
- **Saves stay safe.** A mod can only ask; taking items and giving rewards is still up to the server. This part is off by default and accepts connections only from your own PC.
- **Older mods keep working.** When the toolkit grows, mods made for an earlier version must still run.
- **W7 has everything W6 has.**

A free camera mod is being tried out to find the way for the SDK. 🐧
