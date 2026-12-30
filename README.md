# TOKORA

Trình xem TikTok Web gọn nhẹ cho Windows, viết bằng Rust, Tauri 2 và WebView2.

*A lightweight desktop viewer for TikTok Web on Windows (Rust, Tauri 2, WebView2).*

> **Không chính thức.** TOKORA không liên kết, không được tài trợ hay xác nhận bởi TikTok hoặc ByteDance. "TikTok" là nhãn hiệu của chủ sở hữu tương ứng. Bạn tự chịu trách nhiệm tuân thủ điều khoản của TikTok khi dùng.
>
> *Unofficial. Not affiliated with or endorsed by TikTok or ByteDance.*

**Trạng thái:** bản thử nghiệm (prototype), chưa có bản phát hành ký số.

## Tính năng

- Ba chế độ xem: chuẩn, thu gọn, nổi (luôn trên cùng); toàn màn hình.
- Picture-in-Picture: chuyển video bằng lăn chuột, nút trên ô hoặc phím tắt; nhớ cỡ và vị trí.
- Tự chuyển video khi xem hết, hẹn giờ dừng.
- Khay hệ thống, tùy chọn ẩn xuống khay khi đóng.
- Phím tắt gán lại được; giao diện Tiếng Việt và English.

## Cách app can thiệp vào trang TikTok

App mở trang web TikTok thật, không dùng API riêng, không tải video, không giả user agent. Để có các tính năng trên, app chạy một số script nhỏ trong trang (`app/src-tauri/src/*.js`, và vài đoạn trong `webview.rs`): ẩn cột icon khi cửa sổ hẹp, dừng/phát video, Picture-in-Picture và chuyển video. Trang TikTok không gọi được lệnh nào của app.

Phiên đăng nhập do WebView2 lưu trên máy, tại `%LOCALAPPDATA%\TOKORA-M0`. App không thu thập hay gửi dữ liệu đi nơi khác.

Trong lúc Picture-in-Picture mở, app theo dõi con lăn chuột trên toàn hệ thống (chỉ xử lý khi con trỏ nằm trên ô) và giữ hai phím tắt toàn hệ thống. Cả hai tắt được trong Cài đặt.

## Build

Cần Windows 11, WebView2 Runtime, [Rust](https://rustup.rs) (MSVC), Visual Studio Build Tools và Node.js 24.

```powershell
cd app
npm install
npm run app               # chạy bản dev
npm run tauri -- build    # exe và bộ cài NSIS
```

## Test

```powershell
cargo test --manifest-path src-tauri/Cargo.toml
npm run test:narrow
npm run test:ipc          # các test dưới đây cần bản release đã build
npm run test:minimize
npm run test:pip          # gửi phím và chuột thật, đừng thao tác máy lúc chạy
npm run test:settings
npm run test:extras
```

## Giấy phép

[MIT](LICENSE).
