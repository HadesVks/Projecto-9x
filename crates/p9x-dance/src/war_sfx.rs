//! Procedural 44.1kHz Stereo Military & War Sound Effects Synthesizer + Real-Time PCM Mixer.
//! Faithful Rust port of `dance_party/war_sfx.py` using `hound`.

use hound::{SampleFormat, WavReader, WavSpec, WavWriter};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use std::collections::HashMap;
use std::f32::consts::PI;
use std::path::{Path, PathBuf};

pub const SR: u32 = 44_100;
const SR_F: f32 = 44_100.0;

pub const SFX_NAMES: &[&str] = &[
    "cannon",
    "laser",
    "missile",
    "explosion",
    "nuke_siren",
    "nuke_boom",
    "clash",
    "titan",
    "victory",
    "ring_out",
    "nova_blast",
    "shield_up",
    "like_boost",
    "member_join",
    "heli_deploy",
    "bey_launch",
    "x_dash",
    "burst_finish",
    "countdown_tick",
    "combo_chime",
    "alarm_comeback",
];

fn lowpass(sig: &[f32], alpha: f32) -> Vec<f32> {
    let win = ((1.0 / alpha.max(0.02)).round() as usize).max(2);
    if win <= 1 || sig.len() < win {
        return sig.to_vec();
    }
    let mut out = vec![0.0f32; sig.len()];
    let half = win / 2;
    let inv = 1.0 / (win as f32);
    // Prefix-sum O(N) sliding window
    let mut prefix = Vec::with_capacity(sig.len() + 1);
    prefix.push(0.0f32);
    let mut acc = 0.0f32;
    for &v in sig {
        acc += v;
        prefix.push(acc);
    }
    for (i, slot) in out.iter_mut().enumerate() {
        let start = i.saturating_sub(half);
        let end = (start + win).min(sig.len());
        *slot = (prefix[end] - prefix[start]) * inv;
    }
    out
}

fn time_grid(dur: f32) -> Vec<f32> {
    let n = (SR_F * dur) as usize;
    (0..n).map(|i| i as f32 / SR_F).collect()
}

fn uniform_noise(len: usize, seed: u64) -> Vec<f32> {
    let mut rng = StdRng::seed_from_u64(seed);
    (0..len).map(|_| rng.gen_range(-1.0f32..1.0f32)).collect()
}

pub fn synth_cannon() -> Vec<f32> {
    let t = time_grid(0.28);
    let noise = lowpass(&uniform_noise(t.len(), 101), 0.16);
    let mut phase = 0.0f32;
    t.iter()
        .zip(noise.iter())
        .map(|(&ti, &ni)| {
            let freq = 48.0 + 145.0 * (-ti * 36.0).exp();
            phase += 2.0 * PI * freq / SR_F;
            let thump = phase.sin() * (-ti * 16.0).exp() * 0.72;
            let crack = ni * (-ti * 28.0).exp() * 0.55;
            ((thump + crack) * 1.45).tanh() * 0.72
        })
        .collect()
}

pub fn synth_laser() -> Vec<f32> {
    let t = time_grid(0.20);
    let mut phase = 0.0f32;
    t.iter()
        .map(|&ti| {
            let freq = 1480.0 * (-ti * 14.5).exp() + 190.0;
            phase += 2.0 * PI * freq / SR_F;
            let tone = (phase.sin() + 0.35 * (phase * 2.0).sin()) * (-ti * 14.0).exp();
            (tone * 1.3).tanh() * 0.48
        })
        .collect()
}

pub fn synth_missile() -> Vec<f32> {
    let t = time_grid(0.42);
    let noise = lowpass(&uniform_noise(t.len(), 202), 0.25);
    t.iter()
        .zip(noise.iter())
        .map(|(&ti, &ni)| {
            let env = ((ti / 0.08).min(1.0) * (PI * 0.5)).sin() * (-ti * 4.8).exp();
            let whoosh = ni * env * 0.62;
            let whine = (2.0 * PI * (420.0 + 360.0 * ti) * ti).sin() * env * 0.18;
            ((whoosh + whine) * 1.25).tanh() * 0.58
        })
        .collect()
}

