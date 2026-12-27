// SPDX-License-Identifier: GPL-3.0-or-later
//! Sound. Every effect is synthesised here when the game starts, from our
//! own recipes (no recorded or third-party samples), and played when
//! something happens: your own actions at once, the match through the
//! events the server sends.
//!
//! `nodewright --write-sounds DIR` saves them all as WAV files, to listen
//! to them on their own.

use std::collections::HashMap;
use std::f32::consts::TAU;
use std::path::Path;

use bevy::audio::{
    AudioPlayer, AudioSink, AudioSinkPlayback, AudioSource, GlobalVolume, PlaybackSettings, Volume,
};
use bevy::prelude::*;
use proto::EventView;
use sim::PlayerId;
use sim::geom::UNIT;

use crate::input::{Pointer, Tool};
use crate::menu::{Menu, Page, Screen};
use crate::session::{Session, Status};
use crate::settings::Settings;

/// Samples per second.
pub const RATE: u32 = 44_100;
const R: f32 = RATE as f32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sfx {
    /// The menu focus moved, or a value changed.
    UiMove,
    /// A menu page opened.
    UiSelect,
    /// A tool was picked up.
    Tool,
    /// You placed a node.
    Place,
    /// The game said no.
    Reject,
    /// You launched a drone.
    Launch,
    /// You gave (or took back) a standing order.
    Order,
    /// You claimed cells.
    Claim,
    /// You lost cells.
    Lost,
    /// A rival started draining one of your nodes.
    Alert,
    /// One of your nodes went dark.
    PowerDown,
    /// One of your drones was destroyed.
    DroneLost,
    /// A rival drone near yours was destroyed.
    Kill,
    /// You picked up a shard.
    Shard,
    /// Your core is losing integrity.
    CoreAlarm,
    /// The match started.
    Start,
    /// Sudden death began.
    SuddenDeath,
    /// You won.
    Win,
    /// You lost (knocked out, or someone else won).
    Lose,
    /// Another player was knocked out.
    KnockOut,
}

