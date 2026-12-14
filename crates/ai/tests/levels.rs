// SPDX-License-Identifier: GPL-3.0-or-later
//! AI profiles: parsing, mixing, and that the levels are in the right order.

use ai::{Level, Profile, Style};

#[test]
fn profiles_parse_in_any_order_and_case() {
    let hr = Profile {
        level: Level::Hard,
        style: Style::Raider,
    };
    assert_eq!(Profile::parse("hard-raider"), Some(hr));
    assert_eq!(Profile::parse("Raider/HARD"), Some(hr));
    assert_eq!(
        Profile::parse("easy").map(|p| (p.level, p.style)),
        Some((Level::Easy, Style::Balanced))
    );
    assert_eq!(Profile::parse("hard-sneaky"), None);
    assert_eq!(Profile::parse(&hr.name()), Some(hr));
}

#[test]
fn a_mixed_table_gets_every_style_before_repeating() {
    let four: Vec<Style> = Profile::mixed(Level::Hard, 9, 4).map(|p| p.style).collect();
    for st in Style::ALL {
        assert!(four.contains(&st), "{four:?}");
    }
    assert!(Profile::mixed(Level::Hard, 9, 6).all(|p| p.level == Level::Hard));
}

/// Head to head on a 16x16 board, both starts for each seed: how many of
/// the matches `a` wins.
fn wins(a: Profile, b: Profile, seeds: u64) -> usize {
    let rules = sim::Ruleset::default();
    let starts = sim::maps::ring_starts(16, 16, 2, rules.core_size);
    let mut won = 0;
    for seed in 1..=seeds {
        for (pa, pb, sa) in [(a, b, 0), (b, a, 1)] {
            let w = ai::run_match_with(
                rules.clone(),
                16,
                16,
                &starts,
                &[pa, pb],
                seed,
                rules.tick_hz * 1200,
                |_| {},
            );
            if w.winner() == Some(sa) {
                won += 1;
            }
        }
    }
    won
}

#[test]
fn normal_beats_easy_and_hard_beats_normal() {
    let at = |level| Profile {
        level,
        style: Style::Balanced,
    };
    // Measured over 256 matches each: 83% and 70% (docs/balance.md).
    let n = wins(at(Level::Normal), at(Level::Easy), 6);
    assert!(n >= 8, "normal won {n} of 12 against easy");
    let h = wins(at(Level::Hard), at(Level::Normal), 6);
    assert!(h >= 7, "hard won {h} of 12 against normal");
}
