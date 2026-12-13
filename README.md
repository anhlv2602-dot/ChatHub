# ChatHub cho Android — Hộp thư chung Messenger & Zalo

Ứng dụng Android native viết bằng **Kotlin + Jetpack Compose (Material 3)**, gom tin nhắn mới từ ứng dụng **Messenger** (`com.facebook.orca`) và **Zalo** (`com.zing.zalo`) đã cài sẵn trên điện thoại vào một hộp thư chung duy nhất thông qua `NotificationListenerService` + `RemoteInput`.

## Điểm nổi bật
- **100% cục bộ & riêng tư**: Không khai báo quyền `INTERNET`, bật `android:allowBackup="false"` — dữ liệu tin nhắn không bao giờ rời khỏi máy.
- **0 xung đột phiên với ChatHub macOS**: Không dùng Zalo Web nên không bao giờ tranh phiên đăng nhập với máy Mac; không tốn pin chạy nền 24/7.
- **Trả lời nhanh trực tiếp (`RemoteInput`) & Nhảy thẳng vào app gốc**:
  - Chạm bất kỳ dòng hội thoại nào để mở thẳng đúng cuộc trò chuyện trong **Messenger** / **Zalo** gốc (`contentIntent`, có giữ cache khi thông báo vừa đóng).
  - Nút **Trả lời nhanh** (`↩`) trượt lên khung `QuickReplySheet` gọn nhẹ ngay trên danh sách (xem tin nhắn gần nhất, chọn câu mẫu 1 chạm, gửi trực tiếp qua `RemoteInput`).
  - Thông báo nổi (`Heads-up`) & âm báo thống nhất; đọc trên máy Mac hoặc app gốc (`REASON_APP_CANCEL`) tự động xóa chấm chưa đọc trong ChatHub.
- **Tối ưu màn hình gập (Foldable Adaptive UI)**:
  - Màn hình ngoài (`< 600dp`): danh sách điều phối 1 cột gọn gàng theo ngôn ngữ thiết kế ChatHub macOS.
  - Màn hình trong mở rộng (`>= 600dp`, như HONOR Magic V5): tự động căn giữa cột đọc tối ưu (`max 680dp`), không có khoảng trống thừa.
- **Chống lặp, chống bỏ sót & Bảo toàn tin thu hồi**:
  - Khử trùng lặp khi Zalo/Messenger re-post mảng `MessagingStyle`, nhận diện cả tin nhắn từ người lạ / phản hồi / nhắc tên tiêu đề chung, và gắn nhãn *"Đã thu hồi trên app gốc"* thay vì xóa mất nội dung đã ghi nhận.
- **Live Notification Inspector**: Xem metadata 35 thông báo gần nhất ngay trong Cài đặt để kiểm chứng và hiệu chỉnh thực tế trên từng dòng máy.

## Build & Cài đặt qua ADB

```bash
export JAVA_HOME="$HOME/Library/Android/sdk/jdk-17/Home"
export ANDROID_HOME="$HOME/Library/Android/sdk"
export PATH="$JAVA_HOME/bin:$PATH"

./gradlew testDebugUnitTest
./gradlew assembleDebug
"$ANDROID_HOME/platform-tools/adb" install -r app/build/outputs/apk/debug/app-debug.apk
```
