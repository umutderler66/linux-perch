//! Spring animations, easing curves, seek wave, and Catmull-Rom graph smoothing.

use std::f32::consts::TAU;

/// Underdamped/critically-damped 1D spring.
#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub value: f32,
    pub target: f32,
    pub velocity: f32,
    pub stiffness: f32,
    pub damping: f32,
}

impl Spring {
    pub const fn new(initial: f32, stiffness: f32, damping: f32) -> Self {
        Self {
            value: initial,
            target: initial,
            velocity: 0.0,
            stiffness,
            damping,
        }
    }

    pub const fn island(initial: f32) -> Self {
        Self::new(initial, 320.0, 31.0)
    }

    pub const fn snappy(initial: f32) -> Self {
        Self::new(initial, 420.0, 34.0)
    }

    pub fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    pub fn snap(&mut self, value: f32) {
        self.value = value;
        self.target = value;
        self.velocity = 0.0;
    }

    pub fn is_settled(&self) -> bool {
        (self.value - self.target).abs() < 0.05 && self.velocity.abs() < 0.05
    }

    pub fn step(&mut self, dt_secs: f32) -> bool {
        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }
        let dt = dt_secs.clamp(0.001, 0.035);
        let steps = if dt > 0.016 { 2 } else { 1 };
        let h = dt / steps as f32;
        for _ in 0..steps {
            let force = (self.target - self.value) * self.stiffness;
            let accel = force - self.velocity * self.damping;
            self.velocity += accel * h;
            self.value += self.velocity * h;
        }
        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
        }
        true
    }
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

pub fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Points of a traveling sine wave from `x0` to `x1` around `cy`, tapering smoothly to the thumb.
pub fn wave_points(
    x0: f32,
    x1: f32,
    cy: f32,
    amp: f32,
    wavelength: f32,
    phase: f32,
    taper: f32,
) -> Vec<(f32, f32)> {
    const STEP: f32 = 1.5;
    if x1 <= x0 {
        return Vec::new();
    }
    let n = ((x1 - x0) / STEP).ceil() as usize;
    let k = TAU / wavelength.max(1.0);
    (0..=n)
        .map(|i| {
            let x = (x0 + i as f32 * STEP).min(x1);
            let t = ((x1 - x) / taper.max(f32::EPSILON)).clamp(0.0, 1.0);
            let ease = t * t * (3.0 - 2.0 * t);
            let y = if amp == 0.0 {
                cy
            } else {
                cy - amp * ease * ((x - x0) * k - phase).sin()
            };
            (x, y)
        })
        .collect()
}

/// Catmull-Rom curve through `values` in `0.0..=1.0`, sampled `per_seg` times per segment.
pub fn smooth(values: &[f32], per_seg: usize) -> Vec<f32> {
    if values.len() < 2 || per_seg < 2 {
        return values.to_vec();
    }
    let at = |i: isize| values[i.clamp(0, values.len() as isize - 1) as usize];
    let mut out = Vec::with_capacity((values.len() - 1) * per_seg + 1);
    for i in 0..values.len() as isize - 1 {
        let (p0, p1, p2, p3) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        for j in 0..per_seg {
            let t = j as f32 / per_seg as f32;
            let (t2, t3) = (t * t, t * t * t);
            let v = 0.5
                * (2.0 * p1
                    + (p2 - p0) * t
                    + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
                    + (3.0 * p1 - p0 - 3.0 * p2 + p3) * t3);
            out.push(v.clamp(0.0, 1.0));
        }
    }
    out.push(values[values.len() - 1]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_converges_to_target() {
        let mut s = Spring::island(34.0);
        s.set_target(274.0);
        for _ in 0..240 {
            s.step(1.0 / 60.0);
        }
        assert!(s.is_settled());
        assert!((s.value - 274.0).abs() < 0.01);
    }

    #[test]
    fn wave_meets_centre_line_at_thumb() {
        for phase in [0.0, 0.8, 2.5, 4.7] {
            let pts = wave_points(0.0, 120.0, 10.0, 3.0, 20.0, phase, 8.0);
            let last = pts.last().unwrap();
            assert_eq!(last.0, 120.0);
            assert!((last.1 - 10.0).abs() < 1e-3);
        }
    }

    #[test]
    fn catmull_rom_passes_through_samples_and_stays_clamped() {
        let v = [0.0, 1.0, 0.25, 0.85, 0.0];
        let s = smooth(&v, 4);
        assert!(s.iter().all(|x| (0.0..=1.0).contains(x)));
        for (i, x) in v.iter().enumerate() {
            assert!((s[i * 4] - x).abs() < 1e-5);
        }
    }
}
