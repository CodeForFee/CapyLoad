<div align="center">

<img src="docs/icon.png" width="104" alt="Biểu tượng CapyLoad" />

# CapyLoad

**Trình quản lý tải miễn phí, nhanh và nhẹ cho Windows.**

[![Phiên bản](https://img.shields.io/github/v/release/CodeForFee/CapyLoad?color=b9650f&label=phi%C3%AAn%20b%E1%BA%A3n)](https://github.com/CodeForFee/CapyLoad/releases/latest)
[![Lượt tải](https://img.shields.io/github/downloads/CodeForFee/CapyLoad/total?color=b9650f&label=l%C6%B0%E1%BB%A3t%20t%E1%BA%A3i)](https://github.com/CodeForFee/CapyLoad/releases)
![Windows 10 và 11](https://img.shields.io/badge/Windows-10%20%7C%2011-191815)
![Rust, Tauri 2, Svelte 5](https://img.shields.io/badge/Rust-Tauri%202%20%C2%B7%20Svelte%205-191815)

[Tải về](https://codeforfee.github.io/CapyLoad/download.html) ·
[Dùng thử trên web](https://codeforfee.github.io/CapyLoad/) ·
[Báo lỗi](https://github.com/CodeForFee/CapyLoad/issues) ·
[English](README.md)

<img src="docs/app.png" width="760" alt="Cửa sổ chính của CapyLoad với nhiều lượt tải đang chạy" />

</div>

## Giới thiệu

CapyLoad chia file thành nhiều phần, tải cùng lúc qua nhiều kết nối rồi ghép lại nguyên vẹn. Ứng dụng tự dò số kết nối phù hợp nên bạn không phải chỉnh gì. Mọi thứ cần thiết đã có trong bộ cài. Không tài khoản, không theo dõi, không quảng cáo.

## Tính năng

**Tốc độ**
- Tối đa 128 kết nối mỗi file. Kết nối nào xong sớm sẽ nhận một nửa phần dài nhất còn dở.
- Số kết nối tăng khi còn nhanh thêm, và giảm khi máy chủ yêu cầu.
- Mặc định không giới hạn tốc độ. Dùng được nhiều mirror cùng lúc, và số lượt tải song song tự điều chỉnh.

**Độ tin cậy**
- Tải tiếp sau khi treo máy hoặc mất điện: chỉ dữ liệu đã ghi chắc xuống ổ đĩa mới tính là xong.
- Kiểm tra máy chủ còn đúng file cũ trước khi tải tiếp. Nếu file đã đổi, ứng dụng hỏi bạn thay vì ghép hai bản khác nhau.
- Thay link hết hạn mà vẫn giữ phần đã tải.

**Video**
- Thanh tải ngay trên video: chọn 4K, Full HD, HD, âm thanh, MP3 hoặc phụ đề.
- Hình và tiếng tách rời được ghép lại, không nén lại.
- Luồng HLS và DASH, chọn được chất lượng.

**Sử dụng hằng ngày**
- Nhận lượt tải từ Chrome và Edge, bật tắt theo từng trang.
- Cửa sổ nhỏ báo khi trình duyệt gửi lượt tải sang, và danh sách chia theo video, nhạc, ảnh và tệp.
- Hàng đợi, hẹn giờ, phân loại thư mục, theo dõi clipboard, xem trước file ZIP, ngủ hoặc tắt máy khi xong.
- Cài đặt gói trong một trang. Những gì ứng dụng tự lo được thì không bắt bạn chỉnh; giới hạn tốc độ, khung giờ và proxy nằm trong mục Nâng cao.
- Giao diện sáng và tối, tiếng Việt và tiếng Anh.

<div align="center">
<img src="docs/bar.png" width="640" alt="Thanh tải trên video, liệt kê chất lượng và dung lượng" />
<br /><sub>Video trong ảnh: Big Buck Bunny © Blender Foundation, CC BY 3.0</sub>
</div>

## Nguồn tải được hỗ trợ

| Loại | Chi tiết |
|---|---|
| Web | HTTP, HTTPS, WebDAV, Metalink, IPFS qua gateway |
| Máy chủ file | FTP, FTPS, SFTP |
| Torrent | Link magnet và file `.torrent`, chọn được file |
| Luồng | HLS (`.m3u8`), DASH (`.mpd`) |
| Trang video | YouTube, Facebook, Instagram, TikTok, X và các trang yt-dlp hỗ trợ |
| Link chia sẻ | File công khai trên Google Drive, Dropbox, OneDrive |

## Cài đặt

1. Tải ứng dụng từ [trang tải](https://codeforfee.github.io/CapyLoad/download.html) rồi chạy. Trang đó có hướng dẫn từng bước kèm hình cho cả ứng dụng và tiện ích.
2. Bộ cài chưa có chứng chỉ ký số nên Windows có thể cảnh báo. Chọn **Thông tin thêm**, rồi **Vẫn chạy**.
3. Các bản sau được báo ngay trong ứng dụng. Bản cập nhật chỉ được cài khi chữ ký hợp lệ.

### Tiện ích trình duyệt

1. Trong CapyLoad, vào **Cài đặt**, bấm **Mở thư mục** ở dòng tiện ích.
2. Mở `chrome://extensions` hoặc `edge://extensions`, bật **Chế độ dành cho nhà phát triển**.
3. Chọn **Tải tiện ích đã giải nén** rồi chọn thư mục đó.

Chỉ làm một lần. Khi ứng dụng cập nhật, từ cửa sổ hay từ nút trong tiện ích, tiện ích tự nạp bản mới.
Trang tải cũng có tiện ích dạng zip, nhưng bản nạp từ zip không tự cập nhật.

## Hiệu năng

| Bài đo | CapyLoad | aria2 `-x16` |
|---|---:|---:|
| 512 MB, máy chủ giả lập, trễ 100 ms, 3 MB/s mỗi kết nối | **3,4 giây** | 11,7 giây |

CapyLoad nhanh hơn khi máy chủ giới hạn từng kết nối nhưng cho mở nhiều. Nếu máy chủ chỉ cho một hai kết nối, tốc độ ngang các phần mềm khác. Không phần mềm nào vượt được đường truyền của bạn hay giới hạn của máy chủ.

Khi khởi động dưới khay, ứng dụng dùng khoảng 5 MB RAM: giao diện chỉ được nạp khi bạn mở cửa sổ.

## Riêng tư và bảo mật

- Ứng dụng liên lạc với GitHub để kiểm tra bản mới. Ngoài ra chỉ kết nối tới nơi lượt tải của bạn cần.
- Mật khẩu và cookie lưu lại được mã hóa bằng Windows DPAPI.
- File tải xong mang dấu “tải từ Internet” của Windows để Defender và SmartScreen vẫn kiểm tra.
- Trình duyệt nói chuyện với ứng dụng qua named pipe mà chỉ tài khoản Windows của bạn mở được.

## Giới hạn

- Windows 10 và 11, 64-bit. Tiện ích hỗ trợ Chrome và Edge.
- Không hỗ trợ video có DRM, không vượt CAPTCHA hay hạn mức trả phí.
- Các trang video thay đổi thường xuyên. Trang nào không tải được, xin [báo lại](https://github.com/CodeForFee/CapyLoad/issues).

Chỉ tải những nội dung bạn có quyền lưu giữ.

## Build từ mã nguồn

Cần có: Windows, [Rust](https://rustup.rs) (stable, MSVC), Visual Studio Build Tools, Node.js và pnpm.

```powershell
pnpm install
pnpm tools        # yt-dlp, FFmpeg và QuickJS, có kiểm mã băm
pnpm tauri dev
```

Kiểm thử:

```powershell
cargo test --workspace
node scripts/test-media.mjs
```

Test dùng mạng thật được đánh dấu `ignored`.

| Thư mục | Nội dung |
|---|---|
| `crates/engine` | Engine tải, không phụ thuộc Tauri |
| `src-tauri` | Ứng dụng Windows: khay, cầu nối trình duyệt, cập nhật |
| `ui` | Giao diện, Svelte 5 |
| `extension` | Tiện ích Chrome và Edge, Manifest V3 |
| `docs` | Trang giới thiệu và trang tải. `pnpm demo` dựng lại bản dùng thử của app trên trang |

<details>
<summary>Phát hành</summary>

1. Tăng phiên bản trong `Cargo.toml`, `src-tauri/tauri.conf.json`, `package.json` và `extension/manifest.json`.
2. Chạy `pnpm release "Nội dung thay đổi"`, rồi chạy lệnh `gh release create` được in ra.
3. Phát hành xong mới đẩy `docs` lên `main`: trang tải trỏ thẳng tới bộ cài của bản đó.

`latest.json` trong bản phát hành là nơi ứng dụng đã cài tìm bản mới và chữ ký của nó. Đừng xóa.

Khóa ký nằm ngoài repo. Mất khóa thì các máy đã cài không cập nhật được nữa.

</details>

## Ghi nhận

CapyLoad đi kèm [yt-dlp](https://github.com/yt-dlp/yt-dlp), [FFmpeg](https://ffmpeg.org) và [QuickJS-NG](https://github.com/quickjs-ng/quickjs) nguyên bản, chạy như các chương trình riêng theo giấy phép của chúng. Xem [THIRD_PARTY.txt](src-tauri/THIRD_PARTY.txt).