impl Sfx {
    pub const ALL: [Sfx; 20] = [
        Sfx::UiMove,
        Sfx::UiSelect,
        Sfx::Tool,
        Sfx::Place,
        Sfx::Reject,
        Sfx::Launch,
        Sfx::Order,
        Sfx::Claim,
        Sfx::Lost,
        Sfx::Alert,
        Sfx::PowerDown,
        Sfx::DroneLost,
        Sfx::Kill,
        Sfx::Shard,
        Sfx::CoreAlarm,
        Sfx::Start,
        Sfx::SuddenDeath,
        Sfx::Win,
        Sfx::Lose,
        Sfx::KnockOut,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Sfx::UiMove => "ui-move",
            Sfx::UiSelect => "ui-select",
            Sfx::Tool => "tool",
            Sfx::Place => "place",
            Sfx::Reject => "reject",
            Sfx::Launch => "launch",
            Sfx::Order => "order",
            Sfx::Claim => "claim",
            Sfx::Lost => "lost",
            Sfx::Alert => "alert",
            Sfx::PowerDown => "power-down",
            Sfx::DroneLost => "drone-lost",
            Sfx::Kill => "kill",
            Sfx::Shard => "shard",
            Sfx::CoreAlarm => "core-alarm",
            Sfx::Start => "start",
            Sfx::SuddenDeath => "sudden-death",
            Sfx::Win => "win",
            Sfx::Lose => "lose",
            Sfx::KnockOut => "knock-out",
        }
    }

    /// The shortest time between two plays (s), so node chains, fights and
    /// alarms don't pile up.
    fn gap(self) -> f64 {
        match self {
            Sfx::UiMove | Sfx::Tool => 0.03,
            Sfx::Place => 0.045,
            Sfx::Kill | Sfx::DroneLost | Sfx::Launch => 0.1,
            Sfx::Order | Sfx::Reject => 0.15,
            Sfx::Shard | Sfx::Lost => 0.4,
            // Long enough that the arpeggio doesn't trip over itself.
            Sfx::Claim => 0.6,
            Sfx::CoreAlarm => 2.5,
            Sfx::Alert | Sfx::PowerDown => 4.0,
            _ => 0.5,
        }
    }

    /// Sounds heard over and over vary a little in pitch.
    fn varies(self) -> bool {
        matches!(
            self,
            Sfx::UiMove | Sfx::Place | Sfx::Kill | Sfx::Launch | Sfx::Claim
        )
    }

    /// The mix: how loud each plays, from 0 to 1.
    fn level(self) -> f32 {
        match self {
            Sfx::UiMove | Sfx::Tool => 0.25,
            Sfx::UiSelect | Sfx::Place | Sfx::Kill => 0.35,
            Sfx::Lost | Sfx::Order | Sfx::Reject | Sfx::Launch => 0.45,
            Sfx::Claim | Sfx::Shard | Sfx::KnockOut | Sfx::PowerDown | Sfx::DroneLost => 0.55,
            _ => 0.7,
        }
    }

    /// The sound, as samples at [`RATE`], peaking at 0.9.
    pub fn render(self) -> Vec<f32> {
        let mut b;
        match self {
            Sfx::UiMove => {
                b = Buf::new(0.05);
                b.tone(0.0, 0.04, 1800.0, 1700.0, Wave::Sine, 1.0, 0.001, 0.01);
            }
            Sfx::UiSelect => {
                b = Buf::new(0.15);
                b.tone(0.0, 0.05, 1200.0, 1200.0, Wave::Sine, 1.0, 0.001, 0.02);
                b.tone(0.04, 0.08, 1600.0, 1600.0, Wave::Sine, 1.0, 0.001, 0.03);
            }
            Sfx::Tool => {
                b = Buf::new(0.06);
                b.tone(0.0, 0.05, 900.0, 700.0, Wave::Triangle, 1.0, 0.001, 0.012);
                b.noise(0.0, 0.01, 0.4, 0.0005, 0.003, 6000.0, 6000.0, 1);
            }
            Sfx::Place => {
                b = Buf::new(0.3);
                b.bell(0.0, 1760.0, 1.0, 0.07, 1.5);
                b.bell(0.0, 2637.0, 0.3, 0.05, 0.8);
            }
            Sfx::Reject => {
                b = Buf::new(0.25);
                b.tone(0.0, 0.08, 150.0, 140.0, Wave::Soft, 1.0, 0.003, 0.05);
                b.tone(0.11, 0.08, 140.0, 130.0, Wave::Soft, 1.0, 0.003, 0.05);
                b.lowpass(1500.0);
            }
            Sfx::Launch => {
                b = Buf::new(0.4);
                b.noise(0.0, 0.35, 0.6, 0.05, 0.12, 500.0, 3500.0, 2);
                b.tone(0.0, 0.3, 220.0, 520.0, Wave::Sine, 0.8, 0.03, 0.12);
            }
            Sfx::Order => {
                b = Buf::new(0.6);
                b.bell(0.0, 987.8, 1.0, 0.18, 1.0);
                b.bell(0.07, 1318.5, 1.0, 0.22, 1.0);
            }
            Sfx::Claim => {
                b = Buf::new(1.4);
                for (i, f) in [523.25, 659.26, 783.99, 1046.5].into_iter().enumerate() {
                    b.bell(i as f32 * 0.06, f, 1.0, 0.35, 1.2);
                }
            }
            Sfx::Lost => {
                b = Buf::new(1.0);
                b.bell(0.0, 659.26, 1.0, 0.25, 0.6);
                b.bell(0.12, 493.88, 1.0, 0.3, 0.6);
            }
            Sfx::Alert => {
                b = Buf::new(0.35);
                b.tone(0.0, 0.09, 880.0, 880.0, Wave::Triangle, 1.0, 0.003, 0.05);
                b.tone(0.12, 0.09, 660.0, 660.0, Wave::Triangle, 1.0, 0.003, 0.05);
            }
            Sfx::PowerDown => {
                b = Buf::new(0.5);
                b.tone(0.0, 0.4, 520.0, 130.0, Wave::Triangle, 1.0, 0.005, 0.15);
                b.noise(0.0, 0.08, 0.3, 0.001, 0.03, 3000.0, 800.0, 3);
            }
            Sfx::DroneLost => {
                b = Buf::new(0.6);
                b.tone(0.0, 0.45, 700.0, 110.0, Wave::Sine, 1.0, 0.002, 0.18);
                b.noise(0.0, 0.2, 0.7, 0.001, 0.06, 4000.0, 600.0, 4);
            }
            Sfx::Kill => {
                b = Buf::new(0.2);
                b.noise(0.0, 0.12, 1.0, 0.0005, 0.03, 5000.0, 1500.0, 5);
                b.tone(0.0, 0.08, 330.0, 180.0, Wave::Sine, 0.7, 0.001, 0.03);
            }
            Sfx::Shard => {
                b = Buf::new(1.2);
                for (i, f) in [1568.0, 2093.0, 2637.0].into_iter().enumerate() {
                    b.bell(i as f32 * 0.05, f, 1.0 - 0.1 * i as f32, 0.25, 0.9);
                }
            }
            Sfx::CoreAlarm => {
                b = Buf::new(0.7);
                for k in 0..2 {
                    b.tone(
                        k as f32 * 0.3,
                        0.22,
                        233.0,
                        233.0,
                        Wave::Soft,
                        1.0,
                        0.01,
                        0.12,
                    );
                }
                b.lowpass(1200.0);
            }
            Sfx::Start => {
                b = Buf::new(2.2);
                let notes = [392.0, 523.25, 659.26, 783.99];
                for (i, f) in notes.into_iter().enumerate() {
                    let decay = if i == notes.len() - 1 { 0.7 } else { 0.3 };
                    b.bell(i as f32 * 0.12, f, 1.0, decay, 1.0);
                }
            }
            Sfx::SuddenDeath => {
                b = Buf::new(2.2);
                b.tone(0.0, 1.6, 110.0, 110.0, Wave::Soft, 0.5, 0.4, 0.8);
                b.tone(0.0, 1.6, 110.7, 110.7, Wave::Soft, 0.4, 0.4, 0.8);
                b.lowpass(900.0);
                b.bell(0.3, 440.0, 0.9, 0.5, 0.6);
                b.bell(0.6, 369.99, 1.0, 0.8, 0.6);
            }
            Sfx::Win => {
                b = Buf::new(2.6);
                for (i, f) in [523.25, 659.26, 783.99, 1046.5].into_iter().enumerate() {
                    b.bell(i as f32 * 0.09, f, 1.0, 0.3, 1.0);
                }
                for f in [523.25, 659.26, 783.99] {
                    b.bell(0.36, f, 0.6, 0.9, 0.8);
                }
            }
            Sfx::Lose => {
                b = Buf::new(2.6);
                b.bell(0.0, 440.0, 1.0, 0.6, 0.5);
                b.bell(0.22, 349.23, 1.0, 0.6, 0.5);
                b.bell(0.44, 293.66, 1.0, 1.0, 0.5);
            }
            Sfx::KnockOut => {
                b = Buf::new(1.0);
                b.bell(0.0, 196.0, 1.0, 0.35, 0.8);
                b.noise(0.0, 0.1, 0.5, 0.001, 0.04, 1200.0, 300.0, 6);
            }
        }
        b.finish(0.9)
    }
}

