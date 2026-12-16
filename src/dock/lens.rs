//! Smooth Gaussian dock icon hover magnification lens.

#[derive(Clone, Debug)]
pub struct Lens {
    pub scales: Vec<f32>,
    pub max_zoom: f32,
}

impl Lens {
    pub fn new(count: usize, max_zoom: f32) -> Self {
        Self {
            scales: vec![1.0; count],
            max_zoom: max_zoom.clamp(1.0, 1.8),
        }
    }

    pub fn resize(&mut self, count: usize, max_zoom: f32) {
        self.max_zoom = max_zoom.clamp(1.0, 1.8);
        self.scales.resize(count, 1.0);
    }

    /// Steps magnification scales smoothly toward targets based on pointer position along icon centers.
    pub fn step(&mut self, hover_x: Option<f32>, centers_x: &[f32], dt_secs: f32) -> bool {
        if self.scales.len() != centers_x.len() {
            self.scales.resize(centers_x.len(), 1.0);
        }
        let speed = (dt_secs * 16.0).clamp(0.05, 0.55);
        let sigma = 68.0_f32;
        let mut changed = false;

        for (i, s) in self.scales.iter_mut().enumerate() {
            let target = match hover_x {
                Some(hx) => {
                    let dist = (centers_x[i] - hx).abs();
                    let w = (-0.5 * (dist / sigma).powi(2)).exp();
                    1.0 + (self.max_zoom - 1.0) * w
                }
                None => 1.0,
            };
            let next = *s + (target - *s) * speed;
            if (next - *s).abs() > 0.002 {
                *s = next;
                changed = true;
            } else {
                *s = target;
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lens_peaks_at_hovered_icon_and_decays_smoothly() {
        let mut lens = Lens::new(5, 1.4);
        let centers = [40.0, 90.0, 140.0, 190.0, 240.0];
        for _ in 0..30 {
            lens.step(Some(140.0), &centers, 1.0 / 60.0);
        }
        assert!(lens.scales[2] > lens.scales[1]);
        assert!(lens.scales[1] > lens.scales[0]);
        assert!((lens.scales[2] - 1.4).abs() < 0.05);
    }
}
