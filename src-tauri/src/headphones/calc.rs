//! Headphone correction, ported from AutoEq (MIT, Jaakko Pasanen), commit
//! 7ae0f56d53074872b028649617a22bbb4232feb7: interpolation, centering, error,
//! smoothing, slope limits and filter start values follow
//! `autoeq/frequency_response.py` and `autoeq/peq.py`. The filter fit solves
//! the same loss with a bounded Levenberg-Marquardt instead of SciPy's SLSQP.
//! Measured errors against the original are in docs/PLANNING-MEUS-FONES-0.9.0.md.
use crate::equalizer::{EqBand, EqFilterType};
use crate::shared_dsp::safety::coefficients;
use std::f64::consts::PI;

pub(crate) const RATE: u32 = 48_000;
pub(crate) const MAX_FILTERS: usize = 10;
/// Region where AutoEq replaces detail with a two-octave average.
pub(crate) const TREBLE_FROM_HZ: f64 = 6_000.;
const TREBLE_TO_HZ: f64 = 8_000.;
const STEP: f64 = 1.01;
const FIT_STEP: f64 = 1.02;
const WINDOW: f64 = 1. / 12.;
const TREBLE_WINDOW: f64 = 2.;
const MAX_BOOST_DB: f64 = 6.;
const MAX_SLOPE: f64 = 18.;
const SHELF_Q: f64 = 0.7;
pub(crate) const BASS_HZ: f64 = 105.;
pub(crate) const TREBLE_HZ: f64 = 10_000.;
const PEAK_Q: (f64, f64) = (0.18248, 6.);
const PEAK_HZ: (f64, f64) = (20., 10_000.);
const GAIN_DB: f64 = 15.;

/// A curve sampled at its own frequencies, in ascending order.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Curve {
    pub(crate) hz: Vec<f64>,
    pub(crate) db: Vec<f64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Taste {
    pub(crate) bass_db: f64,
    pub(crate) treble_db: f64,
    pub(crate) tilt_db: f64,
}

pub(crate) fn grid(step: f64) -> Vec<f64> {
    let mut hz = Vec::with_capacity(700);
    let mut f = 20.;
    while f <= 20_000. {
        hz.push(f);
        f *= step;
    }
    hz
}

/// Straight lines over log frequency, continued past both ends.
pub(crate) fn interpolate(curve: &Curve, hz: &[f64]) -> Vec<f64> {
    let last = curve.hz.len() - 1;
    let mut at = 1;
    hz.iter().map(|f| {
        while at < last && *f > curve.hz[at] { at += 1; }
        let (a, b) = (curve.hz[at - 1].log10(), curve.hz[at].log10());
        curve.db[at - 1] + (curve.db[at] - curve.db[at - 1]) * (f.log10() - a) / (b - a)
    }).collect()
}

fn centered(curve: &Curve, hz: &[f64]) -> Vec<f64> {
    let values = interpolate(curve, hz);
    let at_1k = interpolate(&Curve { hz: hz.to_vec(), db: values.clone() }, &[1000.])[0];
    values.into_iter().map(|v| v - at_1k).collect()
}

fn band(filter_type: EqFilterType, hz: f64, q: f64, gain: f64) -> EqBand {
    EqBand { id: String::new(), enabled: true, filter_type, frequency_hz: hz, gain_db: gain, q }
}

/// Magnitude of one filter in dB, with the coefficients the engine uses.
fn filter_db(b: &EqBand, sin2: &[f64]) -> Vec<f64> {
    let [b0, b1, b2, a1, a2] = coefficients(b, RATE);
    sin2.iter().map(|phi| {
        let num = (b0 + b1 + b2).powi(2) + (b0 * b2 * phi - (b1 * (b0 + b2) + 4. * b0 * b2)) * phi;
        let den = (1. + a1 + a2).powi(2) + (a2 * phi - (a1 * (1. + a2) + 4. * a2)) * phi;
        10. * (num / den).log10()
    }).collect()
}

fn sin2(hz: &[f64]) -> Vec<f64> {
    hz.iter().map(|f| 4. * (PI * f / RATE as f64).sin().powi(2)).collect()
}