pub fn synth_explosion() -> Vec<f32> {
    let t = time_grid(0.62);
    let raw = uniform_noise(t.len(), 303);
    let rumble_n = lowpass(&raw, 0.07);
    let debris_n = lowpass(&raw, 0.35);
    let mut sub_p = 0.0f32;
    t.iter()
        .enumerate()
        .map(|(i, &ti)| {
            let sub_f = 34.0 + 82.0 * (-ti * 14.0).exp();
            sub_p += 2.0 * PI * sub_f / SR_F;
            let sub = sub_p.sin() * (-ti * 6.5).exp() * 0.78;
            let rumble = rumble_n[i] * (-ti * 5.2).exp() * 0.85;
            let debris = debris_n[i] * (-ti * 16.0).exp() * 0.35;
            ((sub + rumble + debris) * 1.35).tanh() * 0.82
        })
        .collect()
}

pub fn synth_nuke_siren() -> Vec<f32> {
    let dur = 0.92;
    let t = time_grid(dur);
    let mut phase = 0.0f32;
    t.iter()
        .map(|&ti| {
            let freq = 620.0 + 260.0 * (2.0 * PI * 2.2 * ti).sin();
            phase += 2.0 * PI * freq / SR_F;
            let raw = phase.sin() + 0.35 * (phase * 3.0).sin() * 0.3;
            let fade = (ti / 0.06).min(1.0) * ((dur - ti) / 0.12).clamp(0.0, 1.0);
            (raw * 1.2).tanh() * fade * 0.56
        })
        .collect()
}

pub fn synth_nuke_boom() -> Vec<f32> {
    let t = time_grid(1.45);
    let raw = uniform_noise(t.len(), 404);
    let blast_n = lowpass(&raw, 0.05);
    let shock_n = lowpass(&raw, 0.28);
    let mut sub_p = 0.0f32;
    t.iter()
        .enumerate()
        .map(|(i, &ti)| {
            let sub_f = 26.0 + 68.0 * (-ti * 6.5).exp();
            sub_p += 2.0 * PI * sub_f / SR_F;
            let sub = sub_p.sin() * (-ti * 2.6).exp() * 0.92;
            let blast = blast_n[i] * (-ti * 2.2).exp() * 1.05;
            let shock = shock_n[i] * (-ti * 12.0).exp() * 0.50;
            ((sub + blast + shock) * 1.45).tanh() * 0.92
        })
        .collect()
}

pub fn synth_clash() -> Vec<f32> {
    let t = time_grid(0.24);
    let spark_n = uniform_noise(t.len(), 505);
    t.iter()
        .zip(spark_n.iter())
        .map(|(&ti, &ni)| {
            let clang = ((2.0 * PI * 1120.0 * ti).sin() * 0.45
                + (2.0 * PI * 1890.0 * ti).sin() * 0.38
                + (2.0 * PI * 2940.0 * ti).sin() * 0.25
                + (2.0 * PI * 4310.0 * ti).sin() * 0.16)
                * (-ti * 18.0).exp();
            let spark = ni * (-ti * 48.0).exp() * 0.35;
            ((clang + spark) * 1.3).tanh() * 0.56
        })
        .collect()
}

pub fn synth_titan() -> Vec<f32> {
    let t = time_grid(0.72);
    t.iter()
        .map(|&ti| {
            let stomp = (2.0 * PI * (42.0 + 80.0 * (-ti * 22.0).exp()) * ti).sin()
                * (-ti * 10.0).exp()
                * 0.72;
            let chord = ((2.0 * PI * 146.83 * ti).sin()
                + 0.75 * (2.0 * PI * 220.0 * ti).sin()
                + 0.55 * (2.0 * PI * 293.66 * ti).sin())
                * (ti / 0.08).min(1.0)
                * (-ti * 3.2).exp()
                * 0.32;
            ((stomp + chord) * 1.25).tanh() * 0.78
        })
        .collect()
}

