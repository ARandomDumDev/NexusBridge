use nexusbridge_sdk::{Action, Furniture, Model, Pack, Reply};
use pumpkin_plugin_api::{Context, Plugin, PluginId, PluginMetadata};

struct Ruby;

impl Plugin for Ruby {
    fn new() -> Self {
        Ruby
    }

    fn metadata(&self) -> PluginMetadata {
        PluginMetadata {
            name: "NexusRuby".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            authors: vec!["NexusStudios".into()],
            description: "Example NexusBridge content: a ruby sword and a stool".into(),
            dependencies: vec!["NexusBridge".into()],
            permissions: vec![],
        }
    }

    async fn on_load(&self, _context: Context) -> pumpkin_plugin_api::Result<()> {
        Pack::new("ruby")
            .texture(
                "item/ruby_sword",
                include_bytes!("../assets/ruby_sword.png"),
            )
            .texture("block/oak", include_bytes!("../assets/oak.png"))
            .item(
                "ruby_sword",
                "Ruby Sword",
                "minecraft:iron_sword",
                Model::Handheld("item/ruby_sword".into()),
            )
            .furniture_with(
                "oak_stool",
                "Oak Stool",
                Model::Json(include_str!("../assets/stool.json").into()),
                Furniture {
                    seat: Some(10),
                    ..Furniture::default()
                },
            )
            .register()
            .await?;
        tracing::info!("Ruby content registered");
        Ok(())
    }

    async fn handle_ipc_message(
        &self,
        sender: PluginId,
        message: Vec<u8>,
    ) -> Result<Vec<u8>, String> {
        nexusbridge_sdk::handle(&sender, &message, |event| Reply {
            cancel: false,
            message: (event.id == "ruby:ruby_sword" && event.action == Action::RightClick)
                .then(|| "The ruby glimmers.".to_string()),
        })
    }
}

pumpkin_plugin_api::register_plugin!(Ruby);
