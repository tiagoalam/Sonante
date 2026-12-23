//! Same loudness for the two sides of a comparison. The louder one comes down; nothing goes up.
//!
//! Loudness is the BS.1770 power (K-weighting) of an average music spectrum through each
//! side's filters and through the headphone itself. It cannot know the song that is playing:
//! docs/PLANNING-MEUS-FONES-0.9.0.md has the measured error.
use super::calc;
use crate::equalizer::EqPreset;
use crate::shared_dsp::safety;
use std::f64::consts::PI;

const STEP: f64 = 1.02;
/// Distance to full scale for the loudest dense test signal.
const DENSE_MARGIN_DB: f64 = 1.;

/// Power of a biquad in dB at one frequency.
fn biquad_db([b0, b1, b2, a1, a2]: [f64; 5], hz: f64) -> f64 {
    let w = 2. * PI * hz / f64::from(calc::RATE);
    let (c, s, c2, s2) = (w.cos(), w.sin(), (2. * w).cos(), (2. * w).sin());
    10. * (((b0 + b1 * c + b2 * c2).powi(2) + (b1 * s + b2 * s2).powi(2)) / ((1. + a1 * c + a2 * c2).powi(2) + (a1 * s + a2 * s2).powi(2))).log10()
}
/// The two stages of ITU-R BS.1770 at 48 kHz.
const K_SHELF: [f64; 5] = [1.53512485958697, -2.69169618940638, 1.19839281085285, -1.69065929318241, 0.73248077421585];
const K_HIGHPASS: [f64; 5] = [1., -2., 1., -1.99004745483398, 0.99007225036621];

/// Average music, dB per equal fraction of an octave: weak under 50 Hz, falling 2 dB per
/// octave up to 4 kHz and 6 dB per octave above.
fn music_db(hz: f64) -> f64 {
    let octaves = (hz / 100.).log2();
    let mut db = -2. * octaves.max(-1.);
    if hz < 50. { db -= 12. * (50. / hz).log2(); }
    if hz > 4_000. { db -= 4. * (hz / 4_000.).log2(); }
    db
}

/// Loudness of the music through these filters, without their level, against no filter at all.
fn loudness_db(preset: &EqPreset, headphone: Option<&calc::Curve>, music: impl Fn(f64) -> f64) -> f64 {
    let hz = calc::grid(STEP);
    let filters = calc::response(&preset.bands, &hz);
    let ear = headphone.map(|curve| calc::interpolate(curve, &hz));
    let (mut plain, mut heard) = (0., 0.);
    for (i, f) in hz.iter().enumerate() {
        let base = music(*f) + biquad_db(K_SHELF, *f) + biquad_db(K_HIGHPASS, *f) + ear.as_ref().map_or(0., |e| e[i]);
        plain += 10f64.powf(base / 10.);
        heard += 10f64.powf((base + filters[i]) / 10.);
    }
    10. * (heard / plain).log10()
}

/// Loud, clipped music-like noise at full scale: two spectra, one second each.
fn dense_signals() -> [Vec<f64>; 2] {
    let mut state = 0x2545_F491_4F6C_DD1Du64;
    let mut noise = || { state ^= state << 13; state ^= state >> 7; state ^= state << 17; state as f64 / u64::MAX as f64 - 0.5 };
    [(0.02, 5.), (0.2, 5.)].map(|(keep, drive): (f64, f64)| {
        let mut rows = [0f64; 12];
        let mut low = 0.;
        let raw: Vec<f64> = (0..calc::RATE as usize).map(|i| {
            rows[(i.trailing_zeros() as usize).min(11)] = noise();
            let pink = rows.iter().sum::<f64>();
            low += keep * (pink - low);
            pink * 0.3 + low * 1.4
        }).collect();
        let rms = (raw.iter().map(|v| v * v).sum::<f64>() / raw.len() as f64).sqrt();
        raw.iter().map(|v| (v / rms * drive / 4.).clamp(-1., 1.)).collect()
    })
}

