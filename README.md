<p align="center"><img src="assets/logo/camgrove.svg" width="112" alt=""></p>

# camgrove

A light client for Reolink cameras, written in Rust, for Android, Windows and Linux. It is meant for phones that are no
longer new, and for people who want the siren, the e-mail alerts and the live picture one tap away.

> **Not yet tried with a real camera**, only with simulated ones that speak the same protocol. In the desktop program,
> alerts, talking and the connection with the hub are written but not yet tried. There are no releases: it has to be built.

## What it does

**Everything at once.** Siren, spotlight, e-mail alerts, siren on alarm, recording and privacy are turned on or off in all
the cameras with one tap, or in a group of them. A camera can be left out of any of these. A *mode* does several of them
together ("Night"), and a *guard* does them by itself: when somebody is seen at the gate at night, light up the yard.

**Live.** H.264 and H.265 decoded by the phone, with sound, without recording anything, and saying what the video *really*
is: size, pictures per second and bitrate, measured and not declared. Photo, recording in the phone, talking through the
camera, moving it, zoom, places it remembers. Or all the cameras at once.

**Alerts without a cloud.** With the photo, as a notification or as a phone call that fills the screen of a locked phone;
each camera can have its own way. They are kept encrypted in the phone.

**Recordings** of the camera's card or disk: by day, with what was seen, forwards at up to 8×, saved as MP4.

**All the settings** in one page for each camera, and an advanced editor for everything else that the camera keeps: mail
server, FTP, schedules painted over a week, detection zones painted over the picture, timelapse, patrols, chimes, scenes.

**A lock** with fingerprint, face or PIN, off by default.

| | Android 10+ | Windows, Linux | Terminal |
|---|:-:|:-:|:-:|
| Siren, switches, groups, modes, guards | ✓ | ✓ | ✓ (no guards) |
| Live video and sound | ✓ | ✓ | measures it |
| Talking | ✓ | ✓ | |
| Alerts | ✓ | ✓ | ✓ |
| Recordings | ✓ | ✓ | ✓ |
| Settings | ✓ | ✓ | ✓ (not the advanced ones) |
| Being the hub | | | ✓ |

## The hub: from outside, without opening the cameras

    camgrove hub --pair "Ana's phone"

It runs in any computer that is always on, holds the only connection with each camera, and prints a QR code that the app
scans. Phones talk only with it, over TLS 1.3 with the hybrid post-quantum key exchange X25519MLKEM768 and nothing older;
each phone has its own key, which can be taken away. One port is opened in the router, the hub's, and never those of the
cameras. However many look, each camera sends its video once.

## What it does not do

- Remote access through Reolink's own servers (by the camera's UID). The hub is for that.
- Alerts from a camera with a battery while it sleeps: it would have to stay connected, and the battery would last days.
  Its own e-mail alerts do work, and camgrove configures them.
- Cameras tied to a Reolink account that refuse a local user.

## Building

Rust 1.95 or later.

    cargo test --workspace --exclude camgrove-desktop     # library, hub and terminal
    cargo run -p camgrove -- demo                         # two simulated cameras, to try the apps

- **Android**: Android SDK and NDK, JDK 21, `cargo install cargo-ndk`; then `./gradlew :app:assembleDebug` in `android`.
- **Windows**: `scripts\build-windows.ps1` builds FFmpeg with vcpkg the first time, and links it in.
- **Linux**: `libasound2-dev libclang-dev libavcodec-dev libavutil-dev pkg-config`, then `cargo build -p camgrove-desktop`.

## How it is made

| | |
|---|---|
| `crates/baichuan` | The protocol of the cameras, over TCP and UDP, and the simulated camera |
| `crates/core` | The home: many cameras, groups, alerts, the hub and its encryption |
| `crates/cli` | The terminal program, which is also the hub |
| `crates/desktop` | The program for Windows and Linux: egui, and FFmpeg to decode |
| `crates/android`, `android` | The app: Rust below, Jetpack Compose above, the decoder of the phone |

## Security

See [SECURITY.md](SECURITY.md), which also says how to tell about a problem in private.

## Thanks

To [reolink_aio](https://github.com/starkillerOG/reolink_aio), whose public code documents most of the protocol. See
[THIRD_PARTY.md](THIRD_PARTY.md).

camgrove is not made, endorsed or supported by Reolink. The name is only used to say which cameras it works with.

## License

[GPL-3.0-or-later](LICENSE)
