# ChatHub cho macOS — Messenger & Zalo (Rust + WKWebView)

Ứng dụng macOS native siêu nhẹ viết bằng **Rust** (`tao` + `wry` + `tray-icon` + `objc2-web-kit` + `objc2-app-kit`), gộp **Facebook Messenger** và **Zalo** trong một cửa sổ duy nhất dùng trực tiếp `WKWebView` tích hợp sẵn của macOS thay cho Electron/Chromium.

## Tính năng chính

- **Gộp 2 nền tảng trong 1 cửa sổ macOS native liền mạch**:
  - Thanh tiêu đề hợp nhất **Unified macOS Titlebar (`40px`)** tích hợp bộ chuyển đổi segmented **Tất cả (`Cmd + 1`) / Messenger (`Cmd + 2`) / Zalo (`Cmd + 3`)** đặt chính giữa; tab **Tất cả (Unified Inbox)** hợp nhất danh sách hội thoại Messenger + Zalo theo thời gian thực với kiến trúc Overlay 0-reflow, tự ẩn khi xem ảnh toàn màn hình, giữ nguyên 100% tính năng chat gốc & E2EE.
  - Phiên đăng nhập tách biệt hoàn toàn (`WKWebsiteDataStore` riêng trên macOS 14+, hoặc xóa chọn lọc theo domain trên macOS 13) — đăng xuất Messenger không ảnh hưởng Zalo và ngược lại.
- **Tối ưu giao diện & hiệu năng cho Messenger & Zalo**:
  - **Messenger**: Tự động ẩn thanh banner Facebook, ép phẳng khung chat & bảng thông tin tràn viền 4 cạnh bằng **FastDOM** (kèm đường kẻ phân tách `1px` và nút đóng `×` cho bảng thông tin), triệt dải thanh cuộn tím-xanh bằng `scrollbar-width: none`, cổng im lặng `700ms` lúc đang gõ/cuộn, và chặn chuyển hướng sang Bảng tin, Watch, Reels, Marketplace, Nhóm, Trò chơi.
  - **Zalo**: Chạy `chat.zalo.me` ổn định, tự đóng thanh nhắc "Tải Zalo PC" trên đầu trang, chống khóa phiên nền (App Nap guard + giữ trạng thái hiển thị + tự động kích hoạt lại tab khi cần), tự mở link ngoài bằng trình duyệt mặc định và tách đếm tin chưa đọc riêng.
  - **Mượt & tiết kiệm tài nguyên**: Chuyển tab tức thì bằng `pointerdown` không nháy trắng, khởi động lệch pha (staggered background warmup), lazy resize cho tab ẩn khi kéo giãn cửa sổ và diffing trạng thái topbar.
- **Tải file đính kèm trực tiếp vào `~/Downloads`**:
  - Hỗ trợ cả link tải có session cookie (`lookaside.fbsbx.com`, `cdn.fbsbx.com`, `*.zdn.vn`, `*.zadn.vn`) và file giải mã E2EE (`blob:`), tự chuẩn hóa tên file chống path traversal và tránh ghi đè `(1)`, `(2)` mà không làm rời màn hình chat.
- **Báo mất mạng thông minh & tự phục hồi**:
  - Bắt trực tiếp lỗi tải trang từ `WKNavigationDelegate` (tương thích hoàn toàn Proxy/VPN macOS) để hiển thị màn hình ngoại tuyến kèm nút **Thử lại** (`Cmd + R`), đồng thời tự reload khi tiến trình WebKit gặp sự cố.
- **Tích hợp macOS native**:
  - Bộ logo **Sapphire Twin Bubbles** chuẩn Apple macOS squircle (`icon.icns`) kèm Menu Bar template icon tự thích ứng Light/Dark.
  - Dock badge hiển thị tổng số tin nhắn chưa đọc; thanh tiêu đề hợp nhất và tooltip Tray tách rõ từng dịch vụ (`Messenger: X · Zalo: Y`).
  - Lưu vị trí, kích thước cửa sổ normal và tab đang mở tại `~/Library/Application Support/chathub-mac-rs/window-state.json` (ghi atomic có debounce 300ms).
  - `Cmd + W` đóng đúng cửa sổ popup gọi điện khi đang focus, hoặc ẩn cửa sổ chính xuống nền; bấm icon Dock/Tray để mở lại ngay.

## Phím tắt

| Phím tắt | Tác dụng |
| --- | --- |
| `Cmd + 1` | Chuyển sang Tất cả (Hộp thư chung Messenger & Zalo) |
| `Cmd + 2` | Chuyển sang Messenger |
| `Cmd + 3` | Chuyển sang Zalo |
| `Cmd + I` | Ẩn / Hiện bảng thông tin đoạn chat |
| `Cmd + \` | Ẩn / Hiện thanh điều hướng trái của Zalo (Danh bạ / Cloud / Cài đặt) |
| `Cmd + Shift + H` | Quay về trang chính của tab hiện tại |
| `Cmd + R` | Tải lại tab hiện tại (hoặc thử lại khi mất mạng) |
| `Cmd + =` / `Cmd + -` / `Cmd + 0` | Phóng to / Thu nhỏ / Mặc định |
| `Cmd + [` / `Cmd + ]` | Quay lại / Đi tiếp |
| `Cmd + W` | Đóng popup hiện tại hoặc ẩn cửa sổ chính xuống nền |
| `Cmd + Q` | Thoát hoàn toàn ứng dụng |

## Chạy thử & đóng gói `.app`

```bash
cargo test
cargo clippy --all-targets -- -D warnings
cargo run --release
./scripts/package-mac.sh
```

Sau khi đóng gói, ứng dụng hoàn chỉnh nằm tại `dist/ChatHub.app`. Bạn có thể truyền `CODESIGN_IDENTITY="Apple Development: ..."` trước `./scripts/package-mac.sh` nếu muốn giữ ổn định quyền Camera/Micro giữa các lần rebuild.