pub fn synth_victory() -> Vec<f32> {
    let t = time_grid(1.15);
    let mut out = vec![0.0f32; t.len()];
    let notes = [
        (0.00f32, 0.18f32, 523.25f32),
        (0.16, 0.18, 659.25),
        (0.32, 0.18, 783.99),
        (0.48, 0.65, 1046.50),
    ];
    for (i, &ti) in t.iter().enumerate() {
        let mut s = 0.0f32;
        for &(t0, nd, f0) in &notes {
            if ti >= t0 && ti < t0 + nd {
                let lt = ti - t0;
                let decay = if nd > 0.3 { 2.6 } else { 6.0 };
                let env = (lt / 0.02).min(1.0) * (-lt * decay).exp();
                let sig = ((2.0 * PI * f0 * lt).sin()
                    + 0.45 * (2.0 * PI * f0 * 2.0 * lt).sin()
                    + 0.25 * (2.0 * PI * f0 * 0.5 * lt).sin())
                    * env;
                s += sig * 0.42;
            }
        }
        out[i] = (s * 1.2).tanh() * 0.76;
    }
    out
}

pub fn synth_ring_out() -> Vec<f32> {
    let mut out = synth_clash();
    let exp = synth_explosion();
    let cut = ((SR_F * 0.45) as usize).min(exp.len());
    out.extend_from_slice(&exp[..cut]);
    for s in &mut out {
        *s *= 0.85;
    }
    out
}

pub fn synth_nova_blast() -> Vec<f32> {
    let exp = synth_explosion();
    let las = synth_laser();
    exp.iter()
        .enumerate()
        .map(|(i, &e)| {
            let l = las.get(i).copied().unwrap_or(0.0);
            ((e * 0.8 + l) * 1.2).tanh() * 0.85
        })
        .collect()
}

pub fn synth_shield_up() -> Vec<f32> {
    let t = time_grid(0.55);
    let mut ph = 0.0f32;
    t.iter()
        .map(|&ti| {
            let f = 380.0 + 520.0 * (1.0 - (-ti * 6.0).exp());
            ph += 2.0 * PI * f / SR_F;
            let env = (ti / 0.04).min(1.0) * (-ti * 4.8).exp();
            ((ph.sin() + 0.4 * (ph * 1.5).sin()) * env).tanh() * 0.65
        })
        .collect()
}

pub fn synth_like_boost() -> Vec<f32> {
    let t = time_grid(0.32);
    t.iter()
        .map(|&ti| {
            let mut s = 0.0f32;
            for &(t0, f0) in &[(0.0f32, 523.25f32), (0.06, 783.99), (0.12, 1046.5)] {
                if ti >= t0 {
                    let lt = ti - t0;
                    s += (2.0 * PI * f0 * lt).sin() * (-lt * 14.0).exp() * 0.42;
                }
            }
            (s * 1.15).tanh() * 0.72
        })
        .collect()
}

pub fn synth_member_join() -> Vec<f32> {
    let t = time_grid(0.42);
    t.iter()
        .map(|&ti| {
            let mut s = 0.0f32;
            for &(t0, f0) in &[(0.0f32, 659.25f32), (0.09, 987.77)] {
                if ti >= t0 {
                    let lt = ti - t0;
                    s += (2.0 * PI * f0 * lt).sin() * (-lt * 10.0).exp() * 0.38;
                }
            }
            s * 0.72
        })
        .collect()
}

pub fn synth_heli_deploy() -> Vec<f32> {
    let dur = 0.85;
    let t = time_grid(dur);
    let noise = lowpass(&uniform_noise(t.len(), 707), 0.14);
    t.iter()
        .zip(noise.iter())
        .map(|(&ti, &ni)| {
            let rotor = 0.55 + 0.45 * (2.0 * PI * 15.0 * ti).sin();
            let env = (ti / 0.12).min(1.0) * ((dur - ti) / 0.18).clamp(0.0, 1.0);
            (ni * rotor * env * 1.4).tanh() * 0.70
        })
        .collect()
}

