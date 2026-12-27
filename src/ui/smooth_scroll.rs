use gpui::{prelude::*, *};
use std::{cell::RefCell, cmp::Ordering, collections::HashMap, ops::Deref, rc::Rc, time::Instant};

const WHEEL_OMEGA: f32 = 36.0;
const TRACKPAD_OMEGA: f32 = 70.0;
const SETTLE_DISTANCE: f32 = 0.03;
const SETTLE_VELOCITY: f32 = 0.4;
const EPSILON: f32 = 0.001;

fn clamp_offset(value: f32, max: f32) -> f32 {
    value.clamp(-max.max(0.0), 0.0)
}

fn spring_step(pos: f32, vel: f32, target: f32, omega: f32, dt: f32) -> (f32, f32) {
    let delta = pos - target;
    let decay = (-omega * dt).exp();
    let slope = vel + omega * delta;
    let next_pos = target + (delta + slope * dt) * decay;
    let next_vel = (vel - omega * slope * dt) * decay;
    (next_pos, next_vel)
}

fn approx_eq(a: Point<f32>, b: Point<f32>) -> bool {
    (a.x - b.x).abs() <= 0.05 && (a.y - b.y).abs() <= 0.05
}

fn offset_f32(offset: Point<Pixels>) -> Point<f32> {
    point(f32::from(offset.x), f32::from(offset.y))
}

fn max_f32(offset: Point<Pixels>) -> Point<f32> {
    point(f32::from(offset.x).max(0.0), f32::from(offset.y).max(0.0))
}

struct ScrollAnim {
    target: Point<f32>,
    velocity: Point<f32>,
    last_applied: Point<f32>,
    last_tick: Option<Instant>,
    active: bool,
    omega: f32,
}

impl Default for ScrollAnim {
    fn default() -> Self {
        Self {
            target: point(0.0, 0.0),
            velocity: point(0.0, 0.0),
            last_applied: point(0.0, 0.0),
            last_tick: None,
            active: false,
            omega: WHEEL_OMEGA,
        }
    }
}

#[derive(Clone)]
pub struct SmoothHandle {
    scroll: ScrollHandle,
    anim: Rc<RefCell<ScrollAnim>>,
}

impl SmoothHandle {
    pub fn new() -> Self {
        Self {
            scroll: ScrollHandle::new(),
            anim: Rc::new(RefCell::new(ScrollAnim::default())),
        }
    }

