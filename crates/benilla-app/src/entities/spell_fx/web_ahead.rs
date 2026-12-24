//! The page's spell effect preload. The reference reads an effect's model off the disk as the
//! effect starts; on the page the model, its skin and its textures arrive over several frames, so
//! the first cast of a spell drew its effect some 150 ms late. The effects of the spells the
//! player knows are loaded ahead instead, one model at a time so no frame carries a burst.
//!
//! Registered only on the page. A ranged shot's weapon visuals and other units' spells are not
//! known ahead and load as they play.

use std::collections::{BTreeSet, HashSet};

use bevy::prelude::*;

use benilla_formats::SpellVisualCatalog;
use benilla_world::world_map::MapChange;

use super::{ensure_model, SpellFx};
use crate::creature_anim::spell_visual::{spell_visual_id, SpellVisuals};
use crate::entities::ModelHandle;
use crate::ui_action::{PlayerActions, Spells};

/// The known spells' effect models and how far their loading got.
#[derive(Default)]
pub(crate) struct Ahead {
    paths: Vec<String>,
    next: usize,
    /// The map changed last frame, which emptied the cache.
    restart: bool,
}

/// Load the known spells' effect models, each once the one before it is built.
pub(crate) fn load_known_spell_fx(
    known: Res<PlayerActions>,
    spells: Option<Res<Spells>>,
    visuals: Option<Res<SpellVisuals>>,
    mut fx: ResMut<SpellFx>,
    asset_server: Res<AssetServer>,
    mut map_changes: MessageReader<MapChange>,
    mut ahead: Local<Ahead>,
) {
    // A frame behind the change, so the cache is empty whichever system ran first.
    if std::mem::take(&mut ahead.restart) {
        ahead.next = 0;
    }
    if map_changes.read().count() > 0 {
        ahead.restart = true;
        return;
    }
    let (Some(spells), Some(visuals)) = (spells, visuals) else {
        return;
    };
    if known.is_changed() || spells.is_changed() || visuals.is_changed() {
        let paths = known_effect_paths(&known.spells, &spells, &visuals.0);
        if paths != ahead.paths {
            debug!("spell fx ahead: {} models", paths.len());
            ahead.paths = paths;
            ahead.next = 0;
        }
    }
    if let Some(last) = ahead.next.checked_sub(1).map(|i| &ahead.paths[i]) {
        if let Some(dm) = fx.models.get(last).filter(|dm| dm.parts.is_none()) {
            let failed = matches!(&dm.handle, ModelHandle::M2(h)
                if asset_server.load_state(h).is_failed());
            if !failed {
                return;
            }
            // An unbuilt entry is walked every frame, and this one never builds.
            fx.models.remove(last);
        }
    }
    // The ones a cast already loaded are passed over.
    let Ahead { paths, next, .. } = &mut *ahead;
    while let Some(path) = paths.get(*next) {
        *next += 1;
        if !fx.models.contains_key(path) {
            ensure_model(&mut fx, &asset_server, path);
            return;
        }
    }
}