pub(crate) fn response(bands: &[EqBand], hz: &[f64]) -> Vec<f64> {
    let phi = sin2(hz);
    let mut total = vec![0.; hz.len()];
    for b in bands.iter().filter(|b| b.enabled && b.gain_db != 0.) {
        for (sum, v) in total.iter_mut().zip(filter_db(b, &phi)) { *sum += v; }
    }
    total
}

pub(crate) fn taste_db(taste: Taste, hz: &[f64]) -> Vec<f64> {
    let shelves = [
        band(EqFilterType::LowShelf, BASS_HZ, SHELF_Q, taste.bass_db),
        band(EqFilterType::HighShelf, TREBLE_HZ, SHELF_Q, taste.treble_db),
    ];
    let center = 20. * 1000f64.sqrt();
    response(&shelves, hz).into_iter().zip(hz)
        .map(|(v, f)| v + (f / center).log2() * taste.tilt_db).collect()
}

/// Measurement minus target, shifted so that its mean from 100 Hz to 10 kHz is zero.
pub(crate) fn error_db(measurement: &Curve, target: &Curve, target_bass_db: f64) -> Curve {
    let hz = grid(STEP);
    let boost = response(&[band(EqFilterType::LowShelf, BASS_HZ, SHELF_Q, target_bass_db)], &hz);
    let mut db: Vec<f64> = centered(measurement, &hz).iter().zip(centered(target, &hz)).zip(boost)
        .map(|((raw, target), boost)| raw - target - boost).collect();
    let middle: Vec<f64> = hz.iter().zip(&db)
        .filter(|(f, _)| (100. ..=10_000.).contains(*f)).map(|(_, v)| *v).collect();
    let mean = middle.iter().sum::<f64>() / middle.len() as f64;
    db.iter_mut().for_each(|v| *v -= mean);
    Curve { hz, db }
}

fn window_len(octaves: f64) -> usize {
    let n = (octaves * 2f64.ln() / STEP.ln()).round_ties_even() as usize;
    if n % 2 == 0 { n + 1 } else { n }
}

/// Moving quadratic fit (Savitzky-Golay); both ends use the fit of the outermost window.
fn savgol(y: &[f64], window: usize) -> Vec<f64> {
    let m = (window / 2) as i64;
    let mf = m as f64;
    let norm = (2. * mf + 3.) * (2. * mf + 1.) * (2. * mf - 1.);
    let weights: Vec<f64> = (-m..=m)
        .map(|i| 3. * (3. * mf * mf + 3. * mf - 1. - 5. * (i * i) as f64) / norm).collect();
    let n = y.len();
    let h = m as usize;
    let mut out = vec![0.; n];
    for i in h..n - h {
        out[i] = weights.iter().zip(&y[i - h..=i + h]).map(|(w, v)| w * v).sum();
    }
    let mean2 = mf * (mf + 1.) / 3.;
    let edge = |part: &[f64]| {
        let (mut c0, mut c1, mut c2, mut n1, mut n2) = (0., 0., 0., 0., 0.);
        for (i, v) in (-m..=m).zip(part) {
            let x = i as f64;
            let q = x * x - mean2;
            c0 += v; c1 += x * v; c2 += q * v; n1 += x * x; n2 += q * q;
        }
        let (c0, c1, c2) = (c0 / window as f64, c1 / n1, c2 / n2);
        move |x: f64| c0 + c1 * x + c2 * (x * x - mean2)
    };
    let (first, last) = (edge(&y[..window]), edge(&y[n - window..]));
    for i in 0..h {
        out[i] = first(i as f64 - mf);
        out[n - 1 - i] = last(mf - i as f64);
    }
    out
}

fn treble_share(f: f64) -> f64 {
    let center = (TREBLE_FROM_HZ * TREBLE_TO_HZ).sqrt().log10();
    let quarter = (TREBLE_TO_HZ.log10() - center) / 4.;
    1. / (1. + (-(f.log10() - center) / quarter).exp())
}

fn smooth(y: &[f64], hz: &[f64], window: f64, treble_window: f64) -> Vec<f64> {
    let normal = savgol(y, window_len(window));
    if window == treble_window { return normal; }
    let treble = savgol(y, window_len(treble_window));
    hz.iter().zip(normal.into_iter().zip(treble)).map(|(f, (n, t))| {
        let k = treble_share(*f);
        n * (1. - k) + t * k
    }).collect()
}