/// Highest peak, in dB, of the dense signals after the filters.
fn dense_peak_db(preset: &EqPreset) -> f64 {
    let filters: Vec<_> = preset.bands.iter().filter(|b| b.enabled && b.gain_db != 0.).map(|b| safety::coefficients(b, calc::RATE)).collect();
    let mut peak = 0f64;
    for signal in dense_signals() {
        let mut memory = vec![[0f64; 2]; filters.len()];
        for x in signal {
            let mut v = x;
            for ([b0, b1, b2, a1, a2], m) in filters.iter().zip(&mut memory) {
                let y = b0 * v + m[0];
                m[0] = b1 * v - a1 * y + m[1];
                m[1] = b2 * v - a2 * y;
                v = y;
            }
            peak = peak.max(v.abs());
        }
    }
    20. * peak.max(1e-9).log10()
}

/// The loudest level a side may hold for a whole comparison.
fn ceiling_db(preset: &EqPreset) -> Result<f64, String> {
    let own = safety::assess(preset, calc::RATE).map_err(|_| "HEADPHONES_FILTERS_INVALID")?.effective_preamp_db;
    if preset.bands.iter().all(|b| !b.enabled || b.gain_db == 0.) { return Ok(own); }
    Ok(own.min(safety::headphone_floor(preset)).min(-dense_peak_db(preset) - DENSE_MARGIN_DB))
}

/// The bass of the song that is playing, as a correction to the average music. Each
/// observation is what some filters did to the power of the song. Only filters that change
/// the bass say something about it; without that the average stays.
fn bass_of_song(heard: &[(EqPreset, f64)]) -> f64 {
    if heard.is_empty() { return 0.; }
    let hz = calc::grid(STEP);
    let seen: Vec<(Vec<f64>, f64)> = heard.iter().map(|(through, db)| (calc::response(&through.bands, &hz).iter().map(|v| 10f64.powf(v / 10.)).collect(), *db)).collect();
    let mut best = (f64::INFINITY, 0.);
    for step in -40..=30 {
        let bass = f64::from(step) / 2.;
        let power: Vec<f64> = hz.iter().map(|f| 10f64.powf((music_db(*f) + bass_bump(*f, bass)) / 10.)).collect();
        let plain: f64 = power.iter().sum();
        let cost = (bass / 8.).powi(2) + seen.iter().map(|(gain, db)| {
            let out: f64 = power.iter().zip(gain).map(|(p, g)| p * g).sum();
            ((10. * (out / plain).log10() - db) / 0.5).powi(2)
        }).sum::<f64>();
        if cost < best.0 { best = (cost, bass); }
    }
    best.1
}
fn bass_bump(hz: f64, db: f64) -> f64 { db / (1. + (hz / 90.).powi(2)) }