/// Every effect model the `known` spells' own visuals name, each once, in spell order: the kits'
/// attached, weapon and planted effects, the missile and the ground effect.
fn known_effect_paths(
    known: &BTreeSet<u32>,
    spells: &Spells,
    visuals: &SpellVisualCatalog,
) -> Vec<String> {
    let mut seen_visuals = HashSet::new();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for def in known.iter().filter_map(|&id| spells.catalog.get(id)) {
        let visual = spell_visual_id(def);
        // A spell's ranks share one visual.
        if !seen_visuals.insert(visual) {
            continue;
        }
        let Some(stages) = visuals.stages(visual) else {
            continue;
        };
        let kits = [
            stages.precast,
            stages.cast,
            stages.missile_targeting_kit,
            stages.channel,
            stages.impact,
            stages.caster_impact,
            stages.target_impact,
            stages.instant_area_kit,
            stages.impact_area_kit,
            stages.persistent_area_kit,
            stages.state,
            stages.state_done,
        ];
        let kit_effects = kits
            .into_iter()
            .filter_map(|id| visuals.kit(id))
            .flat_map(|kit| {
                kit.effects()
                    .chain(kit.weapon_effects())
                    .map(|(_, effect)| effect)
                    .chain(visuals.model_attachments(kit.id).iter().map(|a| a.effect))
            });
        for effect in kit_effects.chain([stages.missile_model]) {
            if let Some(path) = visuals.effect_path(effect) {
                if seen.insert(path) {
                    out.push(path.to_string());
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    use benilla_formats::{SpellCatalog, SpellDisplay, VisualKit, VisualStages};
    use bevy::asset::AssetPlugin;

    const HAND: &str = "Spells\\Shadow_Precast_Low_Hand.mdx";
    const BOLT: &str = "Spells\\ShadowBolt_Missile.mdx";
    const IMPACT: &str = "Spells\\Shadowbolt_Chest_Impact.mdx";
    const ARMOR: &str = "Spells\\DemonArmor_Impact_Head.mdx";

    /// Two ranks of a bolt on one visual, and an armour sharing the bolt's hand effect.
    fn catalogs() -> (Spells, SpellVisuals) {
        let spell = |visual| SpellDisplay {
            visual,
            ..Default::default()
        };
        let kit = |id, effect| {
            let mut kit = VisualKit {
                id,
                ..Default::default()
            };
            kit.effect_slots[0] = Some(effect);
            (id, kit)
        };
        let spells = Spells {
            catalog: SpellCatalog::from_displays(
                [(686, spell(64)), (695, spell(64)), (687, spell(65))].into(),
            ),
            ..Spells::empty_for_tests()
        };
        let visuals = SpellVisualCatalog::from_tables_with_paths(
            [
                (
                    64,
                    VisualStages {
                        precast: 1,
                        impact: 2,
                        missile_model: 12,
                        ..Default::default()
                    },
                ),
                (
                    65,
                    VisualStages {
                        precast: 1,
                        impact: 3,
                        ..Default::default()
                    },
                ),
            ]
            .into(),
            [kit(1, 10), kit(2, 11), kit(3, 13)].into(),
            HashMap::from([(10, HAND), (11, IMPACT), (12, BOLT), (13, ARMOR)])
                .into_iter()
                .map(|(id, path)| (id, path.to_string()))
                .collect(),
        );
        (spells, SpellVisuals(visuals))
    }

    #[test]
    fn the_known_spells_name_each_effect_once() {
        let (spells, visuals) = catalogs();
        let paths = |known: &[u32]| {
            known_effect_paths(&known.iter().copied().collect(), &spells, &visuals.0)
        };
        assert_eq!(paths(&[686, 687, 695]), [HAND, IMPACT, BOLT, ARMOR]);
        assert_eq!(paths(&[687]), [HAND, ARMOR]);
        assert!(paths(&[1]).is_empty(), "a spell with no row names nothing");
    }

    fn app() -> App {
        let (spells, visuals) = catalogs();
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<benilla_assets::M2Model>()
            .init_resource::<SpellFx>()
            .add_message::<MapChange>()
            .insert_resource(PlayerActions {
                spells: [686, 687].into(),
                ..Default::default()
            })
            .insert_resource(spells)
            .insert_resource(visuals)
            .add_systems(Update, load_known_spell_fx);
        app
    }

    fn asked(app: &App) -> Vec<&str> {
        let fx = app.world().resource::<SpellFx>();
        [HAND, IMPACT, BOLT, ARMOR]
            .into_iter()
            .filter(|p| fx.models.contains_key(*p))
            .collect()
    }

    /// Mark every asked model built, as `update_display_models` does once its M2 lands.
    fn build(app: &mut App) {
        for dm in app
            .world_mut()
            .resource_mut::<SpellFx>()
            .models
            .values_mut()
        {
            dm.parts = Some(Vec::new());
        }
    }

    /// Keep the asked models loading: with no `mpq` source here a load would fail at once.
    fn pend(app: &mut App) {
        for dm in app
            .world_mut()
            .resource_mut::<SpellFx>()
            .models
            .values_mut()
        {
            dm.handle = ModelHandle::None;
        }
    }

    #[test]
    fn one_model_loads_at_a_time() {
        let mut app = app();
        app.update();
        pend(&mut app);
        assert_eq!(asked(&app), [HAND]);
        app.update();
        app.update();
        assert_eq!(asked(&app), [HAND], "the next waits for this one");
        build(&mut app);
        app.update();
        assert_eq!(asked(&app), [HAND, IMPACT]);
    }

    /// A model that fails to load neither stops the walk nor stays in the cache unbuilt.
    #[test]
    fn a_failed_model_is_passed_over() {
        let mut app = app();
        for _ in 0..200 {
            app.update();
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(asked(&app).is_empty(), "every load fails without a source");
    }

    #[test]
    fn a_map_change_loads_them_again() {
        let mut app = app();
        for _ in 0..5 {
            app.update();
            build(&mut app);
        }
        assert_eq!(asked(&app).len(), 4);
        app.world_mut().write_message(MapChange);
        app.world_mut().resource_mut::<SpellFx>().models.clear();
        app.update();
        app.update();
        assert_eq!(asked(&app), [HAND], "from the first again");
    }
}
