// SPDX-License-Identifier: GPL-3.0-or-later
//! Player settings and the last match setup, kept between runs in a small
//! `key = value` text file in the platform's config folder.

use std::path::PathBuf;

use bevy::prelude::*;

/// How a match is won, as offered in the menu. Each maps to a
/// [`sim::WinRules`] preset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Victory {
    LastStanding,
    Dominion,
    Timed,
    Endless,
}

impl Victory {
    pub const ALL: [Victory; 4] = [
        Victory::LastStanding,
        Victory::Dominion,
        Victory::Timed,
        Victory::Endless,
    ];

    pub fn rules(self) -> sim::WinRules {
        match self {
            Victory::LastStanding => sim::WinRules::LAST_STANDING,
            Victory::Dominion => sim::WinRules::DOMINION,
            Victory::Timed => sim::WinRules::TIMED,
            Victory::Endless => sim::WinRules::ENDLESS,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Victory::LastStanding => "Last core standing",
            Victory::Dominion => "Dominion",
            Victory::Timed => "Timed",
            Victory::Endless => "No time limit",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Victory::LastStanding => "last",
            Victory::Dominion => "dominion",
            Victory::Timed => "timed",
            Victory::Endless => "endless",
        }
    }

    /// One or two sentences for the menu, built from the actual numbers.
    pub fn describe(self) -> String {
        let w = self.rules();
        let mins = |ms: u32| {
            let s = ms / 1000;
            if s.is_multiple_of(60) {
                format!("{} min", s / 60)
            } else {
                format!("{s} s")
            }
        };
        let stall = if w.stall_ms > 0 {
            format!(
                " If nobody is knocked out or gains ground for {}, {} of sudden death follow; then the largest territory wins.",
                mins(w.stall_ms),
                mins(w.sudden_death_ms)
            )
        } else {
            String::new()
        };
        match self {
            Victory::LastStanding => format!("Knock out every rival core.{stall}"),
            Victory::Dominion => format!(
                "Hold {}% of the board for {}, or be the last core standing.{stall}",
                w.dominion_permille / 10,
                mins(w.dominion_hold_ms)
            ),
            Victory::Timed => format!(
                "The largest territory after {} wins, unless one core is left standing first.",
                mins(w.time_limit_ms)
            ),
            Victory::Endless => {
                "Only the last core standing wins. No stalemate breaker: matches can run long."
                    .to_string()
            }
        }
    }
}

#[derive(Resource, Clone, Debug, PartialEq)]
pub struct Settings {
    pub name: String,
    pub shadows: bool,
    pub bloom: bool,
    pub msaa: bool,
    pub vsync: bool,
    pub fullscreen: bool,
    /// Sound volume, 0 (off) to 10.
    pub volume: u8,
    /// Skirmish: AI opponents.
    pub opponents: usize,
    /// Board edge in cells (skirmish and hosting).
    pub size: u16,
    pub victory: Victory,
    /// How well AI players play (skirmish and hosting).
    pub level: ai::Level,
    /// Hosting: human seats (including this player) and AI seats.
    pub humans: usize,
    pub host_ais: usize,
    /// The last address typed on the join page.
    pub address: String,
}

pub const BOARD_SIZES: [u16; 10] = [12, 16, 20, 24, 32, 40, 48, 64, 96, 128];
pub const NAME_MAX: usize = 20;

impl Default for Settings {
    fn default() -> Self {
        Settings {
            // Not the account's user name: the name is shown to everyone in
            // a game, and a host's is advertised on the LAN ("Player's game").
            name: "Player".into(),
            shadows: true,
            bloom: true,
            msaa: true,
            vsync: true,
            fullscreen: false,
            volume: 7,
            opponents: 3,
            size: 24,
            victory: Victory::LastStanding,
            level: ai::Level::Normal,
            humans: 2,
            host_ais: 0,
            address: String::new(),
        }
    }
}