/// Light smoothing for drawing; never used by the correction.
pub(crate) fn display(curve: &Curve) -> Vec<f64> {
    savgol(&curve.db, window_len(WINDOW))
}

struct Peak { at: usize, prominence: f64, left_base: usize, right_base: usize }

/// Local maxima with prominence, including the middle of flat tops.
fn peaks(y: &[f64], min_prominence: f64) -> Vec<Peak> {
    let mut found = Vec::new();
    let n = y.len();
    let mut i = 1;
    while i + 1 < n {
        if y[i - 1] < y[i] {
            let mut ahead = i + 1;
            while ahead < n - 1 && y[ahead] == y[i] { ahead += 1; }
            if y[ahead] < y[i] {
                let at = (i + ahead - 1) / 2;
                let (mut left, mut left_base) = (y[at], at);
                for j in (0..=at).rev() {
                    if y[j] > y[at] { break; }
                    if y[j] < left { left = y[j]; left_base = j; }
                }
                let (mut right, mut right_base) = (y[at], at);
                for (j, v) in y.iter().enumerate().skip(at) {
                    if *v > y[at] { break; }
                    if *v < right { right = *v; right_base = j; }
                }
                let prominence = y[at] - left.max(right);
                if prominence >= min_prominence {
                    found.push(Peak { at, prominence, left_base, right_base });
                }
                i = ahead;
            }
        }
        i += 1;
    }
    found
}

fn half_width(y: &[f64], p: &Peak) -> f64 {
    let level = y[p.at] - p.prominence * 0.5;
    let mut i = p.at;
    while p.left_base < i && level < y[i] { i -= 1; }
    let mut left = i as f64;
    if y[i] < level { left += (level - y[i]) / (y[i + 1] - y[i]); }
    let mut i = p.at;
    while i < p.right_base && level < y[i] { i += 1; }
    let mut right = i as f64;
    if y[i] < level { right -= (level - y[i]) / (y[i - 1] - y[i]); }
    right - left
}

fn argmin(y: &[f64]) -> usize {
    y.iter().enumerate().fold((0, f64::INFINITY), |best, (i, v)| if *v < best.1 { (i, *v) } else { best }).0
}

/// Dips lower than both neighbours may keep their slopes.
fn limit_free(y: &[f64], peaks: &[usize], dips: &[usize]) -> Vec<bool> {
    let mut at = dips.to_vec();
    let mut level: Vec<f64> = dips.iter().map(|i| y[*i]).collect();
    match (peaks.last(), dips.last()) {
        (Some(p), d) if d.is_none_or(|d| p > d) => {
            let i = argmin(&y[*p..]) + p;
            at.push(i);
            level.push(y[i]);
        }
        _ => { at.push(y.len() - 1); level.push(y[argmin(y)]); }
    }
    let mut mask = vec![false; y.len()];
    for i in 1..at.len().saturating_sub(1) {
        let dip = at[i];
        let left = y[..dip].iter().rposition(|v| *v >= level[i - 1]).map_or(0, |i| i + 1);
        let right = y[dip..].iter().position(|v| *v >= level[i + 1]).map_or(y.len(), |i| i + dip);
        for free in mask.iter_mut().take(right).skip(left) { *free = true; }
    }
    mask
}

fn limit_rise(y: &[f64], start: usize, peaks: &[usize], free: &[bool]) -> Vec<f64> {
    let octaves = STEP.log2();
    let mut out: Vec<f64> = Vec::with_capacity(y.len());
    let mut region: Option<usize> = None;
    for i in 0..y.len() {
        if i <= start { out.push(y[i]); continue; }
        let previous = out[i - 1];
        if (y[i] - previous) / octaves > MAX_SLOPE && !free[i] {
            region.get_or_insert(i);
            out.push(previous + MAX_SLOPE * octaves);
        } else {
            if let Some(from) = region.take() {
                // A limited stretch that touches no peak is left as it was.
                if !peaks.iter().any(|p| (from..i).contains(p)) { out[from..i].copy_from_slice(&y[from..i]); }
            }
            out.push(y[i]);
        }
    }
    out
}

