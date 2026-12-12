//! Rilevamento e geometria delle rette.
//!
//! Il rilevamento pagina lavora su rette in forma normale
//! `x·cosθ + y·sinθ = ρ`: è la rappresentazione naturale per l'accumulatore
//! di Hough e rende banale l'intersezione fra i lati del foglio.

use scannio_core::geom::P;

/// Retta in forma normale. `theta` è l'angolo della normale in radianti.
#[derive(Clone, Copy, Debug)]
pub struct Line {
    pub theta: f32,
    pub rho: f32,
}

impl Line {
    pub fn new(theta: f32, rho: f32) -> Self {
        Self { theta, rho }
    }

    /// Retta passante per due punti.
    pub fn from_points(a: P, b: P) -> Self {
        let d = b.sub(a);
        let n = P::new(-d.y, d.x).normalized();
        let theta = n.y.atan2(n.x);
        let rho = a.x * theta.cos() + a.y * theta.sin();
        Self { theta, rho }
    }

    /// Direzione della retta (unitaria).
    pub fn dir(&self) -> P {
        P::new(-self.theta.sin(), self.theta.cos())
    }

    pub fn normal(&self) -> P {
        P::new(self.theta.cos(), self.theta.sin())
    }

    pub fn distance_to(&self, p: P) -> f32 {
        (p.x * self.theta.cos() + p.y * self.theta.sin() - self.rho).abs()
    }

    pub fn signed_distance(&self, p: P) -> f32 {
        p.x * self.theta.cos() + p.y * self.theta.sin() - self.rho
    }

    /// Punto sulla retta più vicino a `p`.
    pub fn project(&self, p: P) -> P {
        let d = self.signed_distance(p);
        p.sub(self.normal().mul(d))
    }

    /// Angolo della retta (non della normale) in gradi, normalizzato in [0,180).
    pub fn orientation_deg(&self) -> f32 {
        let mut a = self.theta.to_degrees() + 90.0;
        while a < 0.0 {
            a += 180.0;
        }
        while a >= 180.0 {
            a -= 180.0;
        }
        a
    }

    pub fn intersect(&self, o: &Line) -> Option<P> {
        let dt = o.theta - self.theta;
        let s = dt.sin();
        if s.abs() < 1e-4 {
            return None;
        }
        let x = (self.rho * o.theta.sin() - o.rho * self.theta.sin()) / s;
        let y = (o.rho * self.theta.cos() - self.rho * o.theta.cos()) / s;
        Some(P::new(x as f32, y as f32))
    }
}

/// Picco dell'accumulatore di Hough.
#[derive(Clone, Copy, Debug)]
pub struct HoughPeak {
    pub line: Line,
    pub votes: u32,
}

/// Accumulatore di Hough con risoluzione `theta_step` (radianti) e 1 px su ρ.
///
/// Restituisce i picchi con soppressione dei non-massimi locali, ordinati per
/// numero di voti decrescente.
pub fn hough_peaks(
    mask: &[bool],
    w: usize,
    h: usize,
    theta_step_deg: f32,
    min_votes: u32,
    max_peaks: usize,
) -> Vec<HoughPeak> {
    let n_theta = ((180.0 / theta_step_deg).round() as usize).max(8);
    let diag = ((w * w + h * h) as f32).sqrt();
    let n_rho = (2.0 * diag).ceil() as usize + 1;
    let mut acc = vec![0u32; n_theta * n_rho];
    let (sin, cos): (Vec<f32>, Vec<f32>) = (0..n_theta)
        .map(|i| {
            let t = (i as f32) * theta_step_deg.to_radians();
            (t.sin(), t.cos())
        })
        .unzip();

    for y in 0..h {
        let base = y * w;
        for x in 0..w {
            if !mask[base + x] {
                continue;
            }
            let (xf, yf) = (x as f32, y as f32);
            for ti in 0..n_theta {
                let rho = xf * cos[ti] + yf * sin[ti] + diag;
                let ri = rho as usize;
                if ri < n_rho {
                    acc[ti * n_rho + ri] += 1;
                }
            }
        }
    }

    // Soppressione dei non-massimi: finestra 3x3 in (theta, rho).
    let mut peaks = Vec::new();
    for ti in 0..n_theta {
        for ri in 1..n_rho - 1 {
            let v = acc[ti * n_rho + ri];
            if v < min_votes {
                continue;
            }
            let mut is_max = true;
            for dt in -1i32..=1 {
                let tt = (ti as i32 + dt).rem_euclid(n_theta as i32) as usize;
                for dr in -1i32..=1 {
                    if dt == 0 && dr == 0 {
                        continue;
                    }
                    let rr = (ri as i32 + dr).clamp(0, n_rho as i32 - 1) as usize;
                    if acc[tt * n_rho + rr] > v {
                        is_max = false;
                        break;
                    }
                }
                if !is_max {
                    break;
                }
            }
            if is_max {
                peaks.push(HoughPeak {
                    line: Line::new(
                        (ti as f32) * theta_step_deg.to_radians(),
                        ri as f32 - diag,
                    ),
                    votes: v,
                });
            }
        }
    }
    peaks.sort_by(|a, b| b.votes.cmp(&a.votes));
    peaks.truncate(max_peaks);
    peaks
}

