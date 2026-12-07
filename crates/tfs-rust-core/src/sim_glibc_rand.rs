//! Per-world glibc `rand()` stream (exact TYPE_3 port) — live combat/AI and headless sim share one generator.
//!
//! C++ reference: `utils.cc` `random`; `crskill.cc` `TSkillProbe::ProbeValue`;
//! `crcombat.cc` `GetArmorStrength`; `chase_kite_scenario.cc` `srand(TFS_SIM_SEED)` (seeded by the
//! harness via [`crate::game_world::GameWorld::seed_parity_rng`], never from env inside this module).

use std::cell::Cell;

use tfs_rust_common::enums::Direction;

/// glibc TYPE_3 additive-feedback degree (`random_r.c` `DEG_3`).
const DEG: usize = 31;
/// glibc TYPE_3 separation (`random_r.c` `SEP_3`).
const SEP: usize = 3;

/// Per-world glibc `rand()` state — isolates parallel tests (audit Finding 8/15).
/// Always compiled: used as `GameWorld::parity_rng` for the 772 beat-driven loop.
///
/// Exact port of glibc's default `rand()` (`stdlib/random_r.c`, `TYPE_3`, `RAND_MAX` = 2^31 − 1),
/// which the decompile's `utils.cc` `random` and every bare `rand()` call draw from. Same seed ⇒
/// same draws as the C++ server.
#[derive(Debug, Clone)]
pub struct GlibcRngState {
    table: Cell<[i32; DEG]>,
    front: Cell<usize>,
    rear: Cell<usize>,
    draws: Cell<u64>,
}

impl Default for GlibcRngState {
    fn default() -> Self {
        Self::seed(1)
    }
}

impl GlibcRngState {
    /// Mirrors glibc `srand(seed)` (`srandom_r`): Park–Miller fill, then 310 discarded draws.
    pub fn seed(seed: u32) -> Self {
        let mut table = [0i32; DEG];
        // glibc: `if (seed == 0) seed = 1;` then the state holds the seed as a signed word.
        let mut word = if seed == 0 { 1i32 } else { seed as i32 };
        table[0] = word;
        for slot in table.iter_mut().skip(1) {
            // `word = 16807 * hi ...` — Schrage's method for `(16807 * word) % 2147483647`.
            let hi = word / 127_773;
            let lo = word % 127_773;
            word = 16_807i32
                .wrapping_mul(lo)
                .wrapping_sub(2_836i32.wrapping_mul(hi));
            if word < 0 {
                word = word.wrapping_add(2_147_483_647);
            }
            *slot = word;
        }
        let state = Self {
            table: Cell::new(table),
            front: Cell::new(SEP),
            rear: Cell::new(0),
            draws: Cell::new(0),
        };
        for _ in 0..(DEG * 10) {
            state.next_word();
        }
        state.draws.set(0);
        state
    }

    pub fn draw_count(&self) -> u64 {
        self.draws.get()
    }

    /// One `random_r` step: `*fptr += *rptr; result = (uint32)*fptr >> 1`.
    fn next_word(&self) -> i32 {
        let mut table = self.table.get();
        let front = self.front.get();
        let rear = self.rear.get();
        let val = table[front].wrapping_add(table[rear]);
        table[front] = val;
        self.table.set(table);
        self.front.set((front + 1) % DEG);
        self.rear.set((rear + 1) % DEG);
        ((val as u32) >> 1) as i32
    }

    /// One glibc `rand()` draw in `0..=RAND_MAX` (2^31 − 1).
    pub fn rand(&self) -> i32 {
        self.draws.set(self.draws.get().saturating_add(1));
        let value = self.next_word();
        crate::parity_trace::rng(value);
        value
    }

    pub fn random(&self, min: i32, max: i32) -> i32 {
        let range = max - min + 1;
        if range <= 0 {
            return min;
        }
        min + (self.rand() % range)
    }

    pub fn rand_mod(&self, modulus: u32) -> u32 {
        debug_assert!(modulus > 0);
        let m = modulus as i32;
        (self.rand() % m) as u32
    }

