//! SoundCraft's effect plugins as nodes, generated from its registry: `audio.fx.<plugin id>`.
//! Every [`soundcraft_dsp::ParamInfo`] becomes a widget port (FLOAT with its range and default,
//! BOOL for a toggle, ENUM for a choice). Instruments, the signal generator and plugins that are
//! not offline-capable are left out ([`partition`]).
//!
//! Rendering is [`soundcraft_dsp::offline::apply_plugin_with_tail`]'s, block for block (prepare,
//! the tail capped at 60 s, reset, latency compensation, non-finite samples to 0), written out
//! here so the node checks cancel and reports progress between 1024-frame blocks. A test checks
//! the two agree sample for sample on every effect.

use plumcraft_engine::{Cx, Inputs, Node, Outputs};
use plumcraft_proto::catalogue::{NodeDef, Port};
use plumcraft_proto::error::NodeError;
use serde_json::{Value, json};
use soundcraft_dsp::{Category, ParamInfo, Plugin, PluginInfo, Unit};

use crate::util::{self, config, op_error};
use crate::{AUDIO, BOOL, ENUM, FLOAT, audio_in, def, output};

/// SoundCraft's offline block size.
const BLOCK: usize = 1024;
/// The longest tail rendered, in seconds (as `apply_plugin_with_tail`).
const MAX_TAIL_SECS: f32 = 60.0;
/// Blocks between cancel checks (about 0.1 s of audio at 48 kHz).
const CHECK_EVERY: usize = 4;

/// The plugins offered, and those left out with the reason.
pub(crate) fn partition() -> (Vec<&'static str>, Vec<(&'static str, &'static str)>) {
    let mut keep = Vec::new();
    let mut skip = Vec::new();
    for info in soundcraft_dsp::plugins() {
        if let Some(why) = excluded(info) {
            skip.push((info.id, why));
        } else {
            keep.push(info.id);
        }
    }
    (keep, skip)
}

fn excluded(info: &PluginInfo) -> Option<&'static str> {
    if info.is_instrument {
        Some("an instrument: it plays MIDI notes, which an offline graph has none of")
    } else if soundcraft_dsp::is_generator(info.id) {
        Some("a generator: it ignores its input (audio.tone and audio.noise generate)")
    } else if !info.audiosuite {
        Some("not offline-capable in SoundCraft (audiosuite: false)")
    } else {
        None
    }
}

pub(crate) fn nodes() -> Vec<Box<dyn Node>> {
    partition().0.into_iter().filter_map(soundcraft_dsp::plugin_info).map(|info| Box::new(Fx { info }) as Box<dyn Node>).collect()
}

fn category(c: Category) -> &'static str {
    match c {
        Category::Eq => "EQ",
        Category::Dynamics => "Dynamics",
        Category::PitchShift => "Pitch",
        Category::Reverb => "Reverb",
        Category::Delay => "Delay",
        Category::Modulation => "Modulation",
        Category::Harmonic => "Harmonic",
        Category::Dither => "Dither",
        Category::Instrument => "Instrument",
        Category::Other => "Utility",
    }
}

/// How a tooltip names a unit ([`meaning`] says it).
#[cfg(test)]
fn unit(u: Unit) -> &'static str {
    match u {
        Unit::Db => "dB",
        Unit::Hz => "Hz",
        Unit::Ms => "ms",
        Unit::Percent => "%",
        Unit::Ratio => ":1",
        Unit::Semitones => "semitones",
        Unit::Cents => "cents",
        Unit::Seconds => "seconds",
        Unit::None | Unit::Toggle | Unit::Choice => "",
    }
}

/// The widget port for a parameter.
fn port(plugin: &str, p: &ParamInfo) -> Port {
    let tooltip = meaning(plugin, p.id).map(str::to_owned);
    let base = Port { name: p.id.into(), label: Some(p.name.into()), tooltip, ..Default::default() };
    match p.unit {
        Unit::Toggle => Port { ty: BOOL.into(), default: json!(p.default >= 0.5), ..base },
        Unit::Choice => Port {
            ty: ENUM.into(),
            default: p.choices.get(p.default.max(0.0) as usize).map_or(Value::Null, |c| json!(c)),
            choices: Some(p.choices.iter().map(|c| json!(c)).collect()),
            ..base
        },
        _ => Port { ty: FLOAT.into(), default: json!(f64::from(p.default)), min: Some(f64::from(p.min)), max: Some(f64::from(p.max)), ..base },
    }
}

