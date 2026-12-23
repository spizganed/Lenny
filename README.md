# Lenny

Your phone's camera as a real webcam on Windows 11 and Linux. Over Wi-Fi or a cable. No account, no ads, no watermark.

**Version 2 is being written from scratch on this branch and is not ready to use.** It has a native Android app
(Kotlin, Jetpack Compose) and a native desktop app (Rust, GPUI).

Version 1 works today: get it from the [releases](../../releases). Its code is on the [`legacy`](../../tree/legacy)
branch.

## Layout

| Folder | What |
| --- | --- |
| `android/` | The phone app. Build: `./gradlew :app:assembleDebug` |
| `crates/lenny-proto` | The [protocol](docs/protocol.md) between phone and computer |
| `crates/lenny-engine` | The desktop side without a window: phones, video, the system camera |
| `docs/adr/` | Decisions, also the ones of version 1 |

## License

[GPL-3.0](LICENSE)
