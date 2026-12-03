# CapyLoad

Trình quản lý tải miễn phí cho Windows 10/11: nhanh, nhẹ, một màu. Tauri 2 + Rust, Svelte 5.

- Trang giới thiệu: https://codeforfee.github.io/CapyLoad/
- Tải về: https://github.com/CodeForFee/CapyLoad/releases/latest

HTTP(S) đa luồng, FTP/FTPS, SFTP, WebDAV, torrent/magnet, HLS, DASH, trang video, Metalink, link chia sẻ công khai.

## Chạy

```powershell
pnpm install
pnpm tools        # yt-dlp, ffmpeg, QuickJS vào src-tauri/tools, có kiểm mã băm
pnpm tauri dev
```

## Kiểm thử

```powershell
cargo test --workspace
```

Test dùng mạng thật nằm sau `--ignored`.

## Phát hành

1. Tăng `version` trong `Cargo.toml`, `src-tauri/tauri.conf.json`, `package.json`.
2. `pnpm release "Nội dung thay đổi"`, rồi chạy lệnh `gh release create` được in ra.

Khóa ký nằm ở `~/.tauri/capyload.key`, không bao giờ đưa vào repo. Mất khóa thì các máy đã cài không cập nhật được nữa.

## Cấu trúc

- `crates/engine`: toàn bộ logic tải, không phụ thuộc Tauri
- `src-tauri`: vỏ app, khay, cầu nối trình duyệt, cập nhật
- `ui`: giao diện
- `extension`: tiện ích Chrome/Edge (MV3)
- `docs`: trang giới thiệu (GitHub Pages)
