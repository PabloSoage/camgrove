# Work of others

- **[reolink_aio](https://github.com/starkillerOG/reolink_aio)**, MIT, © starkillerOG and contributors. The numbers and
  documents of most messages in `crates/baichuan`, and the conversation over UDP, were learned from it. No code was copied.
- **[FFmpeg](https://ffmpeg.org)**, LGPL-2.1-or-later. The desktop program decodes with it. In Windows it is linked in, from
  the sources and with the options of `vcpkg.json`; in Linux it is the one of the system.
- **[Jetpack Compose and AndroidX](https://developer.android.com/jetpack)**, Apache-2.0, in the Android app.

The Rust libraries that camgrove uses are in `Cargo.lock`; `cargo deny check` verifies their licenses.
