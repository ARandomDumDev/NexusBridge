# Writing a content plugin

Start from `examples/ruby`. You need three things.

**1. Depend on NexusBridge** in your metadata, so it loads first:

    dependencies: vec!["NexusBridge".into()],

**2. Register in `on_load`:**

    Pack::new("gems")
        .texture("item/ruby", include_bytes!("../assets/ruby.png"))
        .item("ruby", "Ruby", "minecraft:paper", Model::Flat("item/ruby".into()))
        .register()
        .await?;

- `Model::Flat`, `Model::Handheld`, or `Model::Json` for your own model.
- `.furniture(name, title, model)` makes it placeable. The model's north face is its front.
- `.furniture_with(name, title, model, Furniture { .. })` adds `seat` (height in pixels), `light`,
  `wall` or `carpet`.
- `.asset(path, bytes)` adds other files under `textures/`, `models/`, `sounds/`, `lang/`,
  `font/`, `equipment/`, or `sounds.json`.
- Keep model textures under `textures/item/` or `textures/block/`.

**3. Handle use events** (items only):

    async fn handle_ipc_message(&self, sender: PluginId, message: Vec<u8>)
        -> Result<Vec<u8>, String>
    {
        nexusbridge_sdk::handle(&sender, &message, |event| Reply { cancel: false, message: None })
    }

## Rules
- The first plugin to register a namespace owns it. `minecraft`, `nexusbridge` and `realms` are reserved.
- Registration is all or nothing: one bad asset rejects the call with a reason.
- Limit: 16 MiB of assets per registration. Registering again replaces your namespace.
- `nexusbridge_sdk::give(player, id, count)` works for your own items only.
  Never call it from inside a use callback, or both plugins will wait on each other.
- Pumpkin runs one call at a time per plugin, so keep callbacks short.
