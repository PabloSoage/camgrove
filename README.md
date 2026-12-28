<p align="center"><img src="assets/logo/camgrove.svg" width="112" alt=""></p>

# camgrove

A light client for Reolink cameras, written in Rust, for Android, iOS, Windows, macOS and Linux. It is meant for phones
that are no longer new, and for people who want the siren, the e-mail alerts and the live picture one tap away.

> **Tried with two real recorders so far**, both RLN8-410, from outside and by their UID: entering, live video, photos and
> reading their settings, and listing and playing what they recorded on other days. Everything else, changing settings
> included, has only been tried with simulated cameras that speak the same
> protocol. The iPhone app has only run in a simulator, and the Mac one has only been built and tested by GitHub.

## Installing

From the [last release](https://github.com/PabloSoage/camgrove/releases/latest):

| | File | |
|---|---|---|
| **Android** 10+ | `android-arm64-v8a.apk`; in old 32-bit phones, `android-armeabi-v7a.apk` | Allow installing from the browser. After that it updates itself. |
| **Windows** 64-bit | `windows-x64.zip` | Unzip it and open `camgrove-desktop.exe`. It is not signed, so Windows asks the first time. |
| **macOS** 11+, Apple silicon | `macos-arm64.zip` | Not notarized: the first time, allow it in System Settings, Privacy & Security. |
| **iOS** 16+ | `ios-unsigned.ipa` | With AltStore or SideStore, which sign it with your Apple ID. |
| **Linux** 64-bit | `linux-x64.tar.gz` | Unpack it and run `camgrove-desktop`. |

`camgrove`, in the same packages for computers, is the terminal program and the hub.

## What it does

**Everything at once.** Siren, spotlight, e-mail alerts, siren on alarm, recording and privacy are turned on or off in all
the cameras with one tap, or in a group of them. Where a recorder has its own switch above those of its cameras, as for
the e-mail, that one is moved too, and the app says when it is what keeps the e-mails from being sent. A camera can be left out of any of these. A *mode* does several of them
together ("Night"), and a *guard* does them by itself: when somebody is seen at the gate at night, light up the yard.

**Live.** H.264 and H.265 decoded by the phone, with sound, without recording anything, and saying what the video
*really* is: size, pictures per second and bitrate, measured and not declared. Photo, recording in the phone, talking
through the camera, moving it, zoom, places it remembers, its rounds, its other lens if it has two, and recording in its
own card right now. Or all the cameras at once.

**Alerts without a cloud.** With the photo, as a notification or as a phone call that fills the screen of a locked phone;
each camera can have its own way. They are kept encrypted in the phone.

**Recordings** of the camera's card or disk: by day, each event with what made it (plain motion, people, animals, vehicles…)
and a filter of each, forwards at up to 8×, in the light quality or in
the best one, saved as MP4.

**What it looks for**, apart for movement, people, vehicles and animals: how sensitive it is, the alarm delay (how
long they have to be there before it alerts), how big they have to be, where it looks, painted over the picture, and at which hours it records, warns or sounds.
What is set in one camera can be copied to the others.

**Several recorders** together, each with its cameras and its own page: main switches, disks, a test e-mail, its name, its
clock, restarting and updating it. A camera can be taken away from the app and brought back; its channel can only be
freed in the screen of the recorder, as Reolink offers no way to do it from outside.

**All the settings**, in pages. Of each camera: picture, exposure, text over the video, lights, sound, recording. Of each
device: mail server, FTP, clock and summer time, weekly restart, network, ports, domain name. And an advanced editor for
everything else that it keeps, as timelapse or patrols.

**Hidden areas**, drawn over the picture: what they cover is not seen by anybody, live or recorded. A camera that turns keeps
each one with the place it was looking at, so there they are only turned on and off.

**Adding a device with its QR**, the one on its sticker or the one that the Reolink app shows when sharing it: with the camera
of the phone, or in a picture.

**Who can enter** each camera: its users, with their passwords and what they may do.

**A lock** with fingerprint, face or PIN, off by default.

**Updates.** It says when there is a new version, with what is new, and downloads it if it is the file that GitHub published;
on Android, only if it is signed with the same key. On an iPhone it opens the page of the release.

| | Android 10+ | iOS 16+ | Windows, macOS, Linux | Terminal |
|---|:-:|:-:|:-:|:-:|
| Siren, switches, groups | ✓ | ✓ | ✓ | ✓ |
| Making modes and guards | ✓ | ✓ | ✓ | modes |
| Hidden areas | ✓ | ✓ | ✓ | as numbers |
| Reading the QR of a device | ✓ | ✓ | | |
| Live video and sound | ✓ | ✓ | ✓ | measures it |
| Talking | ✓ | ✓ | ✓ | |
| Alerts | ✓ | only while it is open | while it is open | ✓ |
| Recordings | ✓ | ✓ | ✓ | ✓ |
| Detection, and managing recorders | ✓ | ✓ | ✓ | without painting |
| Settings | ✓ | ✓ | ✓ | not the advanced ones |
| Tells when there is a new version | ✓ | ✓ | ✓ | |
| Being the hub | | | | ✓ |

## The hub: from outside, without opening the cameras

    camgrove hub --pair "Ana's phone"

It runs in any computer that is always on, holds the only connection with each camera, and prints a QR code that the app
scans. Phones talk only with it, over TLS 1.3 with the hybrid post-quantum key exchange X25519MLKEM768 and nothing older;
each phone has its own key, which can be taken away. One port is opened in the router, the hub's, and never those of the
cameras. However many look, each camera sends its video once.

**Cameras with a battery** sleep, and nobody can stay connected to them. With `camgrove hub --mail 0.0.0.0:2525` the hub
takes the e-mails that they send when they wake up, and makes of each an alert with its photo. The app sets the camera up
with one tap.

**Without a hub**, a camera can also be reached from outside by its UID, through Reolink's servers, as the official app
does. It is off until it is turned on for each camera, or the camera is added by its UID. The protection is then only that
of the camera: see [SECURITY.md](SECURITY.md). When Reolink's relay has to pass it on, each connection carries some
2 Mbit/s: enough for the smooth picture of every camera at once, as each has its own, but not for the best quality.

## What it does not do

- Signing in with a Reolink account. What a camera asks for is its own user and password.
- Alerts in an iPhone with the app closed: Apple only lets them through its servers, with a paid account.
- Cameras tied to a Reolink account that refuse a local user.

## Building

Rust 1.95 or later.

    cargo test --workspace --exclude camgrove-desktop     # library, hub and terminal
    cargo run -p camgrove -- demo                         # a camera and two recorders, simulated

- **Android**: Android SDK and NDK, JDK 21, `cargo install cargo-ndk`; then `./gradlew :app:assembleDebug` in `android`.
- **Windows**: `scripts\build-windows.ps1` builds FFmpeg with vcpkg the first time, and links it in.
- **macOS**: `scripts/build-desktop.sh` does the same, and `scripts/package-macos.sh` makes `Camgrove.app`.
- **iOS**: in a Mac, `ios/build.sh device`, and XcodeGen in `ios`.
- **Linux**: `libasound2-dev libclang-dev libavcodec-dev libavutil-dev pkg-config`, then `cargo build -p camgrove-desktop`.
  `scripts/build-desktop.sh` links FFmpeg in.

## How it is made

| | |
|---|---|
| `crates/baichuan` | The protocol of the cameras, over TCP and UDP, and the simulated camera |
| `crates/core` | The home: many cameras, groups, alerts, the hub and its encryption |
| `crates/cli` | The terminal program, which is also the hub |
| `crates/desktop` | The program for Windows, macOS and Linux: egui, and FFmpeg to decode |
| `crates/android`, `android` | The app: Rust below, Jetpack Compose above, the decoder of the phone |
| `crates/ios`, `ios` | The same with SwiftUI |

## Security

See [SECURITY.md](SECURITY.md), which also says how to tell about a problem in private.

## Thanks

To [reolink_aio](https://github.com/starkillerOG/reolink_aio), whose public code documents most of the protocol. See
[THIRD_PARTY.md](THIRD_PARTY.md).

camgrove is not made, endorsed or supported by Reolink. The name is only used to say which cameras it works with.

## License

[GPL-3.0-or-later](LICENSE)