pub fn synth_bey_launch() -> Vec<f32> {
    let t = time_grid(0.58);
    let air_n = lowpass(&uniform_noise(t.len(), 808), 0.34);
    t.iter()
        .zip(air_n.iter())
        .map(|(&ti, &ni)| {
            let zip_phase = 2.0 * PI * (38.0 * ti + 110.0 * ti * ti);
            let teeth = zip_phase.sin() * (0.5 + 0.5 * (zip_phase * 3.0).sin());
            let whine_phase = 2.0 * PI * (440.0 * ti + 1120.0 * ti.powf(1.6));
            let whine = whine_phase.sin() * 0.42 + (whine_phase * 2.01).sin() * 0.22;
            let air = ni * (-ti * 5.5).exp() * 0.35;
            let env = (ti / 0.025).min(1.0) * (-(ti - 0.14).max(0.0) * 4.2).exp();
            let ring = (2.0 * PI * 2480.0 * ti).sin() * (-ti * 9.0).exp() * 0.24;
            ((teeth * 0.52 + whine + air + ring) * env * 1.35).tanh() * 0.80
        })
        .collect()
}

pub fn synth_x_dash() -> Vec<f32> {
    let dur = 0.52;
    let t = time_grid(dur);
    let whoosh_n = lowpass(&uniform_noise(t.len(), 809), 0.28);
    t.iter()
        .zip(whoosh_n.iter())
        .map(|(&ti, &ni)| {
            let rail_f = 620.0 + 980.0 * (ti / dur);
            let gear = (2.0 * PI * rail_f * ti).sin() * (0.6 + 0.4 * (2.0 * PI * 64.0 * ti).sin());
            let whoosh = ni * (PI * (ti / dur)).sin();
            let env = (ti / 0.02).min(1.0) * (-(ti - 0.16).max(0.0) * 4.8).exp();
            ((gear * 0.58 + whoosh * 0.72) * env * 1.35).tanh() * 0.82
        })
        .collect()
}

pub fn synth_burst_finish() -> Vec<f32> {
    let t = time_grid(0.78);
    let crunch_n = lowpass(&uniform_noise(t.len(), 810), 0.36);
    t.iter()
        .zip(crunch_n.iter())
        .map(|(&ti, &ni)| {
            let sub = (2.0 * PI * (145.0 * (-ti * 11.0).exp() + 42.0) * ti).sin()
                * (-ti * 5.5).exp()
                * 0.85;
            let mut metal = 0.0f32;
            for &(t0, f1, f2) in &[
                (0.0f32, 1820.0f32, 2940.0f32),
                (0.055, 2240.0, 3580.0),
                (0.12, 1560.0, 2680.0),
            ] {
                if ti >= t0 {
                    let lt = ti - t0;
                    metal += ((2.0 * PI * f1 * lt).sin() + 0.65 * (2.0 * PI * f2 * lt).sin())
                        * (-lt * 13.0).exp()
                        * 0.42;
                }
            }
            let crunch = ni * (-ti * 8.5).exp() * 0.65;
            ((sub + metal + crunch) * 1.45).tanh() * 0.90
        })
        .collect()
}

pub fn synth_countdown_tick() -> Vec<f32> {
    let t = time_grid(0.14);
    t.iter()
        .map(|&ti| {
            let tone =
                (2.0 * PI * 1320.0 * ti).sin() * 0.65 + (2.0 * PI * 2640.0 * ti).sin() * 0.25;
            let env = (ti / 0.008).min(1.0) * (-ti * 28.0).exp();
            (tone * env * 1.25).tanh() * 0.68
        })
        .collect()
}

pub fn synth_combo_chime() -> Vec<f32> {
    let t = time_grid(0.42);
    t.iter()
        .map(|&ti| {
            let mut s = 0.0f32;
            for &(t0, f0) in &[(0.0f32, 880.0f32), (0.07, 1174.66), (0.14, 1760.0)] {
                if ti >= t0 {
                    let lt = ti - t0;
                    s += ((2.0 * PI * f0 * lt).sin() + 0.32 * (2.0 * PI * f0 * 2.0 * lt).sin())
                        * (-lt * 11.0).exp()
                        * 0.42;
                }
            }
            (s * 1.2).tanh() * 0.78
        })
        .collect()
}