/// Both sides with the level they hold during the comparison: the same loudness, and both
/// under what dense music at full scale allows.
pub(crate) fn matched(sides: [&EqPreset; 2], headphone: Option<&calc::Curve>, heard: &[(EqPreset, f64)]) -> Result<[EqPreset; 2], String> {
    let bass = bass_of_song(heard);
    let song = |hz: f64| music_db(hz) + bass_bump(hz, bass);
    let loud = sides.map(|p| loudness_db(p, headphone, song));
    let shared = (ceiling_db(sides[0])? + loud[0]).min(ceiling_db(sides[1])? + loud[1]);
    let mut out = sides.map(EqPreset::clone);
    for (side, loud) in out.iter_mut().zip(loud) {
        side.preamp_db = shared - loud;
        if side.preamp_db < crate::equalizer::MIN_PREAMP_DB { return Err("HEADPHONES_TRIAL_LEVEL".into()); }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::equalizer::EqFilterType;

    fn preset(bands: &[(EqFilterType, f64, f64)]) -> EqPreset {
        let mut p = crate::equalizer::flat_preset();
        p.id = "hp-test".into();
        for (b, (kind, hz, gain)) in p.bands.iter_mut().zip(bands) { (b.enabled, b.filter_type, b.frequency_hz, b.gain_db, b.q) = (true, *kind, *hz, *gain, 0.7); }
        p
    }

    #[test]
    fn the_louder_side_comes_down_to_the_other_and_nothing_goes_up() {
        let (boosted, flat) = (preset(&[(EqFilterType::LowShelf, 105., 6.), (EqFilterType::Peak, 3000., 5.)]), preset(&[]));
        let [a, b] = matched([&boosted, &flat], None, &[]).unwrap();
        for (side, raw) in [(&a, &boosted), (&b, &flat)] {
            assert!(side.preamp_db <= safety::assess(raw, calc::RATE).unwrap().effective_preamp_db);
            assert!(side.preamp_db + dense_peak_db(raw) <= 0.);
            assert_eq!(safety::assess(side, calc::RATE).unwrap().effective_preamp_db, side.preamp_db);
        }
        assert!(b.preamp_db < 0.);
        let total = |side: &EqPreset| side.preamp_db + loudness_db(side, None, music_db);
        assert!((total(&a) - total(&b)).abs() < 1e-9);
        // The order of the sides changes nothing, and equal sides get equal levels.
        let [d, c] = matched([&flat, &boosted], None, &[]).unwrap();
        assert_eq!((a.preamp_db, b.preamp_db), (c.preamp_db, d.preamp_db));
        let [e, f] = matched([&boosted, &boosted], None, &[]).unwrap();
        assert_eq!(e, f);
    }

    #[test]
    fn k_weighting_matches_the_standard() {
        // BS.1770: a 997 Hz tone needs -0.691 dB of offset, so its weight is +0.691 dB.
        assert!((biquad_db(K_SHELF, 997.) + biquad_db(K_HIGHPASS, 997.) - 0.691).abs() < 0.01);
    }

    #[test]
    fn the_bass_of_the_song_is_learned_only_from_filters_that_change_it() {
        let shelf = preset(&[(EqFilterType::LowShelf, 105., 6.)]);
        let change = |p: &EqPreset, bass: f64| {
            let hz = calc::grid(STEP);
            let gain = calc::response(&p.bands, &hz);
            let power = |on: f64| hz.iter().zip(&gain).map(|(f, g)| 10f64.powf((music_db(*f) + bass_bump(*f, bass) + g * on) / 10.)).sum::<f64>();
            10. * (power(1.) / power(0.)).log10()
        };
        for bass in [-12., 0., 8.] {
            let found = bass_of_song(&[(shelf.clone(), change(&shelf, bass))]);
            assert!((found - bass).abs() <= 3., "{bass}: {found}");
        }
        assert_eq!(bass_of_song(&[(preset(&[]), 0.)]), 0.);
        assert_eq!(bass_of_song(&[]), 0.);
    }

    use crate::headphones::{data::{self, Library}, store::{self, Settings, TasteSetting}};

    /// Prints how far the model is from each kind of music, and the level a comparison costs.
    #[tokio::test]
    #[ignore = "uses the network"]
    async fn development_loudness_error() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::in_dir(dir.path().join("cache")).unwrap();
        let bump = |f: f64, c: f64, w: f64, a: f64| a * (-((f / c).log2() / w).powi(2)).exp();
        let kinds: [(&str, Box<dyn Fn(f64) -> f64>); 6] = [
            ("pink", Box::new(|_| 0.)),
            ("electronic", Box::new(move |f| music_db(f) + bump(f, 55., 0.7, 8.) + bump(f, 9000., 1., 3.))),
            ("rock", Box::new(move |f| music_db(f) + bump(f, 2500., 1.3, 4.) - bump(f, 40., 0.8, 3.))),
            ("voice+guitar", Box::new(move |f| music_db(f) - bump(f, 40., 1.2, 15.) + bump(f, 400., 1.5, 4.))),
            ("orchestra", Box::new(move |f| music_db(f) + bump(f, 350., 1.5, 5.) - bump(f, 10000., 1.2, 8.))),
            ("piano", Box::new(move |f| music_db(f) - bump(f, 45., 1., 8.) + bump(f, 500., 1., 6.) - bump(f, 6000., 1.5, 10.))),
        ];
        let mut all: Vec<Vec<f64>> = vec![vec![]; kinds.len()];
        let mut better: Vec<[Vec<f64>; 2]> = vec![[vec![], vec![]]; kinds.len()];
        let mut plain = vec![];
        println!("headphone|pair|P|dense|bound|ceiling|worst error|kind");
        for key in ["over-ear/sennheiser hd 650", "over-ear/sennheiser hd 800 s", "over-ear/hifiman edition xs", "over-ear/akg k371",
            "over-ear/audio-technica ath-m50x", "over-ear/sony wh-1000xm4", "over-ear/focal clear", "in-ear/moondrop blessing 2", "in-ear/etymotic er4sr"] {
            let Some(m) = data::measurements(key).first().copied() else { continue };
            library.fetch(&m.id).await.unwrap();
            let make = |bass_db, treble_db, tilt_db| store::preset_for(&Settings { measurement: Some(m.id.clone()), target: Some(m.targets[0].into()),
                taste: TasteSetting { bass_db, treble_db, tilt_db }, strength: 100. }, &library, "hp-x", "X").unwrap();
            let ear = store::error(&library, &m.id, m.targets[0]).unwrap();
            let flat = { let mut p = make(0., 0., 0.); for b in &mut p.bands { b.enabled = false; } p };
            let sides = [("eq/none", make(0., 0., 0.), flat.clone()), ("warm/none", make(2., -2., -0.3), flat), ("body/ref", make(5., 0., 0.), make(0., 0., 0.)),
                ("warm/ref", make(2., -2., -0.3), make(0., 0., 0.)), ("bass+3/-3", make(3., 0., 0.), make(-3., 0., 0.)), ("treble+3/-3", make(0., 3., 0.), make(0., -3., 0.))];
            for (pair, a, b) in &sides {
                let model = loudness_db(a, Some(&ear), music_db) - loudness_db(b, Some(&ear), music_db);
                let mut worst = (0f64, "");
                for (k, (name, music)) in kinds.iter().enumerate() {
                    let hz = calc::grid(STEP);
                    for (w, through) in [a, b].into_iter().enumerate() {
                        let gain = calc::response(&through.bands, &hz);
                        let p = |on: f64| hz.iter().zip(&gain).map(|(f, g)| 10f64.powf((music(*f) + g * on) / 10.)).sum::<f64>();
                        let bass = bass_of_song(&[(through.clone(), 10. * (p(1.) / p(0.)).log10())]);
                        let song = |f: f64| music_db(f) + bass_bump(f, bass);
                        let fitted = loudness_db(a, Some(&ear), song) - loudness_db(b, Some(&ear), song);
                        better[k][w].push(loudness_db(a, Some(&ear), music) - loudness_db(b, Some(&ear), music) - fitted);
                    }
                    let error = loudness_db(a, Some(&ear), music) - loudness_db(b, Some(&ear), music) - model;
                    all[k].push(error);
                    if error.abs() > worst.0.abs() { worst = (error, name); }
                }
                plain.push(loudness_db(a, None, music_db) - loudness_db(b, None, music_db) - model);
                let manual = safety::assess(&EqPreset { id: "user_x".into(), ..a.clone() }, calc::RATE).unwrap();
                println!("{}|{pair}|{:.2}|{:.2}|{:.2}|{:.2}|{:+.2}|{}", m.name, safety::response_peak_db(a, calc::RATE), dense_peak_db(a), -manual.effective_preamp_db - 1., ceiling_db(a).unwrap(), worst.0, worst.1);
            }
        }
        let sum = |v: &[f64]| (v.iter().map(|e| e * e).sum::<f64>() / v.len() as f64).sqrt();
        for ((name, _), e) in kinds.iter().zip(&all) { println!("{name}: rms {:.2} worst {:.2}", sum(e), e.iter().fold(0f64, |m, v| m.max(v.abs()))); }
        for ((name, _), e) in kinds.iter().zip(&better) { for (w, e) in ["A", "B"].iter().zip(e) { println!("{name} fitted through {w}: rms {:.2} worst {:.2}", sum(e), e.iter().fold(0f64, |m, v| m.max(v.abs()))); } }
        println!("without the headphone response: rms {:.2} worst {:.2}", sum(&plain), plain.iter().fold(0f64, |m, v| m.max(v.abs())));
    }
}
