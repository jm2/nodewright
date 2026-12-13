// SPDX-License-Identifier: GPL-3.0-or-later
//! simrun [--size N] [--players P] [--seed S] [--secs T | --ticks T] [--every K]
//! Runs an AI-only match headlessly. It prints an ASCII frame every K ticks
//! (0 = only the last), then a summary and the state hash.

fn main() {
    let mut size = 16u16;
    let mut players = 2u16;
    let mut seed = 1u64;
    let mut ticks = 0u32;
    let mut secs = 600u32;
    let mut every = 0u32;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i + 1 < args.len() {
        let v = &args[i + 1];
        match args[i].as_str() {
            "--size" => size = v.parse().expect("size"),
            "--players" => players = v.parse().expect("players"),
            "--seed" => seed = v.parse().expect("seed"),
            "--ticks" => ticks = v.parse().expect("ticks"),
            "--secs" => secs = v.parse().expect("secs"),
            "--every" => every = v.parse().expect("every"),
            a => panic!("unknown argument {a}"),
        }
        i += 2;
    }
    if ticks == 0 {
        ticks = secs * sim::Ruleset::default().tick_hz;
    }
    let world = ai::run_match(size, size, players, seed, ticks, |w| {
        if every > 0 && w.tick % every == 0 {
            println!("tick {}\n{}", w.tick, sim::ascii::render(w));
        }
    });
    println!("tick {}\n{}", world.tick, sim::ascii::render(&world));
    for p in &world.players {
        println!(
            "player {}: alive={} cells={} share={}‰ energy={} shards={} integrity={}",
            p.id,
            p.alive,
            p.cells_owned,
            world.share_permille(p.id),
            p.energy / 1000,
            p.shards,
            p.integrity
        );
    }
    let hz = world.rules.tick_hz;
    println!(
        "time={}s ({} Hz) drones={} hash={:016x}",
        world.tick / hz,
        hz,
        world.drones.len(),
        world.state_hash()
    );
}