pub fn synth_alarm_comeback() -> Vec<f32> {
    let t = time_grid(0.62);
    let mut out = vec![0.0f32; t.len()];
    for &t0 in &[0.0f32, 0.30f32] {
        let mut ph = 0.0f32;
        for (i, &ti) in t.iter().enumerate() {
            if ti >= t0 && ti < t0 + 0.24 {
                let lt = ti - t0;
                let f = 540.0 + 180.0 * (lt / 0.24);
                ph += 2.0 * PI * f / SR_F;
                let env = (lt / 0.02).min(1.0) * ((0.24 - lt) / 0.04).clamp(0.0, 1.0);
                out[i] += (ph.sin() + 0.35 * (ph * 2.0).sin()) * env * 0.55;
            }
        }
    }
    for s in &mut out {
        *s = (*s * 1.25).tanh() * 0.76;
    }
    out
}

/// Synthesize a mono f32 buffer for any known SFX cue name.
pub fn synthesize_sfx(name: &str) -> Option<Vec<f32>> {
    match name {
        "cannon" => Some(synth_cannon()),
        "laser" | "laser_beam" => Some(synth_laser()),
        "missile" | "missile_launch" => Some(synth_missile()),
        "explosion" => Some(synth_explosion()),
        "nuke_siren" => Some(synth_nuke_siren()),
        "nuke_boom" | "nuke_impact" => Some(synth_nuke_boom()),
        "clash" => Some(synth_clash()),
        "titan" => Some(synth_titan()),
        "victory" | "victory_fanfare" => Some(synth_victory()),
        "ring_out" => Some(synth_ring_out()),
        "nova_blast" => Some(synth_nova_blast()),
        "shield_up" => Some(synth_shield_up()),
        "like_boost" | "gift_rose" => Some(synth_like_boost()),
        "member_join" => Some(synth_member_join()),
        "heli_deploy" => Some(synth_heli_deploy()),
        "bey_launch" => Some(synth_bey_launch()),
        "x_dash" => Some(synth_x_dash()),
        "burst_finish" => Some(synth_burst_finish()),
        "countdown_tick" => Some(synth_countdown_tick()),
        "combo_chime" => Some(synth_combo_chime()),
        "alarm_comeback" => Some(synth_alarm_comeback()),
        _ => None,
    }
}

