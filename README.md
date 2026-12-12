# Messenger cho macOS (Rust + WKWebView)

Ứng dụng macOS native siêu nhẹ viết bằng **Rust** (`tao` + `wry` + `tray-icon` + `objc2-app-kit`), dùng trực tiếp `WKWebView` tích hợp sẵn của macOS thay cho Chromium/Electron.

## Tính năng chính

- **Nhẹ & nhanh**: Dùng WKWebView của hệ điều hành, kích thước file `.app` chỉ vài MB thay vì hàng trăm MB.
- **Chỉ dùng để chat & tràn viền**:
  - Tự động ẩn thanh banner/menu của Facebook và bỏ viền đệm thừa để khung chat tràn sát 4 cạnh cửa sổ.
  - Chặn chuyển hướng sang bảng tin, Video/Reels, Marketplace, Nhóm, Trò chơi hoặc trang cá nhân Facebook (chỉ cho phép nhắn tin, gọi thoại/video và luồng đăng nhập/xác thực).
  - Thanh chân cố định `40px` ở đáy cột danh sách chat chứa nút **Đăng xuất** (đồng bộ thêm trong menu **Messenger → Đăng xuất Facebook...** và menu Tray).
- **Tích hợp macOS**:
  - Dock badge và tooltip thanh menu (Tray) hiển thị số tin nhắn chưa đọc.
  - Lưu vị trí và kích thước cửa sổ tại `~/Library/Application Support/messenger-mac-rs/window-state.json`.
  - Bấm `Cmd+W` hoặc nút đỏ để ẩn cửa sổ xuống nền; bấm biểu tượng trên Dock hoặc thanh menu để mở lại ngay.

## Phím tắt

| Phím tắt | Tác dụng |
| --- | --- |
| `Cmd + 1` | Quay về trang tin nhắn chính |
| `Cmd + R` | Tải lại trang |
| `Cmd + =` / `Cmd + -` / `Cmd + 0` | Phóng to / Thu nhỏ / Mặc định |
| `Cmd + [` / `Cmd + ]` | Quay lại / Đi tiếp |
| `Cmd + W` | Ẩn cửa sổ xuống nền |
| `Cmd + Q` | Thoát hoàn toàn ứng dụng |

## Chạy thử & đóng gói `.app`

```bash
cargo test
cargo run --release
./scripts/package-mac.sh
```

Sau khi đóng gói, ứng dụng hoàn chỉnh nằm tại `dist/Messenger.app`.
