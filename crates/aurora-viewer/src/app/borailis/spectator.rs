//! What the window does while an agent drives it: spectator mode (the
//! person's mouse and keyboard stay out of the agent's way), and the idle
//! frame rate Ibasho's daemon asks for.

use super::super::App;
use borailis_bridge::Llsd;
use std::time::{Duration, Instant};
use winit::event::{DeviceEvent, ElementState, WindowEvent};
use winit::keyboard::{KeyCode, PhysicalKey};

/// IbashoIdleAfter's default.
const IDLE_AFTER: f32 = 5.0;

/// Whether an event is the person's hand on the viewer. Releases go
/// through, so nothing held when the mode came on stays held.
fn by_hand(event: &WindowEvent) -> bool {
    match event {
        WindowEvent::KeyboardInput { event, .. } => event.state == ElementState::Pressed,
        WindowEvent::MouseInput { state, .. } => *state == ElementState::Pressed,
        WindowEvent::CursorMoved { .. }
        | WindowEvent::MouseWheel { .. }
        | WindowEvent::Ime(_)
        | WindowEvent::Touch(_)
        | WindowEvent::PinchGesture { .. }
        | WindowEvent::PanGesture { .. }
        | WindowEvent::RotationGesture { .. }
        | WindowEvent::DoubleTapGesture { .. }
        | WindowEvent::DroppedFile(_)
        | WindowEvent::HoveredFile(_) => true,
        _ => false,
    }
}

/// The frame cap (0 = none) with the daemon's two: `max` always, `idle`
/// while nothing is asked.
fn capped(cap: f32, max: f32, idle: f32, resting: bool) -> f32 {
    let mut cap = cap;
    for limit in [Some(max), resting.then_some(idle)].into_iter().flatten() {
        if limit >= 1.0 {
            cap = if cap >= 1.0 { cap.min(limit) } else { limit };
        }
    }
    cap
}

impl App {
    pub(super) fn borailis_spectating(&self) -> bool {
        let Some(b) = self.agent_bridge.bridge.as_ref() else {
            return false;
        };
        self.agent_bridge.spectator.unwrap_or(b.settings.spectator)
    }

    /// `spectator {on?}`, and the person's way out, Ctrl+Alt+Shift+S (fixed, never sent to
    /// the world). For this run
    /// only: the next one starts as agent-bridge.json says.
    pub(super) fn borailis_spectator(&mut self, on: Option<bool>) -> bool {
        let was = self.borailis_spectating();
        let on = on.unwrap_or(was);
        // kept apart from the person's settings, which a lowered message cap
        // writes back to their file
        self.agent_bridge.spectator = Some(on);
        if on != was {
            self.world.system_message(if on {
                aurora_i18n::tr!("borailis-spectator-on")
            } else {
                aurora_i18n::tr!("borailis-spectator-off")
            });
        }
        on
    }

    /// The window's events, before anything reads them (app.rs
    /// `window_event`). True: spectator mode keeps this one.
    pub(in crate::app) fn borailis_window_event(&mut self, event: &WindowEvent) -> bool {
        if !self.agent_bridge.active() {
            return false;
        }
        match event {
            WindowEvent::ModifiersChanged(m) => self.agent_bridge.spectator_keys = m.state(),
            WindowEvent::KeyboardInput { event: key, .. }
                if key.state == ElementState::Pressed
                    && !key.repeat
                    && key.physical_key == PhysicalKey::Code(KeyCode::KeyS)
                    && self.agent_bridge.spectator_keys.control_key()
                    && self.agent_bridge.spectator_keys.alt_key()
                    && self.agent_bridge.spectator_keys.shift_key()
                    && self.borailis_spectating() =>
            {
                self.borailis_spectator(Some(false));
                return true;
            }
            _ => {}
        }
        self.borailis_spectating() && by_hand(event)
    }

    /// The same for the raw mouse (app.rs `device_event`).
    pub(in crate::app) fn borailis_device_event(&self, event: &DeviceEvent) -> bool {
        self.borailis_spectating() && matches!(event, DeviceEvent::MouseMotion { .. })
    }

    /// The frame limiter's cap under IbashoMaxFPS and IbashoIdleFPS (app.rs).
    pub(in crate::app) fn borailis_cap(&self, cap: f32) -> f32 {
        let Some(b) = self.agent_bridge.bridge.as_ref() else {
            return cap;
        };
        let number = |key: &str| match self.agent_bridge.ignored.get(key) {
            Some(Llsd::Real(n)) if n.is_finite() => Some(*n as f32),
            Some(Llsd::Integer(n)) => Some(*n as f32),
            _ => None,
        };
        let after = number("IbashoIdleAfter").unwrap_or(IDLE_AFTER).clamp(0.0, 3600.0);
        let quiet = b
            .last_request()
            .is_none_or(|at| Instant::now().saturating_duration_since(at) >= Duration::from_secs_f32(after));
        // moving, walking or waiting for an answer is no rest
        let resting = quiet
            && matches!(self.screen, super::super::Screen::World)
            && self.autopilot.is_none()
            && self.agent_bridge.mover.active.is_none()
            && self.agent_bridge.queries.is_empty()
            && self.agent_bridge.waits.is_empty();
        capped(
            cap,
            number("IbashoMaxFPS").unwrap_or(0.0),
            number("IbashoIdleFPS").unwrap_or(0.0),
            resting,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::capped;

    #[test]
    fn the_lowest_cap_wins_and_zero_is_none() {
        assert_eq!(capped(0.0, 0.0, 0.0, true), 0.0);
        assert_eq!(capped(0.0, 30.0, 0.0, true), 30.0);
        assert_eq!(capped(60.0, 30.0, 5.0, true), 5.0);
        assert_eq!(capped(60.0, 30.0, 5.0, false), 30.0);
        assert_eq!(capped(20.0, 30.0, 0.0, true), 20.0);
    }
}
