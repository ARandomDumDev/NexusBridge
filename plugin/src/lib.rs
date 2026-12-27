mod config;
mod fs;
mod furniture;
mod items;
mod menu;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use nexusbridge_core::{
    Action, Debounce, Item, Kind, PLUGIN_NAME, Registry, Reply, Request, Response, UseEvent, pack,
    protocol,
};
use pumpkin_plugin_api::{
    Context, EventHandler, EventPriority, EventRef, Plugin, PluginId, PluginMetadata, Server,
    TextComponent,
    command::{Command, CommandError, CommandNode, CommandSender, ConsumedArgs},
    commands::CommandHandler,
    events::{
        BlockBreakEvent, InventoryClickEvent, InventoryCloseEvent, InventoryDragEvent,
        PlayerInteractEvent, PlayerJoinEvent,
    },
    host::{
        command::{Arg, ArgumentType, StringType},
        event::InteractAction,
        ipc,
        permission::{Permission, PermissionDefault, PermissionLevel},
        player::{JavaResourcePack, Player},
        uuid,
    },
    permissions, scheduler,
};
use tracing::{error, info};

use config::Config;
use wasip3::clocks::monotonic_clock;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
pub struct State {
    config: OnceLock<Config>,
    server: OnceLock<Server>,
    registry: Mutex<Registry>,
    pack: Mutex<Option<String>>,
    furniture: Mutex<HashMap<String, furniture::Placed>>,
    menus: Mutex<HashMap<String, menu::View>>,
    clicks: Mutex<Debounce>,
}

impl State {
    fn item(&self, id: &str) -> Option<Item> {
        lock(&self.registry).item(id).map(|(_, item)| item.clone())
    }

    /// The hash of the current pack, once one has been built.
    fn pack_hash(&self) -> Option<String> {
        lock(&self.pack).clone()
    }

    fn furniture(&self) -> MutexGuard<'_, HashMap<String, furniture::Placed>> {
        lock(&self.furniture)
    }

    async fn save_furniture(&self) {
        let json = serde_json::to_vec(&*self.furniture()).unwrap_or_default();
        if let Err(why) = fs::write(furniture::FILE, json).await {
            error!("{why}");
        }
    }

    /// Rebuilds the pack after content changes and writes `pack.zip`.
    async fn rebuild(&self) {
        let built = pack::build(&lock(&self.registry), "NexusBridge content");
        info!(
            "Built pack.zip: {} bytes, sha1 {}",
            built.bytes.len(),
            built.sha1
        );
        // Publish the hash only after the file is on disk.
        match fs::write("pack.zip", built.bytes).await {
            Ok(()) => *lock(&self.pack) = Some(built.sha1),
            Err(why) => error!("{why}"),
        }
    }

    /// Returns false if there is no pack to send (or the player is on Bedrock).
    async fn send_pack(&self, player: &Player) -> bool {
        let Some(config) = self.config.get() else {
            return false;
        };
        let Some(hash) = self.pack_hash() else {
            return false;
        };
        let Some(java) = player.as_java() else {
            return false;
        };
        let Some(id) = uuid::parse("6e657875-7362-4269-9467-657061636b00") else {
            return false;
        };
        java.send_resource_pack(JavaResourcePack {
            id,
            // The hash in the query makes clients fetch changed packs.
            url: format!("{}?v={hash}", config.url),
            hash,
            forced: config.required,
            prompt_message: Some(TextComponent::text(&config.prompt)),
        })
        .await;
        true
    }

    async fn give(&self, server: &Server, player: &str, id: &str, count: u8) -> Result<(), String> {
        // `namespace:*` gives everything in a namespace.
        let ids: Vec<String> = match id.strip_suffix(":*") {
            Some(ns) => lock(&self.registry)
                .ids()
                .filter(|i| i.split(':').next() == Some(ns))
                .collect(),
            None => vec![id.to_string()],
        };
        if ids.is_empty() {
            return Err(format!("unknown item '{id}'"));
        }
        let player = server
            .get_player_by_name(player)
            .ok_or_else(|| format!("player '{player}' is not online"))?;
        for id in &ids {
            let item = self
                .item(id)
                .ok_or_else(|| format!("unknown item '{id}'"))?;
            let stack = items::create(id, &item, count).await;
            items::hand_over(&player, stack).await;
        }
        Ok(())
    }
}

struct Join(Arc<State>);
impl EventHandler<PlayerJoinEvent> for Join {
    async fn handle(&self, _server: Server, event: EventRef<'_, PlayerJoinEvent>) {
        if let Ok(join) = event.get() {
            self.0.send_pack(&join.player).await;
        }
    }
}

