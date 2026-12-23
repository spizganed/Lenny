# ADR-0012: Version 2 from scratch

Status: accepted. Supersedes 0002, 0003, 0005, 0006, 0007, 0008 and 0009.

- **Phone:** Kotlin and Jetpack Compose only, with the protocol in Kotlin. No Flutter, no native library.
- **Desktop:** Rust and GPUI, one process. The engine is a crate without GPUI.
- **Protocol 2:** two TLS connections with a pinned certificate, JSON for control. The phone still connects to the
  computer (0001).
- **Windows 11 only.** Its Media Foundation camera also shows up in DirectShow apps, so there is no DirectShow filter,
  and the camera itself creates the shared memory, so there is no service.
- **No list of phone models.** The phone measures what works and tells the computer.