#[derive(Clone, Copy)]
enum Wave {
    Sine,
    Triangle,
    /// A rounded square: buzzier than a sine, without a square's harshness.
    Soft,
}

/// A buffer the recipes mix into.
struct Buf(Vec<f32>);

impl Buf {
    fn new(secs: f32) -> Buf {
        Buf(vec![0.0; (secs * R) as usize])
    }

    fn add(&mut self, i: usize, v: f32) {
        if let Some(s) = self.0.get_mut(i) {
            *s += v;
        }
    }

    /// A struck bell: FM synthesis whose brightness fades faster than the
    /// tone, which gives the glassy attack.
    fn bell(&mut self, start: f32, freq: f32, amp: f32, decay: f32, bright: f32) {
        let s0 = (start * R) as usize;
        let n = (decay * 7.0 * R) as usize;
        for i in 0..n {
            let t = i as f32 / R;
            let env = (1.0 - (-t / 0.002).exp()) * (-t / decay).exp();
            let index = bright * (-t / (decay * 0.3)).exp();
            let m = (TAU * freq * 3.5 * t).sin() * index;
            self.add(s0 + i, amp * env * (TAU * freq * t + m).sin());
        }
    }

    /// A tone gliding from `f0` to `f1` Hz over `dur` seconds, rising over
    /// `attack` and then decaying with time constant `decay`.
    #[allow(clippy::too_many_arguments)]
    fn tone(
        &mut self,
        start: f32,
        dur: f32,
        f0: f32,
        f1: f32,
        wave: Wave,
        amp: f32,
        attack: f32,
        decay: f32,
    ) {
        let s0 = (start * R) as usize;
        let n = (dur * R) as usize;
        let mut phase = 0.0f32;
        for i in 0..n {
            let t = i as f32 / R;
            let f = f0 * (f1 / f0).powf(t / dur);
            phase = (phase + f / R).fract();
            let x = match wave {
                Wave::Sine => (TAU * phase).sin(),
                Wave::Triangle => 1.0 - 4.0 * (phase - 0.5).abs(),
                Wave::Soft => (3.0 * (TAU * phase).sin()).tanh(),
            };
            // A short fade at the end, so a cut tone doesn't click.
            let tail = ((dur - t) / 0.005).min(1.0);
            let env = (t / attack).min(1.0) * (-(t - attack).max(0.0) / decay).exp() * tail;
            self.add(s0 + i, amp * env * x);
        }
    }