/// Where settings live. `NODEWRIGHT_CONFIG` names a folder to use instead
/// (tests, portable installs).
fn path() -> Option<PathBuf> {
    let env = |k: &str| {
        std::env::var_os(k)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let dir = if let Some(d) = env("NODEWRIGHT_CONFIG") {
        d
    } else if cfg!(target_os = "android") {
        android_data()?
    } else if cfg!(windows) {
        env("APPDATA")?.join("Nodewright")
    } else if cfg!(target_os = "macos") {
        env("HOME")?.join("Library/Application Support/Nodewright")
    } else {
        env("XDG_CONFIG_HOME")
            .or_else(|| env("HOME").map(|h| h.join(".config")))?
            .join("nodewright")
    };
    Some(dir.join("settings.txt"))
}

/// The app's private folder on Android.
#[cfg(target_os = "android")]
fn android_data() -> Option<PathBuf> {
    bevy::android::ANDROID_APP.get()?.internal_data_path()
}

#[cfg(not(target_os = "android"))]
fn android_data() -> Option<PathBuf> {
    None
}

impl Settings {
    /// The saved settings, or the defaults for anything missing or unreadable.
    pub fn load() -> Settings {
        let text = path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .unwrap_or_default();
        Settings::parse(&text)
    }

    pub fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let (k, v) = (k.trim(), v.trim());
            let flag = v == "true";
            match k {
                "name" if !v.is_empty() => s.name = v.chars().take(NAME_MAX).collect(),
                "shadows" => s.shadows = flag,
                "bloom" => s.bloom = flag,
                "msaa" => s.msaa = flag,
                "vsync" => s.vsync = flag,
                "fullscreen" => s.fullscreen = flag,
                "volume" => s.volume = v.parse().unwrap_or(s.volume).min(10),
                "opponents" => s.opponents = v.parse().unwrap_or(s.opponents).clamp(1, 15),
                "size" => {
                    s.size = v
                        .parse()
                        .ok()
                        .filter(|n| BOARD_SIZES.contains(n))
                        .unwrap_or(s.size)
                }
                "victory" => {
                    s.victory = Victory::ALL
                        .into_iter()
                        .find(|m| m.key() == v)
                        .unwrap_or(s.victory)
                }
                "difficulty" => {
                    s.level = ai::Level::ALL
                        .into_iter()
                        .find(|l| l.name().eq_ignore_ascii_case(v))
                        .unwrap_or(s.level)
                }
                "humans" => s.humans = v.parse().unwrap_or(s.humans).clamp(2, 16),
                "host_ais" => s.host_ais = v.parse().unwrap_or(s.host_ais).min(14),
                "address" => s.address = v.chars().take(64).collect(),
                _ => {}
            }
        }
        s
    }

    pub fn to_text(&self) -> String {
        format!(
            "# Nodewright settings\nname = {}\nshadows = {}\nbloom = {}\nmsaa = {}\nvsync = {}\nfullscreen = {}\nvolume = {}\nopponents = {}\nsize = {}\nvictory = {}\ndifficulty = {}\nhumans = {}\nhost_ais = {}\naddress = {}\n",
            self.name,
            self.shadows,
            self.bloom,
            self.msaa,
            self.vsync,
            self.fullscreen,
            self.volume,
            self.opponents,
            self.size,
            self.victory.key(),
            self.level.name().to_ascii_lowercase(),
            self.humans,
            self.host_ais,
            self.address
        )
    }

    /// Save, replacing the file in one step. Errors are reported, not fatal.
    pub fn save(&self) {
        let Some(p) = path() else { return };
        let write = || -> std::io::Result<()> {
            if let Some(dir) = p.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let tmp = p.with_extension("txt.new");
            std::fs::write(&tmp, self.to_text())?;
            std::fs::rename(&tmp, &p)
        };
        if let Err(e) = write() {
            warn!("couldn't save settings to {}: {e}", p.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_a_round_trip_and_bad_values_fall_back() {
        let s = Settings {
            name: "Ada".into(),
            shadows: false,
            msaa: false,
            volume: 3,
            opponents: 7,
            size: 48,
            victory: Victory::Dominion,
            level: ai::Level::Hard,
            humans: 4,
            host_ais: 2,
            address: "192.168.1.20:47420".into(),
            ..Settings::default()
        };
        assert_eq!(Settings::parse(&s.to_text()), s);
        let odd =
            Settings::parse("size = 13\nopponents = 99\nvictory = nope\nname =\nvolume = 40\n");
        let d = Settings::default();
        assert_eq!(
            (odd.size, odd.opponents, odd.victory, odd.name, odd.volume),
            (d.size, 15, d.victory, d.name, 10)
        );
    }
}
