# Lenny protocol 2

The code is the detail: [`message.rs`](../crates/lenny-proto/src/message.rs) and
[`video.rs`](../crates/lenny-proto/src/video.rs). The files in [`protocol/vectors`](../protocol/vectors) test the
Rust side and the Kotlin side against the same bytes.

## Connections

The phone opens two TLS 1.3 connections to port 47474 of the computer. Over USB it opens them to its own port 47474,
which `adb reverse` carries to the computer. USB tethering needs no adb: it is one more network, and `usb` in the `hello`
says that it is a cable.

- **Control:** a `u32` little-endian length (at most 256 KiB), then one JSON object with its type in `t`.
- **Video:** first one control message, `video` with the session of the `welcome`. After it only video packets: a
  20-byte header and the bytes of the encoder (Annex B).

The computer has a self-signed certificate. The phone gets its SHA-256 from the QR code or from discovery, and
accepts no other.

## Finding a computer

The phone sends the UDP text `LENNY?2` to port 47474, as a broadcast. Each computer answers with a link without hosts
and token; the sender of the answer is the host. The QR code has the same link with both:

    lenny://c?v=2&p=47474&f=<fingerprint>&h=<ip>,<ip>&t=<token>&n=<name>

Fingerprint and token are base64url without padding. The token is random, works once and for 90 seconds.

## Start

    phone     computer
    hello ->                 with a token (QR code) or a secret (paired before), or neither
          <- pending         neither: the user has to allow the phone
          <- welcome         with a new secret after a new pairing
    video ->                 on the second connection
    caps, state, status, phone ->

A refused phone gets `bye` with the reason. After `closing`, or no reason at all, the phone connects again: at once,
then after 250 ms, 500 ms, 1 s and then every 2 s. After `user`, `version`, `denied`, `expired`
and `busy` it stops. An unknown reason counts as none.

A phone that comes back with its secret replaces its own old connection. So it can come back at once after a break, or
move from Wi-Fi to a cable. `busy` means another phone.

## Rules

- The phone owns the camera state. `set` asks for a change, `state` is what the camera does. Both screens draw `state`.
- `state.ack` is the last `set` in it, so a slider does not jump back while newer changes are on the way.
- `state.paused`: the user hides. The phone sends no video and its camera is off; other apps get a card, with the cat when
  `state.cat` is on. Both sides can start and end it.
- Unknown messages, fields and codecs are skipped. `proto` must be equal on both sides, or `bye` with `version`.
- The computer sends `ping` each second. 3 seconds without any byte: the link is dead.
- `seq` counts encoded frames. After a gap the computer waits for a keyframe, and asks for one after 300 ms.
- The computer sends `got` every 100 ms, with the delay up to the decoded picture. When frames wait for more than 150 ms, the phone drops them all, sends a
  keyframe and lowers the bitrate.
