# Security

Please tell about problems in private, with
[Report a vulnerability](https://github.com/PabloSoage/garita/security/advisories/new), and not in an issue. Only the last
version gets corrections.

## What to expect

- Reolink cameras speak a protocol of their own with weak encryption: a fixed key for the login, then AES-128 with a fixed
  start and a key made from the password with MD5. garita cannot change what the camera speaks. **Do not open port 9000 of a
  camera to the internet.**
- `cargo deny` looks for known vulnerabilities in the libraries at every change and every week, and the actions of the
  workflows are fixed to one commit.
