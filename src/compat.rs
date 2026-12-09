//! Brücke zur neuen Schnittstelle (Build ba1f24e): Tasten und Inventar gehen dort über Handles
//! (`vanilla_key_mapping`, `mod_key_mapping`, `PlayerRef::with_inventory`). Diese Helfer bieten die
//! alten Aufrufe mit demselben Verhalten an, damit die Module unverändert bleiben.

use mod_api::*;

/// Tasten-Aufrufe wie früher direkt am Client-Host, nach Namen statt über Handles.
pub trait InputCompat {
    /// Eine Vanilla-Taste (`key.use`, `key.attack`…) halten oder loslassen. Wie früher: mit
    /// offenem Bildschirm bewirkt Drücken nichts (Loslassen geht immer).
    fn set_mapping_down(&mut self, name: &str, down: bool) -> Result<(), MappingError>;
    /// Ein Klick auf eine Vanilla-Taste. Wie früher: mit offenem Bildschirm verworfen.
    fn click_mapping(&mut self, name: &str) -> Result<(), MappingError>;
    /// Ist die Taste, auf der die Vanilla-Taste liegt, wirklich gedrückt? (`Ok(Some(..))` wie früher)
    fn mapping_physical_down(&self, name: &str) -> Result<Option<bool>, MappingError>;
    /// Ist die Vanilla-Taste (logisch) gedrückt?
    fn mapping_is_down(&self, name: &str) -> bool;
    /// Einen Klick einer eigenen Taste abholen.
    fn consume_click(&mut self, owner: &str, id: &str) -> bool;
    /// Wird eine eigene Taste gehalten?
    fn is_down(&self, owner: &str, id: &str) -> bool;
    /// Belegung einer eigenen Taste (Name und Zusatztasten).
    fn mod_key(&self, owner: &str, id: &str) -> Option<(String, ClientModifiers)>;
    /// Eine eigene Taste neu belegen (wird gespeichert).
    fn set_mod_key(
        &mut self,
        owner: &str,
        id: &str,
        key: &str,
        modifiers: ClientModifiers,
    ) -> Result<(), ModKeyRefusal>;
}

impl InputCompat for dyn ClientHost + '_ {
    fn set_mapping_down(&mut self, name: &str, down: bool) -> Result<(), MappingError> {
        if down && !self.playing() {
            return Ok(());
        }
        let mapping = self.vanilla_key_mapping(name)?;
        mapping.set_down(self, down)
    }

    fn click_mapping(&mut self, name: &str) -> Result<(), MappingError> {
        if !self.playing() {
            return Ok(());
        }
        let mapping = self.vanilla_key_mapping(name)?;
        mapping.click(self)
    }

    fn mapping_physical_down(&self, name: &str) -> Result<Option<bool>, MappingError> {
        let mapping = self.vanilla_key_mapping(name)?;
        mapping.physical_down(self).map(Some)
    }

    fn mapping_is_down(&self, name: &str) -> bool {
        self.vanilla_key_mapping(name)
            .and_then(|m| m.is_down(self))
            .unwrap_or(false)
    }

    fn consume_click(&mut self, owner: &str, id: &str) -> bool {
        match self.mod_key_mapping(owner, id) {
            Ok(mapping) => mapping.consume_click(self).unwrap_or(false),
            Err(_) => false,
        }
    }

    fn is_down(&self, owner: &str, id: &str) -> bool {
        self.mod_key_mapping(owner, id)
            .and_then(|m| m.is_down(self))
            .unwrap_or(false)
    }

    fn mod_key(&self, owner: &str, id: &str) -> Option<(String, ClientModifiers)> {
        let mapping = self.mod_key_mapping(owner, id).ok()?;
        mapping.binding(self).ok().map(|(key, mods)| (key.to_owned(), mods))
    }

    fn set_mod_key(
        &mut self,
        owner: &str,
        id: &str,
        key: &str,
        modifiers: ClientModifiers,
    ) -> Result<(), ModKeyRefusal> {
        let mapping = self.mod_key_mapping(owner, id)?;
        mapping.set_binding(self, key, modifiers)
    }
}

/// Das Inventar wie früher als Liste (Slot, Stack) der belegten Slots.
pub trait InventoryCompat {
    fn inventory_slots(self, host: &dyn Host) -> Option<Vec<(u32, ItemStack)>>;
}