/// What a SoundCraft effect's parameter does, in a sentence with its unit: the registry gives a
/// name, a range and a unit only. Keyed by plugin and parameter; a parameter that means the
/// same in every effect (`mix`) is keyed by its id alone.
fn meaning(plugin: &str, param: &str) -> Option<&'static str> {
    Some(match (plugin, param) {
        ("auto_pan", "output") => "The level after panning, in dB",
        ("auto_pan", "width") => "How far the LFO or envelope moves the pan, in % (0 holds it at Manual)",
        ("auto_pan", "manual") => "The fixed pan position, -100 % left to 100 % right; Width blends it with the moving one",
        ("auto_pan", "source") => "What moves the pan: an LFO, or an envelope that follows the input's level",
        ("auto_pan", "path") => "Which way a cycle moves: left to right, or right to left",
        ("auto_pan", "rate") => "The LFO's speed in beats per minute, one cycle each Duration",
        ("auto_pan", "waveform") => "The shape of the LFO's movement across the stereo field",
        ("auto_pan", "trigger") => {
            "When a cycle starts: Free runs on, Single runs once, Beat Clock follows a playing transport (none offline, so as Free), Envelope starts when the level passes Threshold, Manual on Manual Trigger"
        }
        ("auto_pan", "retrigger") => "Turning it on starts a cycle, when Trigger is Manual",
        ("auto_pan", "link_tempo") => "Take the speed from the host's tempo instead of Rate (an offline render has none, so Rate applies)",
        ("auto_pan", "duration") => "The length of one cycle, in notes or bars at the tempo",
        ("auto_pan", "threshold") => "The level the envelope works above, in dB: it moves the pan, and starts a cycle when Trigger is Envelope",
        ("auto_pan", "attack") => "How fast the envelope follows a rising level, in ms",
        ("auto_pan", "release") => "How fast the envelope follows a falling level, in ms; also the quiet time before Envelope can trigger again",
        ("channel_strip", "input_gain") => "The level change before the gate, compressor and EQ, in dB",
        ("channel_strip", "gate_on") => "Turn the gate on: it lowers sound quieter than Gate Thresh",
        ("channel_strip", "gate_threshold") => "The level below which the gate closes, in dB",
        ("channel_strip", "gate_range") => "How far a closed gate lowers the sound, in dB",
        ("channel_strip", "gate_release") => "How fast the gate closes once the sound falls below its threshold, in ms",
        ("channel_strip", "comp_on") => "Turn the compressor on: it lowers sound louder than Comp Thresh",
        ("channel_strip", "comp_threshold") => "The level above which the compressor works, in dB",
        ("channel_strip", "comp_ratio") => "How strongly the compressor reduces levels above its threshold, as n:1",
        ("channel_strip", "comp_attack") => "How fast the compressor acts on a rise in level, in ms",
        ("channel_strip", "comp_release") => "How fast the compressor lets go once the level falls, in ms",
        ("channel_strip", "comp_makeup") => "Gain added after the compressor to make up what it took, in dB",
        ("channel_strip", "eq_on") => "Turn the EQ (the high-pass filter and the three bands) on",
        ("channel_strip", "hpf_on") => "Turn the high-pass filter on, which removes the lows below HPF Freq",
        ("channel_strip", "hpf_freq") => "The high-pass filter's cutoff, in Hz",
        ("channel_strip", "low_gain") => "The boost or cut of the low shelf, in dB",
        ("channel_strip", "low_freq") => "The low shelf's frequency, in Hz",
        ("channel_strip", "mid_gain") => "The boost or cut of the mid band, in dB",
        ("channel_strip", "mid_freq") => "The mid band's centre frequency, in Hz",
        ("channel_strip", "mid_q") => "The mid band's width as Q: higher is narrower",
        ("channel_strip", "high_gain") => "The boost or cut of the high shelf, in dB",
        ("channel_strip", "high_freq") => "The high shelf's frequency, in Hz",
        ("chorus", "rate") => "How fast the delay time sweeps, in Hz",
        ("chorus", "depth") => "How far the delay time sweeps, in % (100 % adds 6 ms)",
        ("chorus", "delay") => "The shortest delay of the sweep, in ms",
        ("chorus", "feedback") => "How much of the delayed sound is fed back into the delay, in %",
        ("chorus", "spread") => "How far the second channel's sweep is offset from the first's, in % (100 % is a quarter cycle, 0 moves them together)",
        ("compressor", "threshold") => "The level above which the compressor lowers the sound, in dB",
        ("compressor", "ratio") => "How strongly levels above the threshold are reduced, as n:1 (100:1 limits)",
        ("compressor", "attack") => "How fast the compressor acts on a rise in level, in ms",
        ("compressor", "release") => "How fast the compressor lets go once the level falls, in ms",
        ("compressor", "knee") => "How gradually compression starts around the threshold, in dB (0 is a hard knee)",
        ("compressor", "makeup") => "Gain added after compression to make up what it took, in dB",
        ("compressor", "sc_hpf_on") => "Filter the lows out of what the compressor listens to, so bass doesn't drive it",
        ("compressor", "sc_hpf_freq") => "The cutoff of that sidechain high-pass filter, in Hz",
        ("compressor", "limiter") => "Limit: a ratio of 1000:1 in place of Ratio, which holds the level at the threshold",
        ("compressor", "lookahead") => "How far ahead the compressor reads to catch peaks before they pass, in ms",
        ("dc_offset_removal", "cutoff") => "The cutoff of the high-pass filter that removes the offset, in Hz",
        ("de_esser", "freq") => "The frequency above which sibilance is detected and turned down, in Hz",
        ("de_esser", "range") => "The most the highs are turned down, in dB",
        ("de_esser", "threshold") => "The level of sibilance above which the de-esser acts, in dB",
        ("de_esser", "listen") => "Give only what the detector hears (the highs above Freq), for setting it up",
        ("dither", "bits") => "The bit depth to reduce the audio to, with dither noise added first",
        ("dither", "noise_shaping") => "Move the dither noise towards high frequencies, where it is heard less",
        ("eq_1band", "type") => "The kind of filter: a peak, a shelf, a high-pass or low-pass, a notch or a band-pass",
        ("eq_1band", "freq") => "The filter's frequency, in Hz",
        ("eq_1band", "gain") => "The boost or cut at the frequency, in dB (peak and shelves)",
        ("eq_1band", "q") => "The filter's width as Q: higher is narrower",
        ("eq_7band", "hpf_on") => "Turn the high-pass filter on, which removes the lows below HPF Freq",
        ("eq_7band", "hpf_freq") => "The high-pass filter's cutoff, in Hz",
        ("eq_7band", "hpf_slope") => "How steeply the high-pass filter falls below its cutoff",
        ("eq_7band", "low_shelf_freq") => "The low shelf's frequency, in Hz",
        ("eq_7band", "low_shelf_gain") => "The boost or cut of the low shelf, in dB",
        ("eq_7band", "low_shelf_q") => "The low shelf's slope as Q",
        ("eq_7band", "low_mid_freq") => "The low-mid band's centre frequency, in Hz",
        ("eq_7band", "low_mid_gain") => "The boost or cut of the low-mid band, in dB",
        ("eq_7band", "low_mid_q") => "The low-mid band's width as Q: higher is narrower",
        ("eq_7band", "mid_freq") => "The mid band's centre frequency, in Hz",
        ("eq_7band", "mid_gain") => "The boost or cut of the mid band, in dB",
        ("eq_7band", "mid_q") => "The mid band's width as Q: higher is narrower",
        ("eq_7band", "high_mid_freq") => "The high-mid band's centre frequency, in Hz",
        ("eq_7band", "high_mid_gain") => "The boost or cut of the high-mid band, in dB",
        ("eq_7band", "high_mid_q") => "The high-mid band's width as Q: higher is narrower",
        ("eq_7band", "high_shelf_freq") => "The high shelf's frequency, in Hz",
        ("eq_7band", "high_shelf_gain") => "The boost or cut of the high shelf, in dB",
        ("eq_7band", "high_shelf_q") => "The high shelf's slope as Q",
        ("eq_7band", "lpf_on") => "Turn the low-pass filter on, which removes the highs above LPF Freq",
        ("eq_7band", "lpf_freq") => "The low-pass filter's cutoff, in Hz",
        ("eq_7band", "lpf_slope") => "How steeply the low-pass filter falls above its cutoff",
        ("expander_gate", "threshold") => "The level below which the sound is turned down, in dB",
        ("expander_gate", "ratio") => "How strongly levels below the threshold are reduced, as n:1 (100:1 gates)",
        ("expander_gate", "range") => "The most the sound is turned down, in dB",
        ("expander_gate", "attack") => "How fast the gate opens when the level rises past the threshold, in ms",
        ("expander_gate", "hold") => "How long the gate stays open after the level falls below the threshold, in ms",
        ("expander_gate", "release") => "How fast the gate closes after the hold, in ms",
        ("flanger", "rate") => "How fast the delay time sweeps, in Hz",
        ("flanger", "depth") => "How far the delay time sweeps, in %",
        ("flanger", "delay") => "The shortest delay of the sweep, in ms",
        ("flanger", "feedback") => "How much of the delayed sound is fed back, in % (below 0 with its polarity flipped)",
        ("gain", "gain") => "The change in level, in dB (-96 is silence)",
        ("lofi", "bits") => "The bit depth the samples are reduced to (1 to 24): fewer bits, more grit",
        ("lofi", "sample_rate") => "The sample rate the sound is held down to, in Hz: lower is duller and more aliased",
        ("lofi", "noise") => "How much hiss is added, in %",
        ("maximizer", "threshold") => "How hard the sound is driven into the limiter: the input is raised by minus this many dB",
        ("maximizer", "ceiling") => "The highest level the output reaches, in dB",
        ("maximizer", "release") => "How fast the limiter lets go after a peak, in ms",
        ("mod_delay", "time") => "The delay time, in ms",
        ("mod_delay", "feedback") => "How much of the echo is fed back for more repeats, in % (below 0 with its polarity flipped)",
        ("mod_delay", "mod_rate") => "How fast the delay time wavers, in Hz",
        ("mod_delay", "mod_depth") => "How far the delay time wavers, in % (100 % is 5 ms either way)",
        ("mod_delay", "lpf") => "The cutoff of the low-pass filter in the feedback, which darkens each repeat, in Hz",
        ("phaser", "rate") => "How fast the notches sweep, in Hz",
        ("phaser", "depth") => "How far the notches sweep, in %",
        ("phaser", "stages") => "How many all-pass stages: more stages, more notches",
        ("phaser", "feedback") => "How much of the output is fed back for a sharper sound, in % (below 0 with its polarity flipped)",
        ("phaser", "center") => "The frequency the sweep moves around, in Hz",
        ("pitch_shifter", "semitones") => "The pitch change, in semitones",
        ("pitch_shifter", "cents") => "A finer pitch change added to the semitones, in cents",
        ("plate_reverb" | "room_reverb", "pre_delay") => "The time before the reverb starts, in ms",
        ("plate_reverb" | "room_reverb", "decay") => "How long the reverb takes to die away by 60 dB, in seconds",
        ("plate_reverb" | "room_reverb", "size") => "How big the space sounds, in %",
        ("plate_reverb" | "room_reverb", "damping") => "The frequency above which the reverb dies away faster, in Hz",
        ("plate_reverb" | "room_reverb", "diffusion") => "How quickly the echoes blur into a smooth tail, in %",
        ("plate_reverb" | "room_reverb", "width") => "How wide the reverb is in stereo, in % (0 is mono)",
        ("plate_reverb" | "room_reverb", "low_cut") => "The frequency below which the reverb is removed, in Hz",
        ("rectifier", "mode") => "Half Wave removes the negative half of the wave; Full Wave flips it positive (an octave up)",
        ("rectifier", "output") => "The level after the effect, in dB",
        ("ring_mod", "effect") => "Ring multiplies by a sine; Frequency Mod wobbles a short delay; Resonator + and - ring at the frequency, in or out of phase",
        ("ring_mod", "frequency") => "The carrier or resonance frequency, in Hz",
        ("ring_mod", "resonance") => "How long the resonators ring, in % (Resonator + and - only)",
        ("ring_mod", "mod_source") => "What moves the frequency: an LFO, an envelope that follows the level, or random steps",
        ("ring_mod", "mod_rate") => "How fast the LFO or the random steps move, in Hz",
        ("ring_mod", "mod_depth") => "How far the frequency moves, in % (100 % is two octaves)",
        ("saturator", "drive") => "How hard the sound is driven into the curve, in dB: more drive, more harmonics",
        ("saturator", "bias") => "How lopsided the curve is, in %: more adds even harmonics",
        ("saturator", "tone") => "The cutoff of a low-pass filter after the curve, in Hz (20000 is off)",
        ("saturator", "output") => "The level after the effect, in dB",
        ("subharmonic", "input") => "The level change before the bands are made, in dB",
        ("subharmonic", "range") => "The lower and upper band frequencies, each made an octave lower",
        ("subharmonic", "lower_gain") => "The level of the lower band an octave down, in dB (-120 is off)",
        ("subharmonic", "upper_gain") => "The level of the upper band an octave down, in dB (-120 is off)",
        ("subharmonic", "direct_gain") => "The level of the input's own lows (below the upper band), in dB (-120 is off)",
        ("subharmonic", "lower_solo") => "Hear only the lower band, the dry signal muted",
        ("subharmonic", "upper_solo") => "Hear only the upper band, the dry signal muted",
        ("subharmonic", "direct_solo") => "Hear only the direct band, the dry signal muted",
        ("subharmonic", "drive") => "How hard the summed bands are driven into the Character's curve, in dB",
        ("subharmonic", "character") => "The curve the bands are driven into: clean, resonant or distorted",
        ("subharmonic", "hp_freq") => "The cutoff of the high-pass filter on the made bass, in Hz",
        ("subharmonic", "hp_q") => "That high-pass filter's resonance as Q",
        ("subharmonic", "lp_freq") => "The cutoff of the low-pass filter on the made bass, in Hz",
        ("subharmonic", "lp_q") => "That low-pass filter's resonance as Q",
        ("subharmonic", "mix") => "The balance of the made bass against the dry signal, in % (each stays full level on its own side of 50)",
        ("subharmonic", "wet_solo") => "Hear only the made bass, the dry signal muted",
        ("subharmonic", "output") => "The level after the effect, in dB",
        ("trim", "gain") => "The change in level, in dB (-96 is silence)",
        ("trim", "invert") => "Flip the polarity of every sample",
        (_, "mix") => "The balance of the effect against the dry signal, in % (0 is dry, 100 the effect alone)",
        (_, "output_gain") => "The level after the effect, in dB",
        (_, "input_gain") => "The level before the effect, in dB",
        _ => return None,
    })
}