struct Interact(Arc<State>);
impl EventHandler<PlayerInteractEvent> for Interact {
    async fn handle(&self, _server: Server, event: EventRef<'_, PlayerInteractEvent>) {
        let Ok(mut data) = event.get() else { return };
        if data.cancelled {
            return;
        }
        let state = &self.0;
        let action = match data.action {
            InteractAction::LeftClickBlock | InteractAction::LeftClickAir => Action::LeftClick,
            _ => Action::RightClick,
        };
        // One click can arrive twice. Swallow the second, or it would act on
        // whatever the first one just placed.
        let who = format!("{}:{action:?}", data.player.get_name());
        if lock(&state.clicks).is_repeat(&who, monotonic_clock::now()) {
            data.cancelled = true;
            let _ = event.set(data);
            return;
        }
        let handled = || lock(&state.clicks).mark(&who, monotonic_clock::now());

        // Punching furniture picks it up.
        if data.action == InteractAction::LeftClickBlock
            && let Some(pos) = data.clicked_pos
            && furniture::remove(state, &data.player.get_world(), Some(&data.player), pos).await
        {
            handled();
            data.cancelled = true;
            let _ = event.set(data);
            return;
        }

        // Right click with an empty hand to sit.
        let held = data.player.get_item_in_hand(data.hand);
        let empty = match &held {
            Some(stack) => items::is_empty(stack).await,
            None => true,
        };
        if empty
            && data.action == InteractAction::RightClickBlock
            && let Some(pos) = data.clicked_pos
            && furniture::sit(state, &data.player, pos).await
        {
            handled();
            data.cancelled = true;
            let _ = event.set(data);
            return;
        }
        let Some(held) = held else { return };
        let Some(id) = items::id_of(&held).await else {
            return;
        };
        let found = lock(&state.registry)
            .item(&id)
            .map(|(o, i)| (o.to_string(), i.kind.clone()));
        let Some((owner, kind)) = found else { return };

        if matches!(kind, Kind::Furniture(_)) {
            if data.action == InteractAction::RightClickBlock
                && let (Some(pos), Some(face)) = (data.clicked_pos, data.clicked_face)
            {
                furniture::place(state, &data.player, pos, face, data.hand, &id).await;
                handled();
                data.cancelled = true;
                let _ = event.set(data);
            }
            return;
        }

        // Ask the owning plugin what should happen.
        let request = UseEvent {
            player: data.player.get_name(),
            id,
            action,
        };
        let Ok(bytes) = protocol::encode(&request) else {
            return;
        };
        let answer = ipc::send_ipc_message(owner.clone(), bytes)
            .await
            .map_err(|()| "IPC is unavailable".to_string())
            .and_then(|r| r)
            .and_then(|r| protocol::decode::<Reply>(&r));
        handled();
        match answer {
            Ok(reply) => {
                if let Some(message) = reply.message {
                    data.player
                        .send_system_message(TextComponent::text(&message), false);
                }
                if reply.cancel {
                    data.cancelled = true;
                    let _ = event.set(data);
                }
            }
            Err(why) => error!("Plugin '{owner}' failed to handle a use event: {why}"),
        }
    }
}

struct Break(Arc<State>);
impl EventHandler<BlockBreakEvent> for Break {
    async fn handle(&self, _server: Server, event: EventRef<'_, BlockBreakEvent>) {
        let Ok(mut data) = event.get() else { return };
        if !data.cancelled
            && furniture::remove(
                &self.0,
                &data.target_world,
                data.player.as_ref(),
                data.block_pos,
            )
            .await
        {
            data.cancelled = true;
            let _ = event.set(data);
        }
    }
}

enum Sub {
    List,
    Pack,
    Give,
}

struct Run(Arc<State>, Sub);
impl CommandHandler for Run {
    async fn handle(
        &self,
        sender: CommandSender,
        server: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let say = |text: &str| sender.send_message(TextComponent::text(text));
        match self.1 {
            Sub::List => {
                let ids: Vec<String> = lock(&self.0.registry).ids().collect();
                say(&format!("{} item(s): {}", ids.len(), ids.join(", ")));
            }
            Sub::Pack => match sender.as_player() {
                Some(player) if self.0.send_pack(&player).await => say("Pack sent."),
                _ => {
                    let sha1 = self.0.pack_hash();
                    say(&format!(
                        "pack.zip sha1: {}",
                        sha1.as_deref().unwrap_or("not built yet")
                    ));
                }
            },
            Sub::Give => {
                let (Arg::Simple(player), Arg::Simple(id) | Arg::Msg(id)) =
                    (args.get_value("player"), args.get_value("item"))
                else {
                    say("Usage: /nexus give <player> <namespace:item>");
                    return Ok(0);
                };
                match self.0.give(&server, &player, &id, 1).await {
                    Ok(()) => say(&format!("Gave {id} to {player}.")),
                    Err(why) => say(&why),
                }
            }
        }
        Ok(1)
    }
}

