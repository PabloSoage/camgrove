# garita

A light client for Reolink cameras, written in Rust. It is meant for phones that are no longer new, and for people who
want the siren, the e-mail alerts and the live picture one tap away.

> **Early work.** What exists today is the library that talks with the cameras, tested against a simulated camera and not
> yet against a real one. There is no app to install yet.

## What works

`crates/baichuan` speaks the cameras' own protocol (TCP port 9000) over a single connection:

- login, name, model and firmware;
- live video (H.264 and H.265) and audio, main and small stream, without recording anything;
- photos;
- events as they happen: motion, people, vehicles, animals, the bell;
- siren, spotlight, and turning e-mail, notifications, recording and siren-on-alarm on and off;
- how each stream is really set: resolution, pictures per second, bitrate and codec.

## Building

    cargo test --workspace

Rust 1.95 or later.

## Thanks

To [reolink_aio](https://github.com/starkillerOG/reolink_aio), whose public code documents most of the protocol. See
[THIRD_PARTY.md](THIRD_PARTY.md).

garita is not made, endorsed or supported by Reolink. The name is only used to say which cameras it works with.

## License

[GPL-3.0-or-later](LICENSE)
