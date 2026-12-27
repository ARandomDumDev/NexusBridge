<p align="center"><img src="assets/icon.png" width="160" alt="NexusBridge icon"></p>

# NexusBridge
**by NexusStudios.** Mod-like content for vanilla Minecraft clients, on [Pumpkin](https://pumpkinmc.org) servers.

Plugins register items and furniture. NexusBridge namespaces them, merges every asset into one
resource pack, and sends it to players. No client mods.

## Status (0.3.1)
| Works in 0.3.1 | Not yet |
|---|---|
| Custom items with their own models and textures | Custom full blocks |
| Furniture that rotates, seats, glows, hangs on walls or lies flat | Multi-block furniture, open/close states |
| Use-item callbacks to the owning plugin | Attack, eat, equip and tick callbacks |
| One merged pack, namespaced per plugin | Recipes, persistent config reload |
| Java clients | Bedrock clients |

## Install
1. Copy `dist/nexusbridge.wasm` into `plugins/`. Add `dist/nexus_ruby.wasm` for the example content.
2. Start the server and approve `fs.write.data`.
3. Serve the pack, from the server folder: `./nexusbridge-host` on Linux or `.\nexusbridge-host.exe` on Windows (x86_64 builds in `dist/`).
   Or upload `plugins/data/NexusBridge/pack.zip` to any web host.
4. For players on other machines, set `url` in `plugins/data/NexusBridge/config.toml` to a public address,
   open the port, and restart.

**Item menu:** `/nexusmenu` shows every custom item with its model. Tabs switch between plugins.
Everyone can browse. Operators and creative players can take items: left click for 1,
shift click for 16. Vanilla clients can't be given a new creative inventory tab.

Commands (operators): `/nexus list`, `/nexus pack`, `/nexus give <player> <namespace:item>`.
Right click to place furniture, punch it to pick it up.

## NexusRedstone
Add `dist/nexus_redstone.wasm` for logic gates, batteries and wireless redstone. See `redstone/README.md`.

## Versions
The pack declares resource formats 46 to 104 (Minecraft 1.21.4 to 26.4), the range with item model
definitions. That covers the **pack**; which clients can join depends on your Pumpkin server.
## NexusHome
Add `dist/nexus_home.wasm` for 28 pieces. In oak, spruce and dark oak: stool, chair, bench, small table,
dining table, bookshelf, picture frame, clock. Plus lantern, floor lamp, potted plant and rug.

`/nexus give <player> home:*` gives the lot. Sit with an empty hand, sneak to stand, punch to pick up.
Clocks and frames go on the side of a block. Clocks are decorative and don't tell the time.

**Updating from 0.1.0:** replace every NexusBridge `.wasm` together. If furniture faces backwards or
players sit too high or low, set `yaw_offset = 180` or `seat_offset` in `config.toml`.

Tested on the Pumpkin nightly for 26.4.1 (26 December 2026).

## Build
    rustup target add wasm32-unknown-unknown
    cargo build --release
    cargo build --release -p nexusbridge-host --target <your native target>
    cargo test -p nexusbridge-core --target <your native target>

## Layout
- `core/`: protocol, registry, pack builder. No server dependency.
- `plugin/`: the Pumpkin adapter.
- `sdk/`: what content plugins depend on. See `docs/API.md`.
- `host/`: the pack web server.
- `examples/ruby/`: a sword and a stool.