/// Save a mono or interleaved stereo f32 slice as 16-bit 44.1kHz stereo WAV atomically.
pub fn save_stereo_wav(path: &Path, mono_or_stereo: &[f32], is_stereo: bool) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("wav.tmp");
    let spec = WavSpec {
        channels: 2,
        sample_rate: SR,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    {
        let mut writer = WavWriter::create(&tmp, spec)?;
        if is_stereo {
            for &s in mono_or_stereo {
                let pcm = (s.clamp(-0.98, 0.98) * 32767.0) as i16;
                writer.write_sample(pcm)?;
            }
        } else {
            for &s in mono_or_stereo {
                let pcm = (s.clamp(-0.98, 0.98) * 32767.0) as i16;
                writer.write_sample(pcm)?;
                writer.write_sample(pcm)?;
            }
        }
        writer.finalize()?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// Read a stereo 16-bit WAV into interleaved f32 pairs `Vec<[f32; 2]>`.
pub fn load_stereo_wav(path: &Path) -> anyhow::Result<Vec<[f32; 2]>> {
    let mut reader = WavReader::open(path)?;
    let spec = reader.spec();
    let samples: Vec<f32> = match spec.sample_format {
        SampleFormat::Int => reader
            .samples::<i16>()
            .map(|r| r.map(|v| v as f32 / 32767.0))
            .collect::<Result<Vec<_>, _>>()?,
        SampleFormat::Float => reader.samples::<f32>().collect::<Result<Vec<_>, _>>()?,
    };
    if spec.channels == 1 {
        Ok(samples.into_iter().map(|s| [s, s]).collect())
    } else {
        Ok(samples
            .chunks_exact(spec.channels as usize)
            .map(|c| [c[0], c[1]])
            .collect())
    }
}

/// Returns all cached WAV variant paths for a cue (`name.wav`, `name_1.wav`..`name_4.wav`).
pub fn list_sfx_variants(sfx_dir: &Path, name: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let base = sfx_dir.join(format!("{name}.wav"));
    if base.metadata().map(|m| m.len() >= 1000).unwrap_or(false) {
        out.push(base);
    }
    for idx in 1..=4 {
        let vp = sfx_dir.join(format!("{name}_{idx}.wav"));
        if vp.metadata().map(|m| m.len() >= 1000).unwrap_or(false) {
            out.push(vp);
        } else {
            break;
        }
    }
    out
}

/// Ensures all 21 military SFX WAVs exist on disk (preserving studio-mastered files >= 1000 bytes).
pub fn ensure_war_sfx_assets(sfx_dir: &Path) -> anyhow::Result<HashMap<String, PathBuf>> {
    std::fs::create_dir_all(sfx_dir)?;
    let mut paths = HashMap::with_capacity(SFX_NAMES.len());
    for &name in SFX_NAMES {
        let p = sfx_dir.join(format!("{name}.wav"));
        let exists_ok = p.metadata().map(|m| m.len() >= 1000).unwrap_or(false);
        if !exists_ok
            && let Some(mono) = synthesize_sfx(name)
        {
            save_stereo_wav(&p, &mono, false)?;
        }
        paths.insert(name.to_string(), p);
    }
    Ok(paths)
}

/// Timeline event `(time_sec, sfx_name, gain)` for offline mixing.
#[derive(Debug, Clone)]
pub struct SfxTimelineEvent {
    pub time_sec: f32,
    pub name: String,
    pub gain: f32,
}

/// Offline mixes SFX events with multi-variant stereo panning and soft limiting to a WAV file.
pub fn mix_sfx_timeline_to_wav(
    sfx_dir: &Path,
    events: &[SfxTimelineEvent],
    total_sec: f32,
    out_wav_path: &Path,
) -> anyhow::Result<PathBuf> {
    let paths = ensure_war_sfx_assets(sfx_dir)?;
    let mut banks: HashMap<String, Vec<Vec<[f32; 2]>>> = HashMap::new();
    for (name, base_p) in &paths {
        let mut vpaths = list_sfx_variants(sfx_dir, name);
        if vpaths.is_empty() {
            vpaths.push(base_p.clone());
        }
        let mut vbufs = Vec::with_capacity(vpaths.len());
        for p in vpaths {
            if let Ok(buf) = load_stereo_wav(&p) {
                vbufs.push(buf);
            }
        }
        if !vbufs.is_empty() {
            banks.insert(name.clone(), vbufs);
        }
    }

    let total_samples = (SR as usize).max((total_sec * SR_F).ceil() as usize);
    let mut mix = vec![[0.0f32; 2]; total_samples];
    let mut rng = StdRng::seed_from_u64(909);
    let mut last_var: HashMap<String, usize> = HashMap::new();

    for ev in events {
        let Some(vlist) = banks.get(&ev.name) else {
            continue;
        };
        let buf = if vlist.len() == 1 {
            &vlist[0]
        } else {
            let prev = last_var.get(&ev.name).copied();
            let mut idx = rng.gen_range(0..vlist.len());
            if Some(idx) == prev {
                idx = (idx + 1) % vlist.len();
            }
            last_var.insert(ev.name.clone(), idx);
            &vlist[idx]
        };
        let i0 = (ev.time_sec * SR_F).round() as isize;
        if i0 < 0 || (i0 as usize) >= total_samples {
            continue;
        }
        let i0 = i0 as usize;
        let i1 = total_samples.min(i0 + buf.len());
        let pan = if matches!(
            ev.name.as_str(),
            "cannon"
                | "explosion"
                | "laser"
                | "missile"
                | "clash"
                | "like_boost"
                | "bey_launch"
                | "x_dash"
                | "burst_finish"
        ) {
            rng.gen_range(-0.16f32..0.16f32)
        } else {
            0.0
        };
        let gl = ev.gain * (1.0 - pan * 0.5);
        let gr = ev.gain * (1.0 + pan * 0.5);
        for (k, frame) in buf[..(i1 - i0)].iter().enumerate() {
            mix[i0 + k][0] += frame[0] * gl;
            mix[i0 + k][1] += frame[1] * gr;
        }
    }

    let mut flat = Vec::with_capacity(total_samples * 2);
    for frame in &mix {
        flat.push((frame[0] * 1.12).tanh() * 0.92);
        flat.push((frame[1] * 1.12).tanh() * 0.92);
    }
    save_stereo_wav(out_wav_path, &flat, true)?;
    Ok(out_wav_path.to_path_buf())
}

struct ActiveVoice {
    name: String,
    pos: usize,
    gain_l: f32,
    gain_r: f32,
}

/// Real-time polyphonic stereo 44.1kHz PCM SFX mixer for live streaming pipes.
pub struct SfxMixer {
    bank: HashMap<String, Vec<[f32; 2]>>,
    voices: Vec<ActiveVoice>,
    rng: StdRng,
}

impl Default for SfxMixer {
    fn default() -> Self {
        Self::new_procedural()
    }
}

impl SfxMixer {
    /// Initialize mixer with all 21 procedural SFX buffers synthesized in-memory.
    pub fn new_procedural() -> Self {
        let mut bank = HashMap::with_capacity(SFX_NAMES.len());
        for &name in SFX_NAMES {
            if let Some(mono) = synthesize_sfx(name) {
                let stereo: Vec<[f32; 2]> = mono.into_iter().map(|s| [s, s]).collect();
                bank.insert(name.to_string(), stereo);
            }
        }
        Self {
            bank,
            voices: Vec::with_capacity(16),
            rng: StdRng::seed_from_u64(1337),
        }
    }

    /// Trigger a sound effect cue with gain (0.0..=1.5).
    pub fn trigger(&mut self, name: &str, gain: f32) {
        let canonical = match name {
            "laser_beam" => "laser",
            "missile_launch" => "missile",
            "nuke_impact" => "nuke_boom",
            "victory_fanfare" => "victory",
            "gift_rose" => "like_boost",
            other => other,
        };
        if !self.bank.contains_key(canonical) {
            return;
        }
        if self.voices.len() >= 24 {
            self.voices.remove(0);
        }
        let pan = self.rng.gen_range(-0.14f32..0.14f32);
        let g = gain.clamp(0.0, 1.5);
        self.voices.push(ActiveVoice {
            name: canonical.to_string(),
            pos: 0,
            gain_l: g * (1.0 - pan * 0.5),
            gain_r: g * (1.0 + pan * 0.5),
        });
    }

    pub fn active_voices(&self) -> usize {
        self.voices.len()
    }

    /// Mix `frames` stereo samples into interleaved 16-bit PCM (`out.len() == frames * 2`).
    pub fn mix_i16_stereo(&mut self, out: &mut [i16]) {
        let frames = out.len() / 2;
        for f in 0..frames {
            let mut l = 0.0f32;
            let mut r = 0.0f32;
            for v in &mut self.voices {
                if let Some(buf) = self.bank.get(&v.name)
                    && v.pos < buf.len()
                {
                    let s = buf[v.pos];
                    l += s[0] * v.gain_l;
                    r += s[1] * v.gain_r;
                    v.pos += 1;
                }
            }
            out[f * 2] = ((l * 1.12).tanh() * 0.92 * 32767.0) as i16;
            out[f * 2 + 1] = ((r * 1.12).tanh() * 0.92 * 32767.0) as i16;
        }
        self.voices.retain(|v| {
            self.bank
                .get(&v.name)
                .map(|b| v.pos < b.len())
                .unwrap_or(false)
        });
    }
}
