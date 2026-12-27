//! Furniture is an item display inside a barrier block: both plain vanilla.

use std::sync::Arc;

use nexusbridge_core::{Furniture, Kind};
use pumpkin_plugin_api::{
    BlockTypeExt, ItemDisplayEntity, Server, TextComponent,
    host::{
        common::{BlockPos, GameMode, Hand},
        entity_types::EntityType,
        player::Player,
        uuid::{self, Uuid},
        world::{Block, BlockDirection, BlockFlags, World},
    },
};
use serde::{Deserialize, Serialize};
use tracing::{error, warn};

use crate::{State, items};

pub const FILE: &str = "furniture.json";

#[derive(Serialize, Deserialize, Clone)]
pub struct Placed {
    id: String,
    high: u64,
    low: u64,
    /// We put a light block above this piece.
    #[serde(default)]
    light: bool,
    /// The invisible entity a sitting player rides.
    #[serde(default)]
    seat: Option<(u64, u64)>,
}

pub fn key(world: &World, p: BlockPos) -> String {
    format!("{}|{}|{}|{}", world.get_id(), p.x, p.y, p.z)
}

pub fn neighbour(p: BlockPos, face: BlockDirection) -> BlockPos {
    let (x, y, z) = match face {
        BlockDirection::Down => (0, -1, 0),
        BlockDirection::Up => (0, 1, 0),
        BlockDirection::North => (0, 0, -1),
        BlockDirection::South => (0, 0, 1),
        BlockDirection::West => (-1, 0, 0),
        BlockDirection::East => (1, 0, 0),
    };
    BlockPos {
        x: p.x + x,
        y: p.y + y,
        z: p.z + z,
    }
}

async fn set(world: &World, pos: BlockPos, block: &str) -> bool {
    let Some(block) = Block::of(block) else {
        return false;
    };
    world
        .set_block_state(pos, block.default_state_id, BlockFlags::NOTIFY_LISTENERS)
        .await;
    true
}

fn options(state: &State, id: &str) -> Option<Furniture> {
    match state.item(id)?.kind {
        Kind::Furniture(f) => Some(f),
        Kind::Item => None,
    }
}

/// Yaw that turns the front to the player, or away from the wall.
fn front_yaw(player: &Player, wall: bool, face: BlockDirection) -> f32 {
    if wall {
        match face {
            BlockDirection::West => 90.0,
            BlockDirection::North => 180.0,
            BlockDirection::East => 270.0,
            _ => 0.0,
        }
    } else {
        ((player.get_yaw() / 90.0).round() * 90.0 + 180.0).rem_euclid(360.0)
    }
}

async fn spawn_display(
    world: &World,
    at: (f64, f64, f64),
    yaw: f32,
) -> Option<(Uuid, ItemDisplayEntity)> {
    let id = uuid::generate();
    let entity = world
        .spawn_entity_with_uuid(EntityType::ItemDisplay, at, id, yaw, 0.0)
        .await?;
    Some((id, ItemDisplayEntity::from_entity(&entity)?))
}

pub async fn place(
    state: &Arc<State>,
    player: &Player,
    clicked: BlockPos,
    face: BlockDirection,
    hand: Hand,
    id: &str,
) {
    let world = player.get_world();
    let (Some(item), Some(opts)) = (state.item(id), options(state, id)) else {
        return;
    };
    if opts.wall && matches!(face, BlockDirection::Up | BlockDirection::Down) {
        return player.send_system_message(TextComponent::text("Click the side of a block."), true);
    }
    let pos = neighbour(clicked, face);
    // Carpets need something underneath.
    if !world.get_block(pos).is_air
        || (opts.carpet.is_some() && world.get_block(neighbour(pos, BlockDirection::Down)).is_air)
        || !set(&world, pos, opts.carpet.as_deref().unwrap_or("barrier")).await
    {
        return;
    }
    let offset = state.config.get().map_or(0.0, |c| c.yaw_offset);
    let yaw = (front_yaw(player, opts.wall, face) + offset).rem_euclid(360.0);
    let centre = (
        f64::from(pos.x) + 0.5,
        f64::from(pos.y) + 0.5,
        f64::from(pos.z) + 0.5,
    );
    let Some((uid, display)) = spawn_display(&world, centre, yaw).await else {
        set(&world, pos, "air").await;
        return error!("Could not spawn a display for {id}");
    };
    display
        .set_item(Some(items::create(id, &item, 1).await))
        .await;

    let above = neighbour(pos, BlockDirection::Up);
    let light = opts.light && world.get_block(above).is_air && set(&world, above, "light").await;
    let placed = Placed {
        id: id.into(),
        high: uid.high,
        low: uid.low,
        light,
        seat: None,
    };
    state.furniture().insert(key(&world, pos), placed);
    state.save_furniture().await;

    if player.get_gamemode() != GameMode::Creative
        && let Some(held) = player.get_item_in_hand(hand)
    {
        let left = held.get_count().await.saturating_sub(1);
        held.set_count(left).await;
        let stack = (left > 0).then_some(held);
        player.get_inventory().set_item_in_hand(hand, stack).await;
    }
}