    fn same_state(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.anim, &other.anim)
    }

    fn current_and_max(&self) -> (Point<f32>, Point<f32>) {
        (
            offset_f32(self.scroll.offset()),
            max_f32(self.scroll.max_offset()),
        )
    }

    pub fn scroll_by(
        &self,
        dx: f32,
        dy: f32,
        precise: bool,
        now: Instant,
        omega_override: Option<f32>,
    ) -> bool {
        if dx.abs() <= EPSILON && dy.abs() <= EPSILON {
            return false;
        }
        let (cur, max) = self.current_and_max();
        let mut anim = self.anim.borrow_mut();
        if !anim.active || !approx_eq(cur, anim.last_applied) {
            anim.active = false;
            anim.velocity = point(0.0, 0.0);
            anim.target = cur;
            anim.last_applied = cur;
            anim.last_tick = None;
        }
        let base = anim.target;
        let next = point(
            clamp_offset(base.x + dx, max.x),
            clamp_offset(base.y + dy, max.y),
        );
        if approx_eq(base, next) {
            return false;
        }
        anim.target = next;
        anim.omega = omega_override.unwrap_or(if precise { TRACKPAD_OMEGA } else { WHEEL_OMEGA });
        if !anim.active {
            anim.active = true;
            anim.last_tick = Some(now);
        }
        true
    }

    fn tick(&self, now: Instant) -> bool {
        let (cur, max) = self.current_and_max();
        let mut anim = self.anim.borrow_mut();
        if !anim.active {
            return false;
        }
        if !approx_eq(cur, anim.last_applied) {
            anim.active = false;
            anim.velocity = point(0.0, 0.0);
            anim.target = cur;
            anim.last_applied = cur;
            anim.last_tick = None;
            return false;
        }
        anim.target.x = clamp_offset(anim.target.x, max.x);
        anim.target.y = clamp_offset(anim.target.y, max.y);
        let dt = anim
            .last_tick
            .map(|tick| now.saturating_duration_since(tick).as_secs_f32())
            .unwrap_or(0.0)
            .clamp(0.0, 0.1);
        anim.last_tick = Some(now);
        if dt <= 0.0 {
            return true;
        }

        let omega = anim.omega.max(8.0);
        let target = anim.target;
        let (mut nx, mut vx) = spring_step(cur.x, anim.velocity.x, target.x, omega, dt);
        let (mut ny, mut vy) = spring_step(cur.y, anim.velocity.y, target.y, omega, dt);

        let done_x = (nx - target.x).abs() <= SETTLE_DISTANCE && vx.abs() <= SETTLE_VELOCITY;
        let done_y = (ny - target.y).abs() <= SETTLE_DISTANCE && vy.abs() <= SETTLE_VELOCITY;
        if done_x {
            nx = target.x;
            vx = 0.0;
        }
        if done_y {
            ny = target.y;
            vy = 0.0;
        }
        if nx > 0.0 {
            nx = 0.0;
            vx = vx.min(0.0);
        } else if nx < -max.x {
            nx = -max.x;
            vx = vx.max(0.0);
        }
        if ny > 0.0 {
            ny = 0.0;
            vy = vy.min(0.0);
        } else if ny < -max.y {
            ny = -max.y;
            vy = vy.max(0.0);
        }

        if (nx - cur.x).abs() > 1e-5 || (ny - cur.y).abs() > 1e-5 {
            self.scroll.set_offset(point(px(nx), px(ny)));
        }
        anim.last_applied = point(nx, ny);
        anim.velocity = point(vx, vy);
        let done = done_x && done_y;
        if done {
            anim.active = false;
            anim.last_tick = None;
        }
        !done
    }

    fn stop(&self) {
        let (cur, _) = self.current_and_max();
        let mut anim = self.anim.borrow_mut();
        anim.active = false;
        anim.velocity = point(0.0, 0.0);
        anim.target = cur;
        anim.last_applied = cur;
        anim.last_tick = None;
    }

    fn reset_to_origin(&self) {
        self.scroll.set_offset(point(px(0.), px(0.)));
        *self.anim.borrow_mut() = ScrollAnim::default();
    }

    fn is_animating(&self) -> bool {
        self.anim.borrow().active
    }
}

impl Default for SmoothHandle {
    fn default() -> Self {
        Self::new()
    }
}

impl Deref for SmoothHandle {
    type Target = ScrollHandle;

    fn deref(&self) -> &Self::Target {
        &self.scroll
    }
}

#[derive(Default)]
struct Registry {
    by_key: HashMap<String, SmoothHandle>,
    active: Vec<SmoothHandle>,
    next: Vec<SmoothHandle>,
}

#[derive(Clone, Default)]
pub struct SmoothScroll {
    registry: Rc<RefCell<Registry>>,
}

impl SmoothScroll {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn area(&self, key: impl Into<String>) -> SmoothHandle {
        let key = key.into();
        let mut registry = self.registry.borrow_mut();
        let handle = registry.by_key.entry(key).or_default().clone();
        if !registry.next.iter().any(|h| h.same_state(&handle)) {
            registry.next.push(handle.clone());
        }
        handle
    }