/// A parameter's value from its port, checked: in range for a number, a label or index for a
/// choice, a boolean for a toggle.
fn value(i: &Inputs, p: &ParamInfo) -> Result<f32, NodeError> {
    match p.unit {
        Unit::Toggle => Ok(if util::flag(i, p.id)? { 1.0 } else { 0.0 }),
        Unit::Choice => Ok(util::pick(i, p.id, p.choices)? as f32),
        _ => Ok(util::ranged(i, p.id, f64::from(p.min), f64::from(p.max))? as f32),
    }
}

/// One SoundCraft effect.
struct Fx {
    info: &'static PluginInfo,
}

impl Node for Fx {
    fn def(&self) -> NodeDef {
        let mut inputs = vec![audio_in("audio", "The audio to put through the effect")];
        inputs.extend(self.info.params.iter().map(|p| port(self.info.id, p)));
        def(
            &format!("audio.fx.{}", self.info.id),
            self.info.name,
            &["Effects", category(self.info.category)],
            &format!("SoundCraft's {} effect, rendered offline with its tail (up to 60 s).", self.info.name),
            inputs,
            vec![output("audio", AUDIO, "The audio through the effect, with its tail")],
        )
    }

    fn run(&self, i: &Inputs, cx: &mut Cx) -> Result<Outputs, NodeError> {
        let values: Vec<(&str, f32)> = self.info.params.iter().map(|p| value(i, p).map(|v| (p.id, v))).collect::<Result<_, _>>()?;
        let a = util::audio(i, "audio")?;
        let mut plugin = soundcraft_dsp::create(self.info.id).ok_or_else(|| op_error(format!("SoundCraft has no plugin {:?}", self.info.id)))?;
        for (id, v) in values {
            if !plugin.set_param(id, v) {
                return Err(op_error(format!("{}: SoundCraft refused parameter {id}", self.info.id)));
            }
        }
        let out = render_with_tail(&a.to_channels(), plugin.as_mut(), a.sample_rate as f32, Some(cx))?;
        Ok(crate::one("audio", util::emit(a.sample_rate, &out)?))
    }
}