/// AutoEq's equalization curve: inverse of the smoothed error, with limited slopes and boost.
pub(crate) fn correction(error: &Curve) -> Vec<f64> {
    let y: Vec<f64> = smooth(&error.db, &error.hz, WINDOW, TREBLE_WINDOW).into_iter().map(|v| -v).collect();
    let negative: Vec<f64> = y.iter().map(|v| -v).collect();
    let up: Vec<usize> = peaks(&y, 1.).iter().map(|p| p.at).collect();
    let down: Vec<usize> = peaks(&negative, 1.).iter().map(|p| p.at).collect();
    if up.is_empty() && down.is_empty() { return y; }
    let n = y.len();
    let free = limit_free(&y, &up, &down);
    let start = match (up.last(), down.last()) {
        (Some(p), d) if d.is_none_or(|d| p > d) => {
            let level = d.map_or(y[0].max(y[n - 1]), |d| y[*d]);
            y[*p..].iter().position(|v| *v <= level).map_or(n - 1, |i| i + p)
        }
        (_, Some(d)) => *d,
        _ => n - 1,
    };
    let forward = limit_rise(&y, 0, &up, &free);
    let flip = |v: &[f64]| v.iter().rev().copied().collect::<Vec<_>>();
    let up_flipped: Vec<usize> = up.iter().map(|p| n - 1 - p).collect();
    let free_flipped: Vec<bool> = free.iter().rev().copied().collect();
    let backward = flip(&limit_rise(&flip(&y), n - 1 - start, &up_flipped, &free_flipped));
    let limited: Vec<f64> = forward.iter().zip(backward).map(|(a, b)| a.min(b).min(MAX_BOOST_DB)).collect();
    savgol(&limited, window_len(1. / 5.))
}

/// What the filters must do: the correction scaled by its strength, plus taste.
pub(crate) fn wanted(error: Option<&Curve>, strength: f64, taste: Taste) -> Curve {
    let hz = grid(STEP);
    let mut db = taste_db(taste, &hz);
    if let Some(error) = error {
        for (sum, v) in db.iter_mut().zip(correction(error)) { *sum += v * strength; }
    }
    Curve { hz, db }
}

const SHARPNESS: f64 = 100.;
fn sharpness_share(gain: f64, q: f64) -> f64 {
    let limit = -0.09503189270199464 + 20.575128011847003 / q;
    1. / (1. + (-(gain / limit - 1.) * SHARPNESS).exp())
}

struct Fit { phi: Vec<f64>, wanted: Vec<f64>, from_10k: usize, used: usize }