/// Seats the player if `pos` holds a free seat. Returns whether it did.
pub async fn sit(state: &Arc<State>, player: &Player, pos: BlockPos) -> bool {
    let world = player.get_world();
    let at = key(&world, pos);
    let Some(placed) = state.furniture().get(&at).cloned() else {
        return false;
    };
    let Some(height) = options(state, &placed.id).and_then(|o| o.seat) else {
        return false;
    };
    if let Some((high, low)) = placed.seat
        && let Some(seat) = world.get_entity_by_uuid(Uuid { high, low })
    {
        if !seat.get_passengers().is_empty() {
            return false;
        }
        seat.remove();
    }
    let offset = state.config.get().map_or(0.0, |c| c.seat_offset);
    let y = f64::from(pos.y) + f64::from(height) / 16.0 + offset;
    let spot = (f64::from(pos.x) + 0.5, y, f64::from(pos.z) + 0.5);
    let Some((uid, seat)) = spawn_display(&world, spot, player.get_yaw()).await else {
        return false;
    };
    seat.get_entity().add_passenger(player.as_entity()).await;
    if let Some(record) = state.furniture().get_mut(&at) {
        record.seat = Some((uid.high, uid.low));
    }
    state.save_furniture().await;
    true
}

/// Removes seats that nobody is sitting on any more.
pub async fn sweep_seats(state: &Arc<State>, server: &Server) {
    let seats: Vec<(String, (u64, u64))> = state
        .furniture()
        .iter()
        .filter_map(|(k, p)| Some((k.clone(), p.seat?)))
        .collect();
    let mut changed = false;
    for (at, (high, low)) in seats {
        let id = at.split('|').next().unwrap_or_default();
        let Some(world) = server
            .get_all_worlds()
            .into_iter()
            .find(|w| w.get_id() == id)
        else {
            continue;
        };
        // A missing entity is probably in an unloaded chunk: check again later.
        if let Some(seat) = world.get_entity_by_uuid(Uuid { high, low })
            && seat.get_passengers().is_empty()
        {
            seat.remove();
            if let Some(record) = state.furniture().get_mut(&at) {
                record.seat = None;
                changed = true;
            }
        }
    }
    if changed {
        state.save_furniture().await;
    }
}

/// Removes the furniture at `pos`, if there is any. Returns whether there was.
pub async fn remove(
    state: &Arc<State>,
    world: &World,
    player: Option<&Player>,
    pos: BlockPos,
) -> bool {
    let Some(placed) = state.furniture().remove(&key(world, pos)) else {
        return false;
    };
    match world.get_entity_by_uuid(Uuid {
        high: placed.high,
        low: placed.low,
    }) {
        Some(entity) => entity.remove(),
        None => warn!("The display for {} was already gone", placed.id),
    }
    if let Some((high, low)) = placed.seat
        && let Some(seat) = world.get_entity_by_uuid(Uuid { high, low })
    {
        seat.remove();
    }
    set(world, pos, "air").await;
    if placed.light {
        set(world, neighbour(pos, BlockDirection::Up), "air").await;
    }
    state.save_furniture().await;
    if let (Some(player), Some(item)) = (player, state.item(&placed.id))
        && player.get_gamemode() != GameMode::Creative
    {
        let stack = items::create(&placed.id, &item, 1).await;
        player.get_inventory().give_item(stack, true).await;
    }
    true
}