    /// `ProbeValue` factor — `((rand()%M)+(rand()%M))/2` with `M = random_max+1`
    /// (`crskill.cc:543`; `random_max=99` → `% 100`).
    pub fn probe_random_factor(&self, random_max: i32) -> i32 {
        let m = (random_max.max(0) + 1) as u32;
        let a = self.rand_mod(m) as i32;
        let b = self.rand_mod(m) as i32;
        (a + b) / 2
    }

    /// Armor extra term — `rand() % (Armor/2)` (`crcombat.cc:304`).
    pub fn armor_rand_extra(&self, half: i32) -> i32 {
        self.rand_mod(half.max(1) as u32) as i32
    }

    /// Forward Fisher-Yates shuffle matching C++ `RandomShuffle`.
    pub fn random_shuffle<T>(&self, buf: &mut [T]) {
        let size = buf.len();
        if size < 2 {
            return;
        }
        let max = (size - 1) as i32;
        for min in 0..max {
            let swap = self.random(min, max) as usize;
            if swap != min as usize {
                buf.swap(min as usize, swap);
            }
        }
    }
}

/// Attribute the next glibc draw(s) to `site`. No-op until Phase 2 `target = "chase"` tracing.
pub struct SimRngTraceSiteGuard;

pub fn sim_rng_trace_site(site: &'static str) -> SimRngTraceSiteGuard {
    let _ = site;
    SimRngTraceSiteGuard
}

/// C++ dance sidestep order — `crnonpl.cc:2814-2819` (`rand()%5` → W,E,N,S,hold).
/// Always compiled: used by monster AI dance step selection.
pub const DANCE_DIR_ORDER: [Option<Direction>; 5] = [
    Some(Direction::West),
    Some(Direction::East),
    Some(Direction::North),
    Some(Direction::South),
    None,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dance_dir_order_n_s_matches_cpp_dest_y() {
        use tfs_rust_common::Position;
        let pos = Position::new(32361, 32290, 7);
        // C++ `crnonpl.cc:2817-2818` — case 2 `DestY-=1` (North), case 3 `DestY+=1` (South).
        assert_eq!(
            pos.offset(DANCE_DIR_ORDER[2].unwrap()),
            Position::new(32361, 32289, 7)
        );
        assert_eq!(
            pos.offset(DANCE_DIR_ORDER[3].unwrap()),
            Position::new(32361, 32291, 7)
        );
    }

    #[test]
    fn matches_host_glibc_rand_for_known_seeds() {
        // Reference values from glibc `srand(seed); rand();` (x86-64, glibc 2.39).
        let rng = GlibcRngState::seed(42);
        assert_eq!(rng.rand(), 71_876_166);
        assert_eq!(rng.rand(), 708_592_740);
        assert_eq!(rng.rand(), 1_483_128_881);
        assert_eq!(rng.draw_count(), 3);
        let one = GlibcRngState::seed(1);
        assert_eq!(one.rand(), 1_804_289_383);
        assert_eq!(one.rand(), 846_930_886);
        let zero = GlibcRngState::seed(0);
        assert_eq!(zero.rand(), 1_804_289_383, "glibc treats seed 0 as 1");
    }

    #[test]
    fn random_reaches_ranges_above_32768() {
        let rng = GlibcRngState::seed(772);
        let high = (0..64).map(|_| rng.random(0, 99_999)).max().unwrap_or(0);
        assert!(
            high > 32_768,
            "RAND_MAX is 2^31-1, so wide ranges are fully covered"
        );
    }

    #[test]
    fn random_stays_in_range() {
        let rng = GlibcRngState::seed(772);
        for _ in 0..8 {
            let v = rng.random(0, 99);
            assert!((0..=99).contains(&v));
        }
    }

    #[test]
    fn random_shuffle_is_permutation() {
        let rng = GlibcRngState::seed(772);
        let mut a = [0u8, 1, 2, 3, 4, 5, 6, 7];
        rng.random_shuffle(&mut a);
        let mut sorted = a;
        sorted.sort();
        assert_eq!(
            sorted,
            [0, 1, 2, 3, 4, 5, 6, 7],
            "forward Fisher-Yates must produce a permutation"
        );

        let mut one = [9u8];
        rng.random_shuffle(&mut one);
        assert_eq!(one, [9]);
        let mut empty: [u8; 0] = [];
        rng.random_shuffle(&mut empty);
    }
}
