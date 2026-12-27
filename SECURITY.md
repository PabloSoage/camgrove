# Security

Please tell about problems in private, with
[Report a vulnerability](https://github.com/PabloSoage/camgrove/security/advisories/new), and not in an issue. Only the last
version gets corrections.

## What to expect

- **Between the cameras and camgrove**: a protocol of Reolink's own with weak encryption, a fixed key for the login and then
  AES-128 with a fixed start and a key made from the password with MD5. camgrove cannot change what the camera speaks. **Do
  not open the ports of a camera to the internet.**
- **Between the hub and the apps**: TLS 1.3 only, with X25519MLKEM768 only, for everything: orders, alerts, video and
  voice. The app accepts one certificate, the one whose fingerprint was in the pairing code. Each phone has a random key of
  256 bits, of which the hub keeps only a hash. The pairing code is a secret: whoever has it enters.
- **In the phone**: passwords of the cameras, keys and alerts are encrypted with a key that the Android Keystore holds, and
  left out of the backups. The lock hides the app from whoever holds the phone unlocked; it is not another encryption.
- **In a computer**: the desktop program encrypts its settings and alerts in Windows, with a key that Windows keeps for the
  user (DPAPI). In Linux, and in the hub everywhere, the file has the passwords of the cameras as they are; in Linux only
  its owner can read it.
- `cargo deny` looks for known vulnerabilities in the libraries at every change and every week, and the actions of the
  workflows are fixed to one commit.
