//! Eased scrolling for notched mouse wheels, which otherwise move a list in fixed jumps.
//!
//! The owner keeps a [`SmoothScroll`], calls [`SmoothScroll::step`] once per render, and places a
//! [`wheel_capture`] over the scrollable area. Pixel-delta devices (touchpads) are not intercepted:
//! they are already smooth.

use std::time::Instant;

use gpui::{
    App, Context, DispatchPhase, HitboxBehavior, IntoElement, ScrollDelta, ScrollWheelEvent,
    Styled, Window, canvas,
};

/// Pixels per wheel line for notched wheels.
const WHEEL_LINE_PX: f32 = 24.0;
/// Stiffness of the critically damped spring that drives the motion, in 1/s: ~90 % of a notch is
/// covered in `4 / OMEGA` seconds. Unlike a plain exponential, the speed never jumps when another
/// notch arrives, so steady wheel turning does not pulse.
const OMEGA: f32 = 22.0;
/// Upper bound on queued distance, so a fast spin does not keep gliding for seconds.
const MAX_PENDING: f32 = 3000.0;

#[derive(Default)]
pub struct SmoothScroll {
    /// Pixels still to scroll (positive = down).
    pending: f32,
    /// Current speed in pixels per second (positive = down).
    velocity: f32,
    /// Distance covered but not handed out yet, because it is less than one device pixel.
    carry: f32,
    last_frame: Option<Instant>,
}

impl SmoothScroll {
    pub fn push(&mut self, dy: f32) {
        self.pending = (self.pending + dy).clamp(-MAX_PENDING, MAX_PENDING);
    }

    /// Drop queued distance beyond the `up` and `down` pixels left before the ends, so that turning
    /// the wheel back responds at once. The speed is capped too, or the spring would overshoot the
    /// end and bounce back.
    pub fn limit(&mut self, up: f32, down: f32) {
        let (up, down) = (up.max(0.0), down.max(0.0));
        self.pending = self.pending.clamp(-up, down);
        self.velocity = self.velocity.clamp(-up * OMEGA, down * OMEGA);
    }

    /// Hand this frame's share of the pending distance to `scroll_by` (positive = down) and ask for
    /// another frame while any is left. Shares are whole device pixels: text and boxes round
    /// fractions differently and would jitter against each other.
    pub fn step(&mut self, window: &mut Window, scroll_by: impl FnOnce(f32)) {
        if self.pending == 0.0 {
            *self = Self::default();
            return;
        }
        let now = Instant::now();
        let dt = self
            .last_frame
            .map_or(1.0 / 60.0, |t| (now - t).as_secs_f32())
            .min(0.05);
        self.last_frame = Some(now);
        let decay = (-OMEGA * dt).exp();
        let c = OMEGA * self.pending - self.velocity;
        let left = (self.pending + c * dt) * decay;
        self.velocity = OMEGA * left - c * decay;
        self.carry += self.pending - left;
        self.pending = left;
        if self.pending.abs() < 0.5 && self.velocity.abs() < 20.0 {
            self.carry += self.pending;
            self.pending = 0.0;
            self.velocity = 0.0;
        }
        let scale = window.scale_factor();
        let step = (self.carry * scale).round() / scale;
        self.carry = if self.pending == 0.0 {
            0.0
        } else {
            self.carry - step
        };
        scroll_by(step);

        if self.pending != 0.0 {
            window.request_animation_frame();
        }
    }
}

/// Invisible overlay that turns notched wheel events over its bounds into `push(view, dy, cx)`
/// calls. The event is captured, so the list underneath never also jumps. Anything occluding the
/// overlay (a modal, a menu) keeps its own wheel events.
pub fn wheel_capture<V: 'static>(
    cx: &mut Context<V>,
    push: fn(&mut V, f32, &mut Context<V>),
) -> impl IntoElement {
    let me = cx.entity();
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |_, hitbox, window: &mut Window, _: &mut App| {
            window.on_mouse_event(move |ev: &ScrollWheelEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture
                    || ev.modifiers.secondary()
                    || !hitbox.should_handle_scroll(window)
                {
                    return;
                }
                if let ScrollDelta::Lines(lines) = ev.delta {
                    me.update(cx, |t, cx| push(t, -lines.y * WHEEL_LINE_PX, cx));
                    cx.stop_propagation();
                }
            });
        },
    )
    .absolute()
    .size_full()
}
