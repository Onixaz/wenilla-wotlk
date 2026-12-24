//! The bridge's hand on the bindings: a binding command pressed and released by name, with no key.
//!
//! A press runs the command's `Bindings.xml` body as a key's press does, on the VM with the
//! `World` lent, so each verb it calls acts inside its call and every reader sees what a key would
//! have left. The latch is a command name with no physical input, so the stuck-key sweep never
//! releases it; a VM swap drops the latches with the VM they ran in, and the bridge presses again
//! what the page still holds.

use benilla_ui::script::UiScript;
use bevy::prelude::*;

use crate::ui_script::{safe_world, VmMemo};

/// The commands the bridge holds down in the current VM.
#[derive(Resource, Default)]
pub(super) struct SynthLatches(VmMemo<Vec<String>>);

/// The latches of the seated VM; `None` with no VM.
fn latched<R>(world: &mut World, f: impl FnOnce(&mut Vec<String>) -> R) -> Option<R> {
    let script = world.get_non_send_resource::<UiScript>()?.share();
    let mut latches = world.get_resource_mut::<SynthLatches>()?;
    Some(f(latches.0.get(&script)))
}

/// The yards an analog zoom moves the camera in: the page's wheel magnitude, where a key's body
/// always asks for one yard. `None` for any other command, and for the key's own step.
fn zoom_yards(command: &str, amount: f32) -> Option<f32> {
    match command {
        _ if amount == 1.0 => None,
        "CAMERAZOOMIN" => Some(amount),
        "CAMERAZOOMOUT" => Some(-amount),
        _ => None,
    }
}

/// Run one half of `command`'s body, timed as an input event; `false` when no body ran.
fn run(world: &mut World, command: &str, down: bool) -> bool {
    let now = crate::async_clock::now(world);
    if let Some(mut time) = world.get_resource_mut::<crate::async_clock::InputEventTime>() {
        time.0 = now;
    }
    match safe_world::lend(world, |s| s.execute_binding(command, down)) {
        Some(Ok(ran)) => ran,
        Some(Err(e)) => {
            warn!("webbridge({command}): {e}");
            true
        }
        None => false,
    }
}

/// Is `command` held down by the bridge?
pub(super) fn is_latched(world: &mut World, command: &str) -> bool {
    latched(world, |l| l.iter().any(|c| c == command)).unwrap_or(false)
}

/// Press `command`, once: its body's press half, then a latch until [`release`]. `false` when the
/// binding table has no such command.
pub(super) fn press(world: &mut World, command: &str, amount: f32) -> bool {
    if is_latched(world, command) {
        return true;
    }
    if let Some(yards) = zoom_yards(command, amount) {
        crate::player::camera_zoom::zoom_in_call(world, yards);
    } else if !run(world, command, true) {
        return false;
    }
    latched(world, |l| l.push(command.to_owned()));
    true
}

/// Release the bridge's latch on `command`, if any, running its `runOnUp` half. A key's latch on
/// the same command is untouched.
pub(super) fn release(world: &mut World, command: &str) {
    let held = latched(world, |l| {
        let at = l.iter().position(|c| c == command)?;
        Some(l.remove(at))
    });
    if held.flatten().is_some() {
        run(world, command, false);
    }
}

/// Release every latch: world exit, the typing edge, the page letting go.
pub(super) fn release_all(world: &mut World) {
    while let Some(command) = latched(world, |l| l.last().cloned()).flatten() {
        release(world, &command);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vm() -> UiScript {
        let script = UiScript::new().expect("a VM");
        script.register_bindings(
            &benilla_ui::bindings_xml::parse(
                r#"<Bindings>
                    <Binding name="MOVEFORWARD" runOnUp="true" header="MOVEMENT">
                        Ran = (Ran or "") .. keystate .. " "
                    </Binding>
                    <Binding name="JUMP">Jumps = (Jumps or 0) + 1</Binding>
                </Bindings>"#,
            )
            .expect("well-formed"),
        );
        script
    }

    fn world() -> World {
        let mut world = World::new();
        world.init_resource::<SynthLatches>();
        world.insert_non_send_resource(vm());
        world
    }

    fn ran(world: &World) -> Option<String> {
        world
            .non_send_resource::<UiScript>()
            .eval("return Ran")
            .unwrap()
    }

    #[test]
    fn a_hold_runs_each_half_of_the_body_once() {
        let mut world = world();
        assert!(press(&mut world, "MOVEFORWARD", 1.0));
        assert!(press(&mut world, "MOVEFORWARD", 1.0), "already held");
        assert_eq!(ran(&world).as_deref(), Some("down "));
        release(&mut world, "MOVEFORWARD");
        release(&mut world, "MOVEFORWARD");
        assert_eq!(ran(&world).as_deref(), Some("down up "));
        assert!(!is_latched(&mut world, "MOVEFORWARD"));
    }

    #[test]
    fn an_unknown_command_runs_nothing_and_says_so() {
        let mut world = world();
        assert!(!press(&mut world, "NOSUCHCOMMAND", 1.0));
        assert!(!is_latched(&mut world, "NOSUCHCOMMAND"));
    }

    #[test]
    fn a_vm_swap_drops_the_latches_without_their_up_halves() {
        let mut world = world();
        assert!(press(&mut world, "MOVEFORWARD", 1.0));
        world.insert_non_send_resource(vm());
        assert!(!is_latched(&mut world, "MOVEFORWARD"));
        release_all(&mut world);
        assert_eq!(ran(&world), None);
    }

    #[test]
    fn letting_go_releases_every_hold() {
        let mut world = world();
        press(&mut world, "MOVEFORWARD", 1.0);
        press(&mut world, "JUMP", 1.0);
        release_all(&mut world);
        assert_eq!(ran(&world).as_deref(), Some("down up "));
        assert!(!is_latched(&mut world, "JUMP"));
    }

    #[test]
    fn a_wheel_magnitude_scales_the_zoom_alone() {
        assert_eq!(zoom_yards("CAMERAZOOMIN", 2.5), Some(2.5));
        assert_eq!(zoom_yards("CAMERAZOOMOUT", 2.5), Some(-2.5));
        assert_eq!(zoom_yards("CAMERAZOOMIN", 1.0), None, "the key's own step");
        assert_eq!(zoom_yards("JUMP", 2.5), None);
    }
}
