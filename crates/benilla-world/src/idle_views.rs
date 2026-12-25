//! A camera that stops rendering takes its render-world bindings with it. Bevy drops the
//! `ExtractedView` of an inactive camera but leaves the light and cluster bindings its last active
//! frame inserted, and `prepare_mesh_view_bind_groups` rebuilds three bind groups for every entity
//! that holds them: two dozen booth cameras, asleep since their first portrait, each frame.
//!
//! A camera that wakes is given all three again in its first frame, as a new one is.

use bevy::pbr::{MeshViewBindGroup, ViewClusterBindings, ViewShadowBindings};
use bevy::prelude::*;
use bevy::render::view::ExtractedView;
use bevy::render::RenderApp;

/// What Bevy inserts on a rendered view each frame and never takes back.
type ViewBindings = (ViewShadowBindings, ViewClusterBindings, MeshViewBindGroup);

/// Take `B` off a view that lost its `ExtractedView`, which a despawn does too.
fn drop_with_view<B: Bundle>(view: On<Remove, ExtractedView>, mut commands: Commands) {
    if let Ok(mut entity) = commands.get_entity(view.entity) {
        entity.try_remove::<B>();
    }
}

pub fn plugin(app: &mut App) {
    // A headless build has no render app.
    if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
        render_app
            .world_mut()
            .add_observer(drop_with_view::<ViewBindings>);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::render::view::{ColorGrading, RetainedViewEntity};

    #[derive(Component)]
    struct Bindings;

    fn view() -> ExtractedView {
        ExtractedView {
            retained_view_entity: RetainedViewEntity::new(Entity::PLACEHOLDER.into(), None, 0),
            clip_from_view: Mat4::IDENTITY,
            world_from_view: GlobalTransform::IDENTITY,
            clip_from_world: None,
            hdr: false,
            viewport: UVec4::ZERO,
            color_grading: ColorGrading::default(),
            invert_culling: false,
        }
    }

    #[test]
    fn a_sleeping_view_loses_its_bindings_and_a_rendered_one_keeps_them() {
        let mut world = World::new();
        world.add_observer(drop_with_view::<Bindings>);
        let [awake, asleep] = [(); 2].map(|()| world.spawn((view(), Bindings)).id());
        // The extraction replaces a live camera's view every frame.
        world.entity_mut(awake).insert(view());
        world.entity_mut(asleep).remove::<ExtractedView>();
        world.flush();
        assert!(world.get::<Bindings>(awake).is_some());
        assert!(world.get::<Bindings>(asleep).is_none());
        world.entity_mut(awake).despawn();
        world.flush();
    }
}
