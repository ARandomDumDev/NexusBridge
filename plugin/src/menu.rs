//! The item browser: a chest window drawn by the server. Every click in it is
//! cancelled, so nothing can be taken out of or put into the window itself.

use std::sync::Arc;

use pumpkin_plugin_api::{
    EventHandler, EventRef, ItemStack, Server, TextComponent,
    command::{CommandError, CommandSender, ConsumedArgs},
    commands::CommandHandler,
    events::{InventoryClickEvent, InventoryCloseEvent, InventoryDragEvent},
    host::{
        common::{ClickType, GameMode},
        gui::Gui,
        player::Player,
        screens::Screen,
    },
};

use crate::{State, items, lock};

/// Item slots per page: five rows. The sixth row holds the controls.
const PAGE: usize = 45;
const PREVIOUS: usize = 45;
const ALL: usize = 46;
const FIRST_TAB: usize = 47;
const TABS: usize = 5;
const CLOSE: usize = 52;
const NEXT: usize = 53;

/// What one player is looking at.
#[derive(Clone)]
pub struct View {
    /// `None` shows every namespace.
    tab: Option<String>,
    page: usize,
    ids: Vec<String>,
    tabs: Vec<String>,
    pages: usize,
}

fn namespace(id: &str) -> &str {
    id.split(':').next().unwrap_or_default()
}

async fn button(base: &str, label: &str) -> ItemStack {
    let stack = ItemStack::new(base, 1);
    stack
        .set_custom_name(Some(TextComponent::text(label).italic(false)))
        .await;
    stack
}

pub async fn open(state: &Arc<State>, player: &Player, tab: Option<String>, page: usize) {
    let all: Vec<String> = lock(&state.registry).ids().collect();
    let mut tabs: Vec<String> = all.iter().map(|id| namespace(id).to_string()).collect();
    tabs.dedup();
    let shown: Vec<&String> = all
        .iter()
        .filter(|id| tab.as_deref().is_none_or(|t| namespace(id) == t))
        .collect();
    let pages = shown.len().div_ceil(PAGE).max(1);
    let page = page.min(pages - 1);
    let ids: Vec<String> = shown
        .iter()
        .skip(page * PAGE)
        .take(PAGE)
        .map(|s| s.to_string())
        .collect();

    let title = format!(
        "NexusBridge - {} ({}/{pages})",
        tab.as_deref().unwrap_or("All"),
        page + 1
    );
    let gui = Gui::new(Screen::Generic9x6, TextComponent::text(&title));
    gui.set_allow_grab_items(false).await;
    gui.set_allow_put_items(false).await;

    for (slot, id) in ids.iter().enumerate() {
        if let Some(item) = state.item(id) {
            gui.set_item(slot as u32, items::create(id, &item, 1).await)
                .await;
        }
    }
    if page > 0 {
        gui.set_item(
            PREVIOUS as u32,
            button("minecraft:arrow", "Previous page").await,
        )
        .await;
    }
    gui.set_item(ALL as u32, button("minecraft:compass", "All items").await)
        .await;
    // Only five tabs fit. Extra namespaces are still listed under "All items".
    for (i, name) in tabs.iter().take(TABS).enumerate() {
        // Each tab wears the look of its namespace's first item.
        let icon = button("minecraft:paper", name).await;
        icon.set_item_model(all.iter().find(|id| namespace(id) == name).cloned())
            .await;
        gui.set_item((FIRST_TAB + i) as u32, icon).await;
    }
    gui.set_item(CLOSE as u32, button("minecraft:barrier", "Close").await)
        .await;
    if page + 1 < pages {
        gui.set_item(NEXT as u32, button("minecraft:arrow", "Next page").await)
            .await;
    }

    player.open_gui(gui).await;
    // Recorded after opening: replacing a window may report the old one closing.
    lock(&state.menus).insert(
        player.get_name(),
        View {
            tab,
            page,
            ids,
            tabs,
            pages,
        },
    );
}

pub struct OpenMenu(pub Arc<State>);
impl CommandHandler for OpenMenu {
    async fn handle(
        &self,
        sender: CommandSender,
        _server: Server,
        _args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        match sender.as_player() {
            Some(player) => open(&self.0, &player, None, 0).await,
            None => sender.send_message(TextComponent::text("Run /nexusmenu in game.")),
        }
        Ok(1)
    }
}

pub struct Click(pub Arc<State>);
impl EventHandler<InventoryClickEvent> for Click {
    async fn handle(&self, _server: Server, event: EventRef<'_, InventoryClickEvent>) {
        let Ok(mut data) = event.get() else { return };
        let name = data.player.get_name();
        let Some(view) = lock(&self.0.menus).get(&name).cloned() else {
            return;
        };
        if data.window_type != Some(Screen::Generic9x6) {
            lock(&self.0.menus).remove(&name);
            return;
        }
        data.cancelled = true;
        let (slot, click) = (data.raw_slot, data.click_type);
        let _ = event.set(data);
        let Ok(data) = event.get() else { return };
        act(&self.0, &data.player, view, slot, click).await;
    }
}

async fn act(state: &Arc<State>, player: &Player, view: View, slot: i16, click: ClickType) {
    let Ok(slot) = usize::try_from(slot) else {
        return;
    };
    if !matches!(
        click,
        ClickType::Left | ClickType::Right | ClickType::ShiftLeft
    ) {
        return;
    }
    match slot {
        PREVIOUS if view.page > 0 => open(state, player, view.tab, view.page - 1).await,
        NEXT if view.page + 1 < view.pages => open(state, player, view.tab, view.page + 1).await,
        ALL => open(state, player, None, 0).await,
        CLOSE => {
            lock(&state.menus).remove(&player.get_name());
            player.close_inventory().await;
        }
        s if (FIRST_TAB..FIRST_TAB + TABS).contains(&s) => {
            if let Some(tab) = view.tabs.get(s - FIRST_TAB) {
                open(state, player, Some(tab.clone()), 0).await;
            }
        }
        s => {
            let Some(id) = view.ids.get(s) else { return };
            // Everyone can browse; only operators and creative players can take.
            let allowed = player.get_gamemode() == GameMode::Creative
                || player.has_permission("NexusBridge:admin".into()).await;
            if !allowed {
                return player.send_system_message(TextComponent::text("Preview only."), true);
            }
            if let Some(item) = state.item(id) {
                let count = if matches!(click, ClickType::Left) {
                    1
                } else {
                    16
                };
                let stack = items::create(id, &item, count).await;
                items::hand_over(player, stack).await;
            }
        }
    }
}

pub struct Drag(pub Arc<State>);
impl EventHandler<InventoryDragEvent> for Drag {
    async fn handle(&self, _server: Server, event: EventRef<'_, InventoryDragEvent>) {
        let Ok(mut data) = event.get() else { return };
        if lock(&self.0.menus).contains_key(&data.player.get_name()) {
            data.cancelled = true;
            let _ = event.set(data);
        }
    }
}

pub struct Close(pub Arc<State>);
impl EventHandler<InventoryCloseEvent> for Close {
    async fn handle(&self, _server: Server, event: EventRef<'_, InventoryCloseEvent>) {
        if let Ok(data) = event.get() {
            lock(&self.0.menus).remove(&data.player.get_name());
        }
    }
}