/// Fit ai minimi quadrati totali (PCA) di un insieme di punti.
pub fn fit_line_tls(points: &[P]) -> Option<Line> {
    if points.len() < 2 {
        return None;
    }
    let n = points.len() as f32;
    let (mut mx, mut my) = (0f32, 0f32);
    for p in points {
        mx += p.x;
        my += p.y;
    }
    mx /= n;
    my /= n;
    let (mut sxx, mut syy, mut sxy) = (0f32, 0f32, 0f32);
    for p in points {
        let dx = p.x - mx;
        let dy = p.y - my;
        sxx += dx * dx;
        syy += dy * dy;
        sxy += dx * dy;
    }
    // Direzione principale della nuvola di punti.
    let theta_dir = 0.5 * (2.0 * sxy).atan2(sxx - syy);
    let dir = P::new(theta_dir.cos(), theta_dir.sin());
    // Normale = direzione ruotata di 90°.
    let nrm = P::new(-dir.y, dir.x);
    let theta = nrm.y.atan2(nrm.x);
    let rho = mx * theta.cos() + my * theta.sin();
    Some(Line::new(theta, rho))
}

/// Fit robusto (RANSAC + rifinitura TLS) di una retta su punti rumorosi.
pub fn fit_line_ransac(points: &[P], iters: usize, tol: f32) -> Option<Line> {
    if points.len() < 4 {
        return fit_line_tls(points);
    }
    let mut best_inliers: Vec<usize> = Vec::new();
    let mut seed = 0x9E3779B9u32;
    let mut rnd = || {
        // xorshift deterministico: i test restano riproducibili.
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    for _ in 0..iters {
        let i = (rnd() as usize) % points.len();
        let j = (rnd() as usize) % points.len();
        if i == j {
            continue;
        }
        let l = Line::from_points(points[i], points[j]);
        let inliers: Vec<usize> = points
            .iter()
            .enumerate()
            .filter(|(_, p)| l.distance_to(**p) <= tol)
            .map(|(k, _)| k)
            .collect();
        if inliers.len() > best_inliers.len() {
            best_inliers = inliers;
        }
    }
    if best_inliers.len() < 3 {
        return None;
    }
    let pts: Vec<P> = best_inliers.iter().map(|&i| points[i]).collect();
    fit_line_tls(&pts)
}

/// Copertura di una retta da parte della maschera dei bordi.
///
/// Restituisce (frazione coperta, lunghezza dell'intervallo coperto, inlier).
pub fn line_coverage(
    line: &Line,
    mask: &[bool],
    w: usize,
    h: usize,
    tol: f32,
) -> (f32, f32, usize) {
    let mut covered = 0usize;
    let mut total = 0usize;
    let mut min_hit = f32::MAX;
    let mut max_hit = f32::MIN;
    let dir = line.dir();
    let origin = line.normal().mul(line.rho);
    let t_limit = (w.max(h)) as f32 * 1.5;
    let mut t = -t_limit;
    while t <= t_limit {
        let p = origin.add(dir.mul(t));
        if p.x >= -1.0 && p.y >= -1.0 && p.x <= w as f32 && p.y <= h as f32 {
            total += 1;
            let mut hit = false;
            let r = tol.ceil() as i32;
            let xi = p.x.round() as i32;
            let yi = p.y.round() as i32;
            'outer: for dy in -r..=r {
                for dx in -r..=r {
                    let xx = xi + dx;
                    let yy = yi + dy;
                    if xx < 0 || yy < 0 || xx >= w as i32 || yy >= h as i32 {
                        continue;
                    }
                    if mask[yy as usize * w + xx as usize] {
                        hit = true;
                        break 'outer;
                    }
                }
            }
            if hit {
                covered += 1;
                min_hit = min_hit.min(t);
                max_hit = max_hit.max(t);
            }
        }
        t += 1.0;
    }
    let coverage = if total > 0 {
        covered as f32 / total as f32
    } else {
        0.0
    };
    let span = if max_hit > min_hit { max_hit - min_hit } else { 0.0 };
    (coverage, span, covered)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_intersection() {
        let a = Line::new(0.0, 10.0); // x = 10
        let b = Line::new(std::f32::consts::FRAC_PI_2, 20.0); // y = 20
        let p = a.intersect(&b).unwrap();
        assert!((p.x - 10.0).abs() < 0.01 && (p.y - 20.0).abs() < 0.01);
    }

    #[test]
    fn ransac_recovers_line() {
        let mut pts = Vec::new();
        for i in 0..50 {
            pts.push(P::new(i as f32, 0.5 * i as f32 + 3.0));
        }
        for i in 0..10 {
            pts.push(P::new(i as f32 * 3.0, 40.0 - i as f32));
        }
        let l = fit_line_ransac(&pts, 200, 1.0).unwrap();
        // Retta y = 0.5x + 3 -> normale (-0.447, 0.894), rho = 2.683
        assert!((l.distance_to(P::new(0.0, 3.0))) < 0.5);
        assert!((l.distance_to(P::new(40.0, 23.0))) < 0.5);
    }
}