    pub fn tracked<'a>(&self, handle: &'a SmoothHandle) -> &'a SmoothHandle {
        let mut registry = self.registry.borrow_mut();
        if !registry.next.iter().any(|h| h.same_state(handle)) {
            registry.next.push(handle.clone());
        }
        handle
    }

    pub fn reset(&self, key: &str) {
        let handle = {
            let registry = self.registry.borrow();
            registry.by_key.get(key).cloned()
        };
        if let Some(handle) = handle {
            handle.reset_to_origin();
        }
    }

    pub fn tick(&self, now: Instant) {
        let handles: Vec<SmoothHandle> = {
            let registry = self.registry.borrow();
            registry.active.clone()
        };
        for handle in handles {
            handle.tick(now);
        }
    }

    pub fn begin_frame(&self) {
        self.registry.borrow_mut().next.clear();
    }

    pub fn finish_frame(&self) -> bool {
        let mut registry = self.registry.borrow_mut();
        let next = std::mem::take(&mut registry.next);
        for old in &registry.active {
            if !next.iter().any(|h| h.same_state(old)) {
                old.stop();
            }
        }
        registry
            .by_key
            .retain(|_, handle| next.iter().any(|h| h.same_state(handle)));
        let animating = next.iter().any(SmoothHandle::is_animating);
        registry.active = next;
        animating
    }

    pub fn handle_scroll_event(
        &self,
        event: &ScrollEvent,
        line_height: Pixels,
        now: Instant,
    ) -> bool {
        let delta = event.delta.pixel_delta(line_height);
        let dx = f32::from(delta.x);
        let dy = f32::from(delta.y);
        if dx.abs() <= EPSILON && dy.abs() <= EPSILON {
            return false;
        }
        let candidate = {
            let registry = self.registry.borrow();
            registry
                .active
                .iter()
                .filter_map(|handle| {
                    let bounds = handle.scroll.bounds();
                    if bounds.size.width <= px(0.) || bounds.size.height <= px(0.) {
                        return None;
                    }
                    if !bounds.contains(&event.position) {
                        return None;
                    }
                    let max = max_f32(handle.scroll.max_offset());
                    let handles_x = dx.abs() > EPSILON && max.x > 0.5;
                    let handles_y = dy.abs() > EPSILON && max.y > 0.5;
                    if !handles_x && !handles_y {
                        return None;
                    }
                    let left = f32::from(bounds.origin.x);
                    let top = f32::from(bounds.origin.y);
                    let right = left + f32::from(bounds.size.width);
                    let bottom = top + f32::from(bounds.size.height);
                    let area = (right - left) * (bottom - top);
                    Some((area, handle.clone()))
                })
                .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(Ordering::Equal))
                .map(|(_, handle)| handle)
        };
        let Some(handle) = candidate else {
            return false;
        };
        handle.scroll_by(dx, dy, event.delta.precise(), now, None);
        true
    }

    pub fn watcher(&self) -> impl IntoElement {
        let smooth = self.clone();
        canvas(
            |_, _, _| (),
            move |_, _, window, _cx| {
                let smooth = smooth.clone();
                let view = window.current_view();
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    if smooth.handle_scroll_event(event, window.line_height(), Instant::now()) {
                        cx.stop_propagation();
                        cx.notify(view);
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_0()
    }
}

#[cfg(test)]
mod tests {
    use super::{WHEEL_OMEGA, clamp_offset, spring_step};

    #[test]
    fn spring_converges_monotonically_without_overshoot() {
        let mut pos = 0.0;
        let mut vel = 0.0;
        let target = -72.0;
        let dt = 1.0 / 240.0;
        for _ in 0..240 {
            let (np, nv) = spring_step(pos, vel, target, WHEEL_OMEGA, dt);
            assert!(np <= pos + 1e-4, "scrolled backward: {np} > {pos}");
            assert!(np >= target - 0.05, "overshot target: {np} < {target}");
            pos = np;
            vel = nv;
        }
        assert!((pos - target).abs() < 0.01, "did not settle: {pos}");
    }

    #[test]
    fn spring_is_frame_rate_independent() {
        let dt = 1.0 / 240.0;
        let mut at_240 = (0.0, 0.0);
        for _ in 0..24 {
            at_240 = spring_step(at_240.0, at_240.1, -72.0, WHEEL_OMEGA, dt);
        }
        let mut at_60 = (0.0, 0.0);
        for _ in 0..6 {
            at_60 = spring_step(at_60.0, at_60.1, -72.0, WHEEL_OMEGA, dt * 4.0);
        }
        assert!((at_240.0 - at_60.0).abs() < 0.01);
        assert!((at_240.1 - at_60.1).abs() < 0.1);
    }

    #[test]
    fn clamps_offsets_to_scroll_bounds() {
        assert_eq!(clamp_offset(12.0, 100.0), 0.0);
        assert_eq!(clamp_offset(-150.0, 100.0), -100.0);
        assert_eq!(clamp_offset(-30.0, 100.0), -30.0);
        assert_eq!(clamp_offset(-5.0, 0.0), 0.0);
    }
}