/// [`soundcraft_dsp::offline::apply_plugin_with_tail`], checking cancel and reporting progress
/// every few blocks when given a context. The output length is checked against the engine's
/// limits before anything is allocated.
pub fn render_with_tail(ch: &[Vec<f32>], plugin: &mut dyn Plugin, sample_rate: f32, mut cx: Option<&mut Cx>) -> Result<Vec<Vec<f32>>, NodeError> {
    let len = ch.iter().map(Vec::len).max().unwrap_or(0);
    let channels = ch.len();
    plugin.prepare(sample_rate, BLOCK, channels);
    let tail = plugin.tail_samples().min((sample_rate * MAX_TAIL_SECS) as usize);
    let out_len = len.checked_add(tail).ok_or_else(|| config("the effect's tail is too long"))?;
    util::bounds(out_len, channels).map_err(|e| config(format!("with its tail, {e}")))?;
    plugin.prepare(sample_rate, BLOCK, channels);
    plugin.reset();
    let lat = plugin.latency().min(crate::MAX_FRAMES);
    let mut out: Vec<Vec<f32>> = (0..channels).map(|_| vec![0.0; out_len]).collect();
    let mut scratch: Vec<Vec<f32>> = (0..channels).map(|_| vec![0.0; BLOCK]).collect();
    let total = out_len + lat;
    let mut done = 0usize;
    let mut block = 0usize;
    while done < total {
        if let Some(cx) = cx.as_deref_mut()
            && block.is_multiple_of(CHECK_EVERY)
        {
            util::tick(cx, done as f64 / total as f64, "rendering")?;
        }
        block += 1;
        let n = BLOCK.min(total - done);
        for (s, c) in scratch.iter_mut().zip(ch) {
            for (k, v) in s.iter_mut().enumerate() {
                *v = if k < n { c.get(done + k).copied().unwrap_or(0.0) } else { 0.0 };
            }
        }
        plugin.process(&mut scratch, n);
        for (s, o) in scratch.iter().zip(out.iter_mut()) {
            for (k, v) in s.iter().take(n).enumerate() {
                let idx = done + k;
                if idx >= lat
                    && let Some(d) = o.get_mut(idx - lat)
                {
                    *d = if v.is_finite() { *v } else { 0.0 };
                }
            }
        }
        done += n;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every parameter of every effect offered says what it does, and a number names its unit.
    #[test]
    fn every_parameter_has_a_meaning_with_its_unit() {
        for info in partition().0.into_iter().filter_map(soundcraft_dsp::plugin_info) {
            for p in info.params {
                let Some(tip) = meaning(info.id, p.id) else { panic!("{}.{}: say what it does in fx::meaning", info.id, p.id) };
                assert!(tip.contains(unit(p.unit)), "{}.{}: {tip:?} doesn't name its unit, {}", info.id, p.id, unit(p.unit));
            }
        }
    }
}
