<div align="center">

<img src="docs/icon.png" width="104" alt="Biểu tượng CapyLoad" />

# CapyLoad

**Trình quản lý tải xuống miễn phí, nhanh và nhẹ cho Windows.**

[![Release](https://img.shields.io/github/v/release/CodeForFee/CapyLoad?color=b9650f&label=release)](https://github.com/CodeForFee/CapyLoad/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/CodeForFee/CapyLoad/total?color=b9650f)](https://github.com/CodeForFee/CapyLoad/releases)
![Windows 10 và 11](https://img.shields.io/badge/Windows-10%20%7C%2011-191815)
![Rust, Tauri 2, Svelte 5](https://img.shields.io/badge/Rust-Tauri%202%20%C2%B7%20Svelte%205-191815)

[Tải về](https://codeforfee.github.io/CapyLoad/download.html) ·
[Dùng thử trên web](https://codeforfee.github.io/CapyLoad/) ·
[Có gì mới](https://codeforfee.github.io/CapyLoad/changes.html) ·
[Báo lỗi](https://github.com/CodeForFee/CapyLoad/issues) ·
[English](README.md)

<img src="docs/app.png" width="760" alt="Cửa sổ chính của CapyLoad với nhiều lượt tải đang chạy" />

</div>

## Giới thiệu

CapyLoad tải một file qua nhiều kết nối cùng lúc rồi ghép lại nguyên vẹn. Ứng dụng tự tìm số kết nối mà máy chủ chịu tốt nhất nên bạn không phải chỉnh gì. Tiện ích cho Chrome và Edge chuyển lượt tải từ trình duyệt sang ứng dụng và thêm thanh tải lên video. yt-dlp, FFmpeg và QuickJS có sẵn trong bộ cài. Không tài khoản, không theo dõi, không quảng cáo.

## Tính năng

**Tốc độ**
- Tối đa 128 kết nối mỗi file. Lượt tải bắt đầu bằng một kết nối và chỉ mở thêm khi thấy nhanh hơn; kết nối nào xong sớm sẽ nhận một nửa phần dài nhất còn lại.
- Máy chủ giới hạn số yêu cầu (lỗi 429) được hỏi thưa lại, không bị thử đi thử lại liên tục.
- Dùng được nhiều mirror của cùng một file. Giới hạn tốc độ và giờ tải là tùy chọn.

**Độ tin cậy**
- Tải tiếp sau khi treo máy hoặc mất điện: chỉ dữ liệu đã ghi xuống ổ đĩa mới tính là xong.
- Trước khi tải tiếp, kiểm tra máy chủ còn đúng file cũ. Nếu file đã đổi, ứng dụng hỏi bạn thay vì ghép hai bản khác nhau.
- Thay được link đã hết hạn mà vẫn giữ phần đã tải.

**Video**
- Thanh tải ngay trên video trong trình duyệt: chọn chất lượng (tới 4K), chỉ âm thanh, MP3 hoặc phụ đề. Kích cỡ ước tính từ bit-rate hiện kèm dấu "≈".
- Hình và tiếng gửi riêng được ghép lại mà không mã hóa lại.
- Luồng HLS và DASH, đúng chất lượng bạn chọn.

**Dùng hằng ngày**
- Nhận lượt tải từ Chrome và Edge; tắt được cho từng trang.
- Cửa sổ nhỏ khi có lượt tải mới; danh sách chia theo video, nhạc, ảnh và tệp khác.
- Hàng đợi, giờ tải, phân loại, theo dõi clipboard, xem trước nội dung file ZIP trước khi tải, và tắt máy khi tải xong hết.
- Giao diện sáng và tối, tiếng Việt và tiếng Anh.

<div align="center">
<img src="docs/bar.png" width="640" alt="Thanh tải trên video, liệt kê các chất lượng và kích cỡ" />
<br /><sub>Video minh họa: Big Buck Bunny © Blender Foundation, CC BY 3.0</sub>
</div>

## Nguồn hỗ trợ

| Loại | Chi tiết |
|---|---|
| Web | HTTP, HTTPS, WebDAV, Metalink, IPFS qua gateway |
| Máy chủ file | FTP, FTPS, SFTP |
| Torrent | Link magnet và file `.torrent`, chọn được từng file |
| Luồng video | HLS (`.m3u8`), DASH (`.mpd`) |
| Trang video | YouTube, Facebook, Instagram, TikTok, X, Vimeo, Dailymotion, Twitch, SoundCloud, Reddit và các trang khác yt-dlp hỗ trợ |
| Bilibili | Link bilibili.com và b23.tv, kể cả tập phim bangumi và video nhiều phần (`?p=2`); bilibili.tv qua thanh tải trên video |
| Link chia sẻ | File công khai trên Google Drive, Dropbox và OneDrive; file trên GitHub |

## Cài đặt

1. Tải bộ cài ở [trang tải về](https://codeforfee.github.io/CapyLoad/download.html) và chạy. Trang đó hướng dẫn từng bước cho cả ứng dụng và tiện ích.
2. Bộ cài chưa có chữ ký số nên Windows SmartScreen có thể cảnh báo. Chọn **More info**, rồi **Run anyway**.
3. Phiên bản mới được báo ngay trong ứng dụng và chỉ được cài khi chữ ký hợp lệ.

### Tiện ích trình duyệt

1. Trong CapyLoad, mở **Cài đặt** và bấm **Mở thư mục** cạnh mục tiện ích.
2. Mở `chrome://extensions` hoặc `edge://extensions` và bật **Developer mode**.
3. Chọn **Load unpacked** rồi chọn thư mục đó.

Chỉ cần làm một lần: tiện ích tự cập nhật mỗi khi ứng dụng cập nhật. Bản nạp từ file zip trên trang tải về thì không tự cập nhật.

## Hiệu năng

Đo trên máy chủ thật:

| Lượt tải | Kết quả |
|---|---|
| 105 MB từ máy chủ giới hạn số yêu cầu (lỗi 429) | 7 giây, so với 76 giây trước khi tôn trọng giới hạn đó (0.3.2) |
| CDN của Google | 31 MB/s, so với 27 MB/s khi còn mở thêm kết nối trước lúc các kết nối đầu lên tốc độ (0.3.3) |
| Bilibili, 121 MB 1080p, ghép hình và tiếng | 4,9 giây (0.3.4) |

Trên máy chủ giả lập trễ 100 ms, 3 MB/s mỗi kết nối, file 512 MB mất 3,4 giây, so với 11,7 giây của aria2 với 16 kết nối (đo ở bản 0.2.0).

CapyLoad nhanh hơn rõ nhất khi máy chủ giới hạn tốc độ từng kết nối nhưng cho mở nhiều kết nối. Khi máy chủ chỉ cho một hai kết nối, tốc độ ngang mọi trình tải khác: không chương trình nào vượt được đường truyền của bạn hay giới hạn của máy chủ.

## Quyền riêng tư và bảo mật

- Ứng dụng kết nối tới GitHub để tìm bản mới cho chính nó và cho yt-dlp. Ngoài ra chỉ kết nối tới nơi bạn tải. DNS qua HTTPS (Cloudflare, 1.1.1.1) chỉ dùng khi bạn bật.
- Mật khẩu và cookie đã lưu được mã hóa bằng Windows DPAPI và bị xóa khi lượt tải xong.
- Tiện ích gửi cho ứng dụng địa chỉ thứ bạn tải và các header cần để lặp lại yêu cầu. Trên Bilibili nó chỉ thêm cookie đăng nhập, để có các chất lượng tài khoản của bạn được xem.
- File tải xong mang dấu "tải từ Internet" của Windows, nên Defender và SmartScreen vẫn kiểm tra.
- Trình duyệt nói chuyện với ứng dụng qua named pipe mà chỉ tài khoản Windows của bạn mở được.

## Giới hạn

- Windows 10 và 11, 64-bit. Tiện ích chạy trên Chrome và Edge.
- Không hỗ trợ video có DRM. CapyLoad không vượt CAPTCHA, tường phí hay giới hạn riêng của trang: 1080P+, 4K và 60 khung hình của Bilibili cần tài khoản trả phí của chính bạn.
- bilibili.tv chỉ cho trình duyệt đọc trang, nên video ở đó tải qua thanh tải trên video, ở các chất lượng trình phát đã tải.
- Trang video thay đổi thường xuyên. Nếu trang nào ngừng chạy, hãy [báo lỗi](https://github.com/CodeForFee/CapyLoad/issues).

Chỉ tải những gì bạn có quyền giữ.

## Tự build

Cần: Windows, [Rust](https://rustup.rs) (stable, MSVC), Visual Studio Build Tools, Node.js và pnpm.

```powershell
pnpm install
pnpm tools        # yt-dlp, FFmpeg và QuickJS, kiểm tra theo mã băm đã ghim
pnpm tauri dev
```

Kiểm thử:

```powershell
cargo test --workspace
node scripts/test-media.mjs
node scripts/tag-joined.check.mjs
```

Các kiểm thử cần mạng thật được đánh dấu `ignored`.

| Thư mục | Nội dung |
|---|---|
| `crates/engine` | Bộ tải, không phụ thuộc Tauri; `capy` là bản dòng lệnh của nó |
| `src-tauri` | Ứng dụng Windows: khay hệ thống, cầu nối trình duyệt, cập nhật |
| `ui` | Giao diện, Svelte 5 |
| `extension` | Tiện ích Chrome và Edge, Manifest V3 |
| `docs` | Trang web, trang tải về và trang có gì mới; `pnpm demo` dựng lại bản chạy thử của ứng dụng trên đó |
| `scripts` | Tải công cụ, build bản phát hành, kiểm tra tiện ích |

## Ghi nhận

CapyLoad đi kèm [yt-dlp](https://github.com/yt-dlp/yt-dlp), [FFmpeg](https://ffmpeg.org) và [QuickJS-NG](https://github.com/quickjs-ng/quickjs) nguyên bản, là các chương trình riêng theo giấy phép của chúng. Xem [THIRD_PARTY.txt](src-tauri/THIRD_PARTY.txt).
