# Lenny

Use your Android phone as a webcam on Windows 11 and Linux, over Wi-Fi or a USB cable. Up to 4K, no account, no ads, no watermark.

**[Website](https://spizganed.github.io/Lenny/)** · **[Download](https://github.com/spizganed/Lenny/releases/latest)** · [Questions](https://spizganed.github.io/Lenny/#faq)

![Lenny on the computer, showing the live camera of the phone](docs/img/desktop-live.webp)

<p align="center">
  <img src="docs/img/phone-home.webp" width="30%" alt="Lenny on Android, looking for a computer">
  <img src="docs/img/phone-live.webp" width="30%" alt="Lenny on Android with the camera live">
  <img src="docs/img/phone-controls.webp" width="30%" alt="Lenny on Android with the brightness dial open">
</p>

## Highlights

- **Native apps on both sides:** Kotlin + Jetpack Compose on Android, Rust + GPUI on Windows 11 and Linux.
- **Hardware-accelerated:** NVDEC, VA-API, and D3D11VA decoding with a minimal bundled FFmpeg (H.264 & HEVC).
- **Works in every call app:** Windows 11 Media Foundation virtual camera, Linux PipeWire + v4l2loopback, and a native **OBS Studio** source plugin.
- **Encrypted & local:** TLS 1.3 with per-install certificates, QR code pairing, and automatic LAN/USB discovery.
- **Full camera controls:** lenses, smooth zoom, ISO, shutter, focus, white balance, mirror, rotate, crop, pause card, and an optional companion cat.

Download installers, AppImage, and the Android APK from [Releases](../../releases). Version 1 stays on the [`legacy`](../../tree/legacy) branch.

## Layout

| Folder | What |
| --- | --- |
| `android/` | Android app (`./gradlew :app:assembleDebug`) |
| `crates/lenny-proto` | Wire [protocol](docs/protocol.md) between phone and computer |
| `crates/lenny-engine` | Networking, TLS, hardware decode, and virtual camera pipeline |
| `crates/lenny-desktop` | GPUI desktop app |
| `crates/lenny-camera` / `lenny-camera-win` | PipeWire, v4l2loopback, and Windows Media Foundation virtual camera |
| `crates/lenny-obs` | Native OBS Studio source plugin |
| `packaging/` | Cut-down FFmpeg builder, Linux AppImage, and Windows Inno Setup installer |

## License

[GPL-3.0](LICENSE)
