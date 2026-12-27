//! Turning registered content into vanilla item stacks and back.

use nexusbridge_core::Item;
use pumpkin_plugin_api::{
    ItemStack, TextComponent,
    host::{
        common::{NbtTag, NbtTree},
        player::Player,
    },
};

pub async fn create(id: &str, item: &Item, count: u8) -> ItemStack {
    let stack = ItemStack::new(&item.base, count.max(1));
    stack.set_item_model(Some(id.to_string())).await;
    let name = TextComponent::text(&item.display_name).italic(false);
    stack.set_custom_name(Some(name)).await;
    if !item.lore.is_empty() {
        stack
            .set_lore(item.lore.iter().map(|l| TextComponent::text(l)).collect())
            .await;
    }
    let tag = NbtTree {
        root: 0,
        tags: vec![NbtTag::StringTag(id.to_string())],
    };
    stack
        .set_custom_data("nexusbridge".into(), "id".into(), tag)
        .await;
    stack
}

/// The NexusBridge id stored on a stack, if any.
pub async fn id_of(stack: &ItemStack) -> Option<String> {
    let tree = stack
        .get_custom_data("nexusbridge".into(), "id".into())
        .await?;
    match tree.tags.into_iter().nth(tree.root as usize)? {
        NbtTag::StringTag(id) => Some(id),
        _ => None,
    }
}

pub async fn is_empty(stack: &ItemStack) -> bool {
    matches!(
        stack.get_registry_key().await.as_str(),
        "air" | "minecraft:air"
    )
}

/// Puts a whole stack into one free slot. `give_item` alone may spread
/// custom items across one slot each.
pub async fn hand_over(player: &Player, stack: ItemStack) {
    let inventory = player.get_inventory();
    for (slot, held) in inventory.get_storage_contents().into_iter().enumerate() {
        let free = match &held {
            Some(held) => is_empty(held).await,
            None => true,
        };
        if free {
            return inventory
                .as_inventory()
                .set_item(slot as u32, Some(stack))
                .await;
        }
    }
    // Inventory full: the server drops it at the player's feet.
    inventory.give_item(stack, true).await;
}