impl Fit {
    /// Above 10 kHz only the average counts, as in AutoEq.
    fn flatten(&self, v: &mut [f64]) {
        let tail = &mut v[self.from_10k..];
        let mean = tail.iter().sum::<f64>() / tail.len() as f64;
        tail.fill(mean);
    }
    fn penalty(b: &EqBand, db: &[f64]) -> Vec<f64> {
        if b.filter_type != EqFilterType::Peak { return Vec::new(); }
        let share = sharpness_share(b.gain_db, b.q);
        db.iter().map(|v| v * share).collect()
    }
    fn loss(&self, bands: &[EqBand], responses: &[Vec<f64>]) -> (f64, Vec<f64>) {
        let mut rest: Vec<f64> = self.wanted.clone();
        for db in responses { for (r, v) in rest.iter_mut().zip(db) { *r -= v; } }
        self.flatten(&mut rest);
        let mut sum: f64 = rest[..self.used].iter().map(|v| v * v).sum::<f64>() / self.used as f64;
        for (b, db) in bands.iter().zip(responses) {
            let p = Self::penalty(b, db);
            sum += p.iter().map(|v| v * v).sum::<f64>() / self.phi.len() as f64;
        }
        (sum, rest)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Param { Hz, Q, Gain }

fn shifted(b: &EqBand, param: Param, by: f64) -> EqBand {
    let mut b = b.clone();
    match param {
        Param::Hz => b.frequency_hz = (b.frequency_hz * 10f64.powf(by)).clamp(PEAK_HZ.0, PEAK_HZ.1),
        Param::Q => b.q = (b.q * by.exp()).clamp(PEAK_Q.0, PEAK_Q.1),
        Param::Gain => b.gain_db = (b.gain_db + by).clamp(-GAIN_DB, GAIN_DB),
    }
    b
}

fn start_values(hz: &[f64], phi: &[f64], wanted: &[f64]) -> Vec<EqBand> {
    let mut rest = wanted.to_vec();
    let take = |b: EqBand, rest: &mut Vec<f64>| {
        for (r, v) in rest.iter_mut().zip(filter_db(&b, phi)) { *r -= v; }
        b
    };
    let mut bands = Vec::with_capacity(MAX_FILTERS);
    for (kind, f) in [(EqFilterType::HighShelf, TREBLE_HZ), (EqFilterType::LowShelf, BASS_HZ)] {
        let unit = filter_db(&band(kind, f, SHELF_Q, 1.), phi);
        let gain = rest.iter().zip(&unit).map(|(r, u)| r * u).sum::<f64>() / unit.iter().sum::<f64>();
        bands.push(take(band(kind, f, SHELF_Q, gain.clamp(-GAIN_DB, GAIN_DB)), &mut rest));
    }
    let top = hz.iter().rposition(|f| *f <= PEAK_HZ.1).unwrap_or(hz.len() - 1);
    for _ in 0..MAX_FILTERS - 2 {
        let mut best: Option<(f64, usize, f64, f64)> = None;
        for sign in [1., -1.] {
            let side: Vec<f64> = rest.iter().map(|v| (v * sign).max(0.)).collect();
            for p in peaks(&side, 0.).iter().filter(|p| p.at <= top) {
                let width = half_width(&side, p);
                let size = width * side[p.at];
                if best.is_none_or(|b| size > b.0) { best = Some((size, p.at, width, side[p.at] * sign)); }
            }
        }
        let b = match best {
            Some((_, at, width, gain)) => {
                let bw = width * FIT_STEP.log2();
                let q = (2f64.powf(bw).sqrt() / (2f64.powf(bw) - 1.)).clamp(PEAK_Q.0, PEAK_Q.1);
                band(EqFilterType::Peak, hz[at].clamp(PEAK_HZ.0, PEAK_HZ.1), q, gain.clamp(-GAIN_DB, GAIN_DB))
            }
            None => band(EqFilterType::Peak, hz[top / 2], 2f64.sqrt(), 0.),
        };
        bands.push(take(b, &mut rest));
    }
    bands
}

/// Solves a small symmetric positive system in place; `None` when it is not positive.
fn solve(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for i in 0..n {
        for j in 0..=i {
            let mut sum = a[i][j];
            for k in 0..j { sum -= a[i][k] * a[j][k]; }
            if i == j {
                if !(sum > 0.) { return None; }
                a[i][i] = sum.sqrt();
            } else { a[i][j] = sum / a[j][j]; }
        }
    }
    for i in 0..n { for k in 0..i { b[i] -= a[i][k] * b[k]; } b[i] /= a[i][i]; }
    for i in (0..n).rev() { for k in i + 1..n { b[i] -= a[k][i] * b[k]; } b[i] /= a[i][i]; }
    Some(b)
}

const MAX_ROUNDS: usize = 150;

/// Up to ten filters (two shelves and eight peaks) inside the manual equalizer's limits.
pub(crate) fn fit(wanted: &Curve) -> Vec<EqBand> {
    let hz = grid(FIT_STEP);
    let target = interpolate(wanted, &hz);
    let phi = sin2(&hz);
    let nearest = |f: f64| argmin(&hz.iter().map(|v| (v - f).abs()).collect::<Vec<_>>());
    let mut fit = Fit { wanted: target.clone(), from_10k: nearest(10_000.), used: hz.len() - 1, phi };
    let mut flat = fit.wanted.clone();
    fit.flatten(&mut flat);
    let mut bands = start_values(&hz, &fit.phi, &target);
    fit.wanted = flat;
    let params: Vec<(usize, Param)> = bands.iter().enumerate().flat_map(|(i, b)| {
        let own: &[Param] = if b.filter_type == EqFilterType::Peak { &[Param::Hz, Param::Q, Param::Gain] } else { &[Param::Gain] };
        own.iter().map(move |p| (i, *p))
    }).collect();
    let mut responses: Vec<Vec<f64>> = bands.iter().map(|b| filter_db(b, &fit.phi)).collect();
    let (mut loss, mut rest) = fit.loss(&bands, &responses);
    let mut damping = 1e-3;
    let mut still = 0;
    for _ in 0..MAX_ROUNDS {
        const D: f64 = 1e-5;
        let slopes: Vec<(Vec<f64>, Vec<f64>)> = params.iter().map(|(i, p)| {
            let by = if shifted(&bands[*i], *p, D) == bands[*i] { -D } else { D };
            let moved = shifted(&bands[*i], *p, by);
            let db = filter_db(&moved, &fit.phi);
            let pen = Fit::penalty(&moved, &db).iter().zip(Fit::penalty(&bands[*i], &responses[*i]))
                .map(|(a, b)| (a - b) / by).collect();
            let mut main: Vec<f64> = db.iter().zip(&responses[*i]).map(|(a, b)| (a - b) / by).collect();
            fit.flatten(&mut main);
            (main, pen)
        }).collect();
        let (main_n, pen_n) = (fit.used as f64, fit.phi.len() as f64);
        let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
        let mut normal = vec![vec![0.; params.len()]; params.len()];
        let mut down = vec![0.; params.len()];
        for a in 0..params.len() {
            for b in 0..=a {
                let mut v = dot(&slopes[a].0[..fit.used], &slopes[b].0[..fit.used]) / main_n;
                if params[a].0 == params[b].0 { v += dot(&slopes[a].1, &slopes[b].1) / pen_n; }
                normal[a][b] = v;
                normal[b][a] = v;
            }
            down[a] = dot(&slopes[a].0[..fit.used], &rest[..fit.used]) / main_n;
            let own = params[a].0;
            down[a] -= dot(&slopes[a].1, &Fit::penalty(&bands[own], &responses[own])) / pen_n;
        }
        let mut improved = false;
        for _ in 0..12 {
            let mut system = normal.clone();
            for (i, row) in system.iter_mut().enumerate() { row[i] += damping * (row[i] + 1e-6); }
            if let Some(step) = solve(system, down.clone()) {
                let mut next = bands.clone();
                for ((i, p), by) in params.iter().zip(&step) {
                    let most = if *p == Param::Gain { 3. } else { 0.3 };
                    next[*i] = shifted(&next[*i], *p, by.clamp(-most, most));
                }
                let next_responses: Vec<Vec<f64>> = next.iter().map(|b| filter_db(b, &fit.phi)).collect();
                let (next_loss, next_rest) = fit.loss(&next, &next_responses);
                if next_loss.is_finite() && next_loss < loss {
                    still = if loss - next_loss < loss * 1e-4 { still + 1 } else { 0 };
                    (bands, responses, loss, rest) = (next, next_responses, next_loss, next_rest);
                    damping = (damping * 0.3).max(1e-9);
                    improved = true;
                    break;
                }
            }
            damping = (damping * 4.).min(1e9);
        }
        if !improved || still >= 4 || loss < 1e-8 { break; }
    }
    finish(bands)
}

fn finish(mut bands: Vec<EqBand>) -> Vec<EqBand> {
    let place = |b: &EqBand| match b.filter_type { EqFilterType::LowShelf => 0, EqFilterType::Peak => 1, EqFilterType::HighShelf => 2 };
    bands.sort_by(|a, b| place(a).cmp(&place(b)).then(a.frequency_hz.total_cmp(&b.frequency_hz)));
    for (i, b) in bands.iter_mut().enumerate() {
        b.id = format!("band-{}", i + 1);
        b.frequency_hz = b.frequency_hz.round();
        b.gain_db = (b.gain_db * 100.).round() / 100.;
        b.q = (b.q * 1000.).round() / 1000.;
        b.enabled = b.gain_db.abs() >= 0.05;
        if !b.enabled { b.gain_db = 0.; }
    }
    bands
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rms(a: &[f64], b: &[f64]) -> f64 {
        (a.iter().zip(b).map(|(x, y)| (x - y).powi(2)).sum::<f64>() / a.len() as f64).sqrt()
    }
    /// Invented headphone; no published measurement is stored in the repository.
    pub(crate) fn synthetic(shape: &[(f64, f64, f64)]) -> Curve {
        let hz = grid(1.02);
        let db = hz.iter().map(|f| shape.iter().map(|(c, w, a)| a * (-((f / c).log2() / w).powi(2)).exp()).sum()).collect();
        Curve { hz, db }
    }
    fn flat() -> Curve { synthetic(&[]) }

    #[test]
    fn grid_matches_the_autoeq_sampling() {
        assert_eq!(grid(STEP).len(), 695);
        assert_eq!(window_len(TREBLE_WINDOW), 139);
        assert_eq!(window_len(WINDOW), 7);
    }

    #[test]
    fn smoothing_keeps_a_parabola_including_both_ends() {
        let y: Vec<f64> = (0..200).map(|i| { let x = i as f64 / 50.; 2. - x + 0.5 * x * x }).collect();
        assert!(savgol(&y, 21).iter().zip(&y).all(|(a, b)| (a - b).abs() < 1e-9));
    }

    #[test]
    fn a_headphone_that_already_follows_the_target_needs_no_filter() {
        let e = error_db(&flat(), &flat(), 0.);
        let bands = fit(&wanted(Some(&e), 1., Taste::default()));
        assert_eq!(bands.len(), MAX_FILTERS);
        assert!(bands.iter().all(|b| !b.enabled));
    }

    #[test]
    fn the_fit_brings_a_synthetic_headphone_close_to_its_target() {
        let m = synthetic(&[(35., 1., -5.), (180., 0.8, 3.), (1500., 0.5, -3.), (3200., 0.4, 4.)]);
        let e = error_db(&m, &flat(), 0.);
        let w = wanted(Some(&e), 1., Taste::default());
        let got = response(&fit(&w), &w.hz);
        let below = w.hz.iter().filter(|f| **f < 10_000.).count();
        assert!(rms(&got[..below], &w.db[..below]) < 0.35, "{}", rms(&got[..below], &w.db[..below]));
        assert!(rms(&e.db[..below], &vec![0.; below]) > 1.5);
    }

    #[test]
    fn strength_scales_only_the_correction() {
        let e = error_db(&synthetic(&[(200., 1., 6.)]), &flat(), 0.);
        let taste = Taste { bass_db: 4., treble_db: -2., tilt_db: 0.1 };
        let none = wanted(Some(&e), 0., taste);
        assert_eq!(none.db, wanted(None, 1., taste).db);
        let (half, full) = (wanted(Some(&e), 0.5, taste), wanted(Some(&e), 1., taste));
        for i in 0..none.db.len() {
            assert!((half.db[i] - (none.db[i] + full.db[i]) / 2.).abs() < 1e-9);
        }
    }

    #[test]
    fn taste_alone_becomes_the_same_shelves() {
        let bands = fit(&wanted(None, 0., Taste { bass_db: 5., treble_db: -3., tilt_db: 0. }));
        let got = response(&bands, &grid(STEP));
        assert!(rms(&got, &taste_db(Taste { bass_db: 5., treble_db: -3., tilt_db: 0. }, &grid(STEP))) < 0.12);
    }

    #[test]
    fn narrow_treble_detail_is_averaged_and_boost_is_limited() {
        let e = error_db(&synthetic(&[(9000., 0.08, -14.), (60., 0.7, -16.)]), &flat(), 0.);
        let c = correction(&e);
        let at = |f: f64| c[argmin(&e.hz.iter().map(|v| (v - f).abs()).collect::<Vec<_>>())];
        assert!(at(9000.) < 3., "{}", at(9000.));
        assert!(c.iter().all(|v| *v <= MAX_BOOST_DB + 0.5));
    }

    #[test]
    fn every_filter_stays_inside_the_manual_equalizer_limits() {
        let extremes = [
            synthetic(&[(30., 0.5, 20.), (4000., 0.3, -25.), (9000., 0.2, 25.)]),
            synthetic(&[(100., 3., -30.), (700., 0.1, 15.), (15_000., 0.5, -30.)]),
        ];
        for m in extremes {
            for taste in [Taste { bass_db: 8., treble_db: 6., tilt_db: 1. }, Taste { bass_db: -6., treble_db: -6., tilt_db: -1. }] {
                let bands = fit(&wanted(Some(&error_db(&m, &flat(), 0.)), 1., taste));
                let preset = crate::equalizer::EqPreset { id: "hp-test".into(), name: "Test".into(), preamp_db: 0., bands };
                crate::equalizer::validate_v1(&preset).unwrap();
                crate::shared_dsp::safety::assess(&preset, RATE).unwrap();
            }
        }
    }

    /// Development check against the original program. See scripts/dev/autoeq_reference.py.
    #[test]
    #[ignore = "needs SONANTE_AUTOEQ_REFERENCE, produced by the original AutoEq"]
    fn development_comparison_with_the_original_autoeq() {
        let dir = std::path::PathBuf::from(std::env::var("SONANTE_AUTOEQ_REFERENCE").unwrap());
        let read = |name: &str| -> serde_json::Value { serde_json::from_slice(&std::fs::read(dir.join(name)).unwrap()).unwrap() };
        let list = |v: &serde_json::Value| v.as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect::<Vec<_>>();
        let (reference, targets) = (read("ref.json"), read("targets.json"));
        let hz = grid(STEP);
        let below = hz.iter().filter(|f| **f < 10_000.).count();
        let (mut worst_curve, mut ours, mut theirs, mut apart, mut slow) = (0f64, vec![], vec![], vec![], vec![]);
        for row in reference["rows"].as_array().unwrap() {
            let text = std::fs::read_to_string(dir.join(format!("{}.csv", row["i"]))).unwrap();
            let pairs: Vec<(f64, f64)> = text.lines().skip(1).filter_map(|l| l.split_once(',')).map(|(a, b)| (a.parse().unwrap(), b.parse().unwrap())).collect();
            let m = Curve { hz: pairs.iter().map(|p| p.0).collect(), db: pairs.iter().map(|p| p.1).collect() };
            let t = targets.as_array().unwrap().iter().find(|t| t["label"] == row["target"]).unwrap();
            let target = Curve { hz: list(&t["fr"]["frequency"]), db: list(&t["fr"]["raw"]) };
            let taste = list(&row["taste"]);
            let taste = Taste { bass_db: taste[0], treble_db: taste[1], tilt_db: taste[2] };
            let e = error_db(&m, &target, t["bassBoost"]["gain"].as_f64().unwrap());
            let started = std::time::Instant::now();
            let w = wanted(Some(&e), 1., taste);
            let bands = fit(&w);
            slow.push(started.elapsed().as_secs_f64() * 1000.);
            let got = response(&bands, &hz);
            let (eq, peq) = (list(&row["equalization"]), list(&row["peq"]));
            let neutral = taste == Taste::default();
            if neutral { worst_curve = eq.iter().zip(&w.db).fold(worst_curve, |m, (a, b)| m.max((a - b).abs())); }
            let mean = |v: &[f64]| v[..below].iter().sum::<f64>() / below as f64;
            let shift = mean(&got) - mean(&peq);
            let level: Vec<f64> = got.iter().map(|v| v - shift).collect();
            ours.push(rms(&got[..below], &w.db[..below]));
            theirs.push(rms(&peq[..below], &eq[..below]));
            apart.push((rms(&level[..below], &peq[..below]), neutral, row["path"].as_str().unwrap().to_owned()));
        }
        let stats = |v: &[f64]| (v.iter().sum::<f64>() / v.len() as f64, v.iter().fold(0f64, |a, b| a.max(*b)));
        println!("curve, taste zero, worst point: {worst_curve:.6} dB");
        println!("fit rms to wanted 20-10k, ours mean/max: {:?}  original: {:?}", stats(&ours), stats(&theirs));
        for neutral in [true, false] {
            let mut v: Vec<_> = apart.iter().filter(|a| a.1 == neutral).collect();
            v.sort_by(|a, b| b.0.total_cmp(&a.0));
            println!("sound apart rms 20-10k, neutral={neutral}: {:?} worst {:?}", stats(&v.iter().map(|a| a.0).collect::<Vec<_>>()), v.iter().take(3).collect::<Vec<_>>());
        }
        println!("time ms mean/max: {:?}", stats(&slow));
        assert!(worst_curve < 0.01);
    }
}