    /// White noise through a low-pass whose cutoff sweeps from `c0` to `c1`
    /// Hz.
    #[allow(clippy::too_many_arguments)]
    fn noise(
        &mut self,
        start: f32,
        dur: f32,
        amp: f32,
        attack: f32,
        decay: f32,
        c0: f32,
        c1: f32,
        seed: u32,
    ) {
        let s0 = (start * R) as usize;
        let n = (dur * R) as usize;
        let mut state = seed.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
        let mut y = 0.0f32;
        for i in 0..n {
            let t = i as f32 / R;
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let x = (state >> 8) as f32 / (1u32 << 23) as f32 - 1.0;
            let cut = c0 * (c1 / c0).powf(t / dur);
            y += (1.0 - (-TAU * cut / R).exp()) * (x - y);
            let tail = ((dur - t) / 0.005).min(1.0);
            let env = (t / attack).min(1.0) * (-(t - attack).max(0.0) / decay).exp() * tail;
            self.add(s0 + i, amp * env * y);
        }
    }

    /// Softens the whole buffer: a one-pole low-pass at `cut` Hz.
    fn lowpass(&mut self, cut: f32) {
        let a = 1.0 - (-TAU * cut / R).exp();
        let mut y = 0.0;
        for s in &mut self.0 {
            y += a * (*s - y);
            *s = y;
        }
    }

    /// Scaled to `peak`, with the very end faded out.
    fn finish(mut self, peak: f32) -> Vec<f32> {
        let max = self.0.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        let k = if max > 0.0 { peak / max } else { 0.0 };
        let n = self.0.len();
        let fade = (0.003 * R) as usize;
        for (i, s) in self.0.iter_mut().enumerate() {
            let left = n - i;
            *s *= k * (left as f32 / fade as f32).min(1.0);
        }
        self.0
    }
}