struct NexusBridge(Arc<State>);

impl Plugin for NexusBridge {
    fn new() -> Self {
        Self(Arc::default())
    }

    fn metadata(&self) -> PluginMetadata {
        PluginMetadata {
            name: PLUGIN_NAME.into(),
            version: env!("CARGO_PKG_VERSION").into(),
            authors: vec!["NexusStudios".into()],
            description: "Mod-like content for vanilla clients".into(),
            dependencies: vec![],
            permissions: vec![permissions::FS_WRITE_DATA.into()],
        }
    }

    async fn on_load(&self, context: Context) -> pumpkin_plugin_api::Result<()> {
        let state = self.0.clone();
        let _ = state.server.set(context.get_server());
        let config = config::load().await?;
        let _ = state.config.set(config);

        match fs::read(furniture::FILE).await? {
            Some(json) => {
                *state.furniture() = serde_json::from_str(&json).map_err(|e| e.to_string())?
            }
            None => {}
        }

        context.register_event_handler::<PlayerJoinEvent, _>(
            Join(state.clone()),
            EventPriority::Normal,
            false,
        );
        context.register_event_handler::<PlayerInteractEvent, _>(
            Interact(state.clone()),
            EventPriority::Normal,
            true,
        );
        context.register_event_handler::<BlockBreakEvent, _>(
            Break(state.clone()),
            EventPriority::Normal,
            true,
        );

        context.register_event_handler::<InventoryClickEvent, _>(
            menu::Click(state.clone()),
            EventPriority::Highest,
            true,
        );
        context.register_event_handler::<InventoryDragEvent, _>(
            menu::Drag(state.clone()),
            EventPriority::Highest,
            true,
        );
        context.register_event_handler::<InventoryCloseEvent, _>(
            menu::Close(state.clone()),
            EventPriority::Normal,
            false,
        );

        let browse = format!("{PLUGIN_NAME}:menu");
        context.register_permission(&Permission {
            node: browse.clone(),
            description: "Browse the NexusBridge item menu".into(),
            default: PermissionDefault::Allow,
            children: vec![],
        })?;
        let menu_command = Command::new(&["nexusmenu".to_string()], "Browse custom items")
            .execute(menu::OpenMenu(state.clone()));
        context.register_command(menu_command, browse).await;

        let admin = format!("{PLUGIN_NAME}:admin");
        context.register_permission(&Permission {
            node: admin.clone(),
            description: "Use /nexus".into(),
            default: PermissionDefault::Op(PermissionLevel::Two),
            children: vec![],
        })?;
        let word = ArgumentType::String(StringType::SingleWord);
        let rest = ArgumentType::String(StringType::Greedy);
        let item = CommandNode::argument("item", &rest).execute(Run(state.clone(), Sub::Give));
        let give =
            CommandNode::literal("give").then(CommandNode::argument("player", &word).then(item));
        let command = Command::new(&["nexus".to_string()], "NexusBridge")
            .then(CommandNode::literal("list").execute(Run(state.clone(), Sub::List)))
            .then(CommandNode::literal("pack").execute(Run(state.clone(), Sub::Pack)))
            .then(give);
        context.register_command(command, admin).await;

        let seats = state.clone();
        // Content plugins load after us, so build once they have all registered.
        let first = state.clone();
        scheduler::schedule_delayed_task(1, move |_| {
            let state = first.clone();
            async move {
                if state.pack_hash().is_none() {
                    state.rebuild().await;
                }
            }
        });
        scheduler::schedule_repeating_task(20, 10, move |server| {
            let state = seats.clone();
            async move { furniture::sweep_seats(&state, &server).await }
        });
        Ok(())
    }

    async fn handle_ipc_message(
        &self,
        sender: PluginId,
        message: Vec<u8>,
    ) -> Result<Vec<u8>, String> {
        let result = match protocol::decode::<Request>(&message) {
            Ok(Request::Register(content)) => {
                let result = lock(&self.0.registry).register(&sender, content);
                // Late registrations need a fresh pack; startup ones are built together.
                if result.is_ok() && self.0.pack_hash().is_some() {
                    self.0.rebuild().await;
                }
                result
            }
            Ok(Request::Give { player, id, count }) => {
                // Only the namespace owner may hand out its items.
                let owned = lock(&self.0.registry)
                    .item(&id)
                    .is_some_and(|(o, _)| o == sender);
                match self.0.server.get() {
                    Some(server) if owned => self.0.give(server, &player, &id, count).await,
                    _ => Err(format!("'{sender}' cannot give '{id}'")),
                }
            }
            Err(why) => Err(why),
        };
        protocol::encode(&match result {
            Ok(()) => Response::Ok,
            Err(why) => Response::Err(why),
        })
    }
}

pumpkin_plugin_api::register_plugin!(NexusBridge);
