# Third-party code

Bot Central builds on these open-source projects. Their licenses apply to their code.

| Project | Used for | License |
|---|---|---|
| [azalea](https://github.com/azalea-rs/azalea) | Java Edition bots | MIT |
| [bedrock-rs](https://github.com/bedrock-crustaceans/bedrock-rs) | Bedrock protocol, copy in `vendor/bedrock-rs` | Apache-2.0 |
| [nethernet](https://github.com/bedrock-crustaceans/nethernet) | Bedrock NetherNet/WebRTC transport, copy in `vendor/nethernet` | Apache-2.0 |
| [egui / eframe](https://github.com/emilk/egui) | user interface | MIT or Apache-2.0 |
| [tokio](https://github.com/tokio-rs/tokio) | async runtime | MIT |

Changes to the vendored copies:
- `vendor/bedrock-rs`: `rsa` version in `Cargo.toml`; `NetherNetConnection::connect_http_with_identity` added.
- `vendor/nethernet`: `rsa` version in `Cargo.toml`; `ServerIdentity::with_fixed_token` added
  (signs the connection offer with the player's own Minecraft token).

The full dependency list with versions is in `Cargo.lock`.

Minecraft is a trademark of Mojang/Microsoft. This project is not affiliated with them.