/// 16-bit mono PCM in a WAV container.
pub fn wav(samples: &[f32]) -> Vec<u8> {
    let data = u32::try_from(samples.len() * 2).unwrap_or(u32::MAX);
    let mut b = Vec::with_capacity(44 + samples.len() * 2);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&1u16.to_le_bytes()); // mono
    b.extend_from_slice(&RATE.to_le_bytes());
    b.extend_from_slice(&(RATE * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        b.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    b
}

/// Saves every sound as `DIR/NAME.wav`.
pub fn write_all(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    for s in Sfx::ALL {
        std::fs::write(dir.join(format!("{}.wav", s.name())), wav(&s.render()))?;
    }
    Ok(())
}

/// The rendered sounds, in [`Sfx::ALL`] order.
#[derive(Resource)]
pub struct Sounds(Vec<Handle<AudioSource>>);

/// Sounds to play this frame.
#[derive(Resource, Default)]
pub struct SoundQueue(pub Vec<Sfx>);

impl SoundQueue {
    pub fn push(&mut self, s: Sfx) {
        self.0.push(s);
    }
}

/// Renders the sounds (when there's audio output at all).
pub fn setup(mut commands: Commands, sources: Option<ResMut<Assets<AudioSource>>>) {
    let Some(mut sources) = sources else {
        return;
    };
    let handles = Sfx::ALL
        .iter()
        .map(|s| {
            sources.add(AudioSource {
                bytes: wav(&s.render()).into(),
            })
        })
        .collect();
    commands.insert_resource(Sounds(handles));
}

/// Plays what's queued, keeping each sound to its rate.
#[allow(clippy::too_many_arguments)]
pub fn play(
    mut commands: Commands,
    sounds: Option<Res<Sounds>>,
    settings: Res<Settings>,
    suspended: Res<crate::Suspended>,
    mut queue: ResMut<SoundQueue>,
    time: Res<Time>,
    mut last: Local<HashMap<usize, f64>>,
    mut count: Local<u32>,
) {
    let wanted = std::mem::take(&mut queue.0);
    let Some(sounds) = sounds else { return };
    if settings.volume == 0 || suspended.0 {
        return;
    }
    let now = time.elapsed_secs_f64();
    for sfx in wanted {
        let i = sfx as usize;
        if last.get(&i).is_some_and(|t| now - t < sfx.gap()) {
            continue;
        }
        last.insert(i, now);
        // NW_TRACE=1 names each sound as it plays (debugging aid).
        if std::env::var_os("NW_TRACE").is_some() {
            eprintln!("sound {}", sfx.name());
        }
        *count = count.wrapping_add(1);
        let speed = if sfx.varies() {
            1.0 + 0.04 * (*count as f32 * 2.4).sin()
        } else {
            1.0
        };
        commands.spawn((
            AudioPlayer::new(sounds.0[i].clone()),
            PlaybackSettings::DESPAWN
                .with_volume(Volume::Linear(sfx.level()))
                .with_speed(speed),
        ));
    }
}

fn sync_sink_mute<S: AudioSinkPlayback>(sink: &mut S, suspended: bool, suspended_changed: bool) {
    if suspended {
        if !sink.is_muted() {
            sink.mute();
        }
    } else if suspended_changed && sink.is_muted() {
        sink.unmute();
    }
}

/// The volume setting, on a curve that sounds even across its steps. While
/// suspended in the background, active sinks are muted (including any created
/// while suspended) and `GlobalVolume` is zeroed so new playback starts silent;
/// both restore on resume.
pub fn volume(
    settings: Res<Settings>,
    suspended: Res<crate::Suspended>,
    global: Option<ResMut<GlobalVolume>>,
    mut sinks: Query<&mut AudioSink>,
) {
    let suspended_changed = suspended.is_changed();
    if suspended.0 || suspended_changed {
        for mut sink in &mut sinks {
            sync_sink_mute(&mut *sink, suspended.0, suspended_changed);
        }
    }
    let Some(mut global) = global else { return };
    if settings.is_changed() || suspended_changed {
        let v = if suspended.0 {
            0.0
        } else {
            let s = f32::from(settings.volume) / 10.0;
            s * s
        };
        global.volume = Volume::Linear(v);
    }
}

/// What the listener remembers between frames.
#[derive(Default)]
pub struct Heard {
    page: Option<Page>,
    focus: usize,
    tool: Option<Tool>,
    playing: bool,
    integrity: Option<i32>,
    rev: u64,
    sapped: usize,
    /// Drones as last seen: owner and position (cells).
    drones: HashMap<u32, (PlayerId, Vec2)>,
    over: bool,
}

/// Turns what happens into sounds.
pub fn listen(
    mut s: ResMut<Session>,
    menu: Res<Menu>,
    ptr: Res<Pointer>,
    screen: Res<Screen>,
    mut q: ResMut<SoundQueue>,
    mut st: Local<Heard>,
) {
    let events = std::mem::take(&mut s.heard);

    // The menu.
    if menu.page != st.page {
        if menu.page.is_some() {
            q.push(Sfx::UiSelect);
        }
        st.page = menu.page;
        st.focus = menu.focus();
    } else if menu.focus() != st.focus {
        q.push(Sfx::UiMove);
        st.focus = menu.focus();
    }

    // The menu's backdrop is a match between AIs: none of it is heard.
    if *screen != Screen::Game {
        *st = Heard {
            page: st.page,
            focus: st.focus,
            ..Heard::default()
        };
        return;
    }
    if st.tool.is_some_and(|t| t != ptr.tool) {
        q.push(Sfx::Tool);
    }
    st.tool = Some(ptr.tool);
    // A dropped connection that comes back isn't a new match.
    let playing = matches!(s.status, Status::Playing | Status::Reconnecting);
    if playing && !st.playing {
        // A new match, perhaps straight after the last one.
        q.push(Sfx::Start);
        st.over = false;
        st.integrity = None;
        st.sapped = 0;
    }
    st.playing = playing;

    let (Some(me), Some(m)) = (s.you(), s.mirror.as_ref()) else {
        return;
    };
    let mut claimed = 0;
    let mut released = 0;
    for e in events {
        match e {
            EventView::Claimed { player, .. } if player == me => claimed += 1,
            EventView::Released { player, .. } if player == me => released += 1,
            EventView::NodeDark { x, y } => {
                let mine = m.nodes[m.point_index(x, y)].is_some_and(|n| n.owner == me);
                if mine {
                    q.push(Sfx::PowerDown);
                }
            }
            EventView::DroneLost { id } => match st.drones.get(&id) {
                Some((owner, _)) if *owner == me => q.push(Sfx::DroneLost),
                Some((_, at)) => {
                    let near = st
                        .drones
                        .values()
                        .any(|(o, p)| *o == me && p.distance(*at) < 3.0);
                    if near {
                        q.push(Sfx::Kill);
                    }
                }
                None => {}
            },
            EventView::ShardCollected { player, .. } if player == me => q.push(Sfx::Shard),
            EventView::Eliminated { player } if player == me => {
                q.push(Sfx::Lose);
                st.over = true;
            }
            EventView::Eliminated { .. } => q.push(Sfx::KnockOut),
            EventView::MatchOver { player, .. } if !st.over => {
                q.push(if player == Some(me) {
                    Sfx::Win
                } else {
                    Sfx::Lose
                });
                st.over = true;
            }
            EventView::SuddenDeath { .. } => q.push(Sfx::SuddenDeath),
            _ => {}
        }
    }
    if claimed > 0 {
        q.push(Sfx::Claim);
    } else if released > 0 {
        q.push(Sfx::Lost);
    }

    // Your core and your nodes under attack.
    if let Some(p) = m.players.get(usize::from(me)) {
        if st.integrity.is_some_and(|i| p.integrity < i) {
            q.push(Sfx::CoreAlarm);
        }
        st.integrity = Some(p.integrity);
    }
    if s.structure_rev != st.rev {
        st.rev = s.structure_rev;
        let sapped = m
            .nodes
            .iter()
            .flatten()
            .filter(|n| n.owner == me && n.sap > 0 && n.state != 2)
            .count();
        if sapped > st.sapped {
            q.push(Sfx::Alert);
        }
        st.sapped = sapped;
    }
    st.drones.clear();
    for (id, t) in &m.drones {
        let (_, x, y) = t.latest();
        let cell = Vec2::new(x as f32, y as f32) / UNIT as f32;
        st.drones.insert(*id, (t.owner, cell));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sound_is_short_clean_and_audible() {
        for s in Sfx::ALL {
            let v = s.render();
            let secs = v.len() as f32 / R;
            assert!((0.04..3.0).contains(&secs), "{} lasts {secs} s", s.name());
            let peak = v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            assert!(
                (0.85..=0.9001).contains(&peak),
                "{} peaks at {peak}",
                s.name()
            );
            assert!(v.iter().all(|x| x.is_finite()));
            // No click at the end.
            assert!(v.last().is_some_and(|x| x.abs() < 1e-3), "{}", s.name());
        }
    }

    #[test]
    fn sounds_are_the_same_every_time() {
        assert_eq!(Sfx::Launch.render(), Sfx::Launch.render());
    }

    #[test]
    fn wav_files_have_a_valid_header() {
        let b = wav(&[0.0, 0.5, -0.5, 1.0]);
        assert_eq!(&b[0..4], b"RIFF");
        assert_eq!(&b[8..16], b"WAVEfmt ");
        assert_eq!(
            u32::from_le_bytes([b[4], b[5], b[6], b[7]]) as usize,
            b.len() - 8
        );
        assert_eq!(&b[36..40], b"data");
        assert_eq!(b.len(), 44 + 8);
        assert_eq!(i16::from_le_bytes([b[46], b[47]]), 16383);
    }

    struct FakeSink {
        actual: f32,
        managed: Option<Volume>,
    }

    impl FakeSink {
        fn new(volume: f32) -> Self {
            Self {
                actual: volume,
                managed: None,
            }
        }
    }

    impl AudioSinkPlayback for FakeSink {
        fn volume(&self) -> Volume {
            self.managed.unwrap_or(Volume::Linear(self.actual))
        }
        fn set_volume(&mut self, volume: Volume) {
            if self.is_muted() {
                self.managed = Some(volume);
            } else {
                self.actual = volume.to_linear();
            }
        }
        fn speed(&self) -> f32 {
            1.0
        }
        fn set_speed(&self, _: f32) {}
        fn play(&self) {}
        fn position(&self) -> std::time::Duration {
            std::time::Duration::ZERO
        }
        fn try_seek(&self, _: std::time::Duration) -> Result<(), bevy::audio::SeekError> {
            Ok(())
        }
        fn pause(&self) {}
        fn is_paused(&self) -> bool {
            false
        }
        fn stop(&self) {}
        fn empty(&self) -> bool {
            false
        }
        fn is_muted(&self) -> bool {
            self.managed.is_some()
        }
        fn mute(&mut self) {
            self.managed = Some(self.volume());
            self.actual = 0.0;
        }
        fn unmute(&mut self) {
            if let Some(v) = self.managed.take() {
                self.actual = v.to_linear();
            }
        }
    }

    #[test]
    fn suspend_mutes_active_and_late_sinks_and_restores_on_resume() {
        let mut active = FakeSink::new(0.55);
        sync_sink_mute(&mut active, true, true);
        assert!(active.is_muted());
        assert_eq!(active.actual, 0.0);

        // A sink spawned after WillSuspend (still suspended, unchanged flag)
        // is also muted immediately.
        let mut late = FakeSink::new(0.35);
        sync_sink_mute(&mut late, true, false);
        assert!(late.is_muted());
        assert_eq!(late.actual, 0.0);

        // Resume restores each sink's intended volume.
        sync_sink_mute(&mut active, false, true);
        sync_sink_mute(&mut late, false, true);
        assert!(!active.is_muted());
        assert_eq!(active.actual, 0.55);
        assert!(!late.is_muted());
        assert_eq!(late.actual, 0.35);
    }

    #[test]
    fn play_skips_spawning_effects_while_suspended() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(Settings::default())
            .insert_resource(crate::Suspended(true))
            .insert_resource(Assets::<AudioSource>::default())
            .init_resource::<SoundQueue>()
            .add_systems(Startup, setup)
            .add_systems(Update, play);
        app.world_mut().resource_mut::<SoundQueue>().push(Sfx::Win);
        app.update();
        assert_eq!(
            app.world_mut()
                .query::<&AudioPlayer<AudioSource>>()
                .iter(app.world())
                .count(),
            0
        );

        app.world_mut().resource_mut::<crate::Suspended>().0 = false;
        app.world_mut().resource_mut::<SoundQueue>().push(Sfx::Win);
        app.update();
        assert_eq!(
            app.world_mut()
                .query::<&AudioPlayer<AudioSource>>()
                .iter(app.world())
                .count(),
            1
        );
    }
}