impl InventoryCompat for PlayerRef {
    fn inventory_slots(self, host: &dyn Host) -> Option<Vec<(u32, ItemStack)>> {
        self.with_inventory(host, |view| {
            view.iter()
                .filter_map(|(slot, stack)| stack.project().map(|stack| (slot, stack)))
                .collect()
        })
    }
}

/// Die Id eines Items als Text (leer, wenn es keine hat).
pub fn item_id(host: &dyn Host, item: ItemKey) -> &str {
    item.id(host).unwrap_or("")
}

/// Die Id eines Wesen-Typs als Text (`minecraft:zombie`).
pub fn entity_id(host: &dyn Host, entity: EntityRef) -> Option<String> {
    entity.kind(host)?.id(host).map(|name| name.to_string())
}

/// Welt-Abfragen wie früher als Listen (die neue Schnittstelle hat dafür `visit_*`).
pub trait LevelCompat {
    /// Die Wesen im Kasten `min`..`max`.
    fn entities_in(self, host: &dyn Host, min: [f64; 3], max: [f64; 3]) -> Option<Vec<EntityRef>>;
    /// Die Kästen der Form von `state` an `pos` (blockeigene Koordinaten).
    fn block_shape(self, host: &dyn Host, state: BlockState, pos: [i32; 3], kind: BlockShapeKind) -> Option<Vec<[f64; 6]>>;
    /// Die Kollisionskästen der Blöcke im Kasten `aabb` (Weltkoordinaten). `None` wie früher, wenn
    /// der Kasten in eine Spalte reicht, die der Client nicht hat (die neue Abfrage überspringt sie
    /// sonst stillschweigend).
    fn collision_boxes(self, host: &dyn Host, aabb: [f64; 6]) -> Option<Vec<[f64; 6]>>;
}

impl LevelCompat for LevelRef {
    fn entities_in(self, host: &dyn Host, min: [f64; 3], max: [f64; 3]) -> Option<Vec<EntityRef>> {
        let mut found = Vec::new();
        let _ = self.visit_entities_in(host, min, max, &mut |e| {
            found.push(e);
            core::ops::ControlFlow::Continue(())
        })
        .ok()?;
        Some(found)
    }

    fn block_shape(self, host: &dyn Host, state: BlockState, pos: [i32; 3], kind: BlockShapeKind) -> Option<Vec<[f64; 6]>> {
        let mut boxes = Vec::new();
        let _ = self.visit_block_shape(host, state, pos, kind, &mut |b| {
            boxes.push(b);
            core::ops::ControlFlow::Continue(())
        })?;
        Some(boxes)
    }

    fn collision_boxes(self, host: &dyn Host, aabb: [f64; 6]) -> Option<Vec<[f64; 6]>> {
        // Jede berührte Chunk-Spalte muss da sein (Probe: ein Block in Weltgrenzen).
        let (min_y, height) = self.height(host)?;
        let y = (aabb[1].floor() as i32).clamp(min_y, min_y + height - 1);
        let (x0, x1) = ((aabb[0].floor() as i32) >> 4, (aabb[3].floor() as i32) >> 4);
        let (z0, z1) = ((aabb[2].floor() as i32) >> 4, (aabb[5].floor() as i32) >> 4);
        for cx in x0..=x1 {
            for cz in z0..=z1 {
                self.block_state(host, [cx << 4, y, cz << 4])?;
            }
        }
        let mut boxes = Vec::new();
        let _ = self.visit_block_collisions(host, aabb, &mut |shape| {
            boxes.extend(shape.boxes());
            std::ops::ControlFlow::Continue(())
        })?;
        Some(boxes)
    }
}

/// `LevelRef::clip` as it was before build 814d486: the hit, or nothing (a miss, or a ray into unloaded chunks).
/// Block shapes are read with the empty collision context, as the old call did.
pub trait ClipCompat {
    fn clip_old(self, host: &dyn Host, from: [f64; 3], to: [f64; 3], block: ClipBlock, fluid: ClipFluid) -> Option<ClipHit>;
}

impl ClipCompat for LevelRef {
    fn clip_old(self, host: &dyn Host, from: [f64; 3], to: [f64; 3], block: ClipBlock, fluid: ClipFluid) -> Option<ClipHit> {
        match self.clip(host, from, to, block, fluid, CollisionContext::Empty) {
            Ok(ClipOutcome::Hit(hit)) => Some(hit),
            _ => None,
        }
    }
}
