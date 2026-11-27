//! Lean compares of copies in the card's memory (`VICTORY_CARD_COMPARE_EVERY=<D>`; off by default).
//!
//! A declared range of a copy is read whole by a compare at most once in `D`
//! submissions; the compares between read only its pieces found changed in
//! the last [`hot_span`] submissions ([`Lean`]). Pieces left in part that a
//! later submission's sends hash again are compared ahead of the sends
//! ([`Lean::ahead`]), so shader writes there are never absorbed into the
//! stored hash before reaching title memory.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

/// `VICTORY_CARD_COMPARE_HOT_SPAN` (90, about three frames): for how many
/// submissions after a compare found a piece changed the piece is compared
/// after every submission that declares it.
pub(super) fn hot_span() -> u64 {
    static SPAN: OnceLock<u64> = OnceLock::new();
    *SPAN.get_or_init(|| {
        std::env::var("VICTORY_CARD_COMPARE_HOT_SPAN").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(90)
    })
}

/// `VICTORY_CARD_COMPARE_EVERY=<D>` (off by default): a declared range of a
/// copy is read whole by a compare at most once in `D` submissions; the
/// compares between read only its pieces found changed in the last
/// [`hot_span`] submissions ([`Lean`]). Nothing is owed and no flight waits:
/// a shader's write to a piece nobody found changed lately reaches title
/// memory with the range's next whole compare, at most `D` submissions after
/// its own flight landed.
pub(super) fn every() -> Option<u64> {
    static EVERY: OnceLock<Option<u64>> = OnceLock::new();
    *EVERY.get_or_init(|| {
        std::env::var("VICTORY_CARD_COMPARE_EVERY").ok().and_then(|v| v.trim().parse::<u64>().ok()).filter(|&d| d > 0)
    })
}

/// With [`every`]: whether the pieces a compare left that a send is about to
/// hash again are compared first ([`Lean::ahead`]; on by default,
/// `VICTORY_CARD_COMPARE_EVERY_AHEAD=0` leaves them out, to measure what they
/// cost: shaders' writes to such pieces may then never reach title memory).
pub(super) fn ahead_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_CARD_COMPARE_EVERY_AHEAD").is_none_or(|v| v != "0"))
}

/// What [`every`] goes by: for each declared range the submission whose
/// compare last read all of it, and for each copy the pieces found changed
/// and when. A range is a copy, its first piece and its pieces: the title
/// declares the same ranges frame after frame.
///
/// And the ranges a compare left pieces of since their last whole read
/// (`cold`). A shader may have written such a piece, and its stored hash is
/// still the one from before: the range's next whole compare finds the
/// write. But the hash passes after title bytes are sent up (mode 0) store
/// the hash of what the piece holds then, the shader's bytes with it, and no
/// compare would flag them again: they would never reach title memory. So
/// before a submission's sends the pieces they hash again that lie in such a
/// range are compared first ([`Lean::ahead`]), each once until the range is
/// declared again: a few hundred pieces a frame, and nothing kept per piece
/// of a whole range.
#[derive(Default)]
pub(super) struct Lean {
    whole: HashMap<(u64, u32, u32), u64>,
    changed: HashMap<u64, HashMap<u32, u64>>,
    /// Per copy, per range left in part (first piece, pieces): its offsets
    /// in the copy and the pieces compared ahead of sends since it was last
    /// declared.
    cold: HashMap<u64, HashMap<(u32, u32), Cold>>,
    plans: u64,
}

/// A range a compare left pieces of ([`Lean`]).
struct Cold {
    from: u32,
    to: u32,
    read: HashSet<u32>,
}

/// Since the last frame-rate line ([`lean_line`]): declared ranges read
/// whole, ranges read in their hot pieces only, the pieces read of those,
/// the pieces left; pieces compared ahead of sends that hash them again
/// ([`Lean::ahead`]), of those found changed, and fetched whole for want of
/// room in the compare's results.
pub(super) static LEAN_STATS: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];

pub(super) mod lean_stat {
    pub(crate) const AHEAD: usize = 4;
    pub(crate) const AHEAD_FOUND: usize = 5;
    pub(crate) const AHEAD_UNCOMPARED: usize = 6;
}

impl Lean {
    /// What submission `number`'s compare reads of the declared range
    /// (`copy`, from piece `first`, `pieces` of them, offsets `bytes` of the
    /// copy): `None` for all of it, else each piece's yes or no. Called
    /// after [`Lean::ahead`] for the same submission's sends.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn plan(
        &mut self,
        number: u64,
        every: u64,
        span: u64,
        copy: u64,
        first: u32,
        pieces: u32,
        bytes: (u32, u32),
    ) -> Option<Vec<bool>> {
        self.plans += 1;
        if self.plans.is_multiple_of(1024) {
            self.prune(number, every);
        }
        let whole = self.whole.entry((copy, first, pieces)).or_insert(0);
        if *whole == 0 || *whole + every <= number {
            *whole = number;
            // (What changed long ago is forgotten at these.)
            if let Some(changed) = self.changed.get_mut(&copy) {
                changed.retain(|_, n| *n + 4 * span >= number);
            }
            self.settled(copy, first, pieces);
            LEAN_STATS[0].fetch_add(1, Ordering::Relaxed);
            return None;
        }
        let mut chosen = vec![false; pieces as usize];
        let mut hot = 0u64;
        if let Some(changed) = self.changed.get(&copy) {
            for (&p, &n) in changed {
                if n + span >= number && p >= first && p - first < pieces {
                    chosen[(p - first) as usize] = true;
                    hot += 1;
                }
            }
        }
        if hot < u64::from(pieces) {
            // Left in part: what this submission's shaders write there is
            // compared ahead of any send that hashes it again before the
            // range is next read whole.
            let cold = self.cold.entry(copy).or_default();
            let c = cold.entry((first, pieces)).or_insert_with(|| Cold { from: bytes.0, to: bytes.1, read: Default::default() });
            (c.from, c.to) = bytes;
            c.read.clear();
        } else {
            // Read all of it after this submission's lists, as a whole read.
            self.settled(copy, first, pieces);
        }
        LEAN_STATS[1].fetch_add(1, Ordering::Relaxed);
        LEAN_STATS[2].fetch_add(hot, Ordering::Relaxed);
        LEAN_STATS[3].fetch_add(u64::from(pieces) - hot, Ordering::Relaxed);
        Some(chosen)
    }

    /// A compare reads all of the range after this submission's lists: what
    /// earlier ones left of it is found there.
    fn settled(&mut self, copy: u64, first: u32, pieces: u32) {
        if let Some(cold) = self.cold.get_mut(&copy) {
            cold.remove(&(first, pieces));
            if cold.is_empty() {
                self.cold.remove(&copy);
            }
        }
    }

    /// Ahead of a submission's sends to `copy`, which hash its pieces in
    /// `runs` again (`[a, b)` of pieces; `None`: all of them): those of them
    /// that lie in a range a compare left in part since its last whole read,
    /// and that no compare ahead of a send has read since the range was last
    /// declared, each with the offsets of the copy those ranges take (from,
    /// to: the piece's own are the caller's to cut). They are to be compared,
    /// storing their hashes, before the sends; taken as read here.
    pub(super) fn ahead(&mut self, copy: u64, runs: Option<&[(u32, u32)]>) -> Vec<(u32, u32, u32)> {
        let Some(cold) = self.cold.get_mut(&copy) else {
            return Vec::new();
        };
        let mut out: BTreeMap<u32, (u32, u32)> = BTreeMap::new();
        for (&(first, pieces), c) in cold.iter_mut() {
            let (lo, hi) = (first, first + pieces);
            let mut take = |p: u32| {
                if c.read.insert(p) {
                    let at = out.entry(p).or_insert((c.from, c.to));
                    *at = (at.0.min(c.from), at.1.max(c.to));
                }
            };
            match runs {
                None => (lo..hi).for_each(&mut take),
                Some(runs) => {
                    for &(a, b) in runs {
                        (a.max(lo)..b.min(hi)).for_each(&mut take);
                    }
                }
            }
        }
        let out: Vec<(u32, u32, u32)> = out.into_iter().map(|(p, (from, to))| (p, from, to)).collect();
        LEAN_STATS[lean_stat::AHEAD].fetch_add(out.len() as u64, Ordering::Relaxed);
        out
    }

    /// Ranges not declared for long go, and copies with nothing found lately
    /// (their numbers are never given again; the book would only grow). A
    /// range left in part stays until it is read whole: a write there may
    /// still be on the card only.
    fn prune(&mut self, number: u64, every: u64) {
        let cold = &self.cold;
        self.whole.retain(|&(copy, first, pieces), n| {
            *n + 64 * every >= number || cold.get(&copy).is_some_and(|c| c.contains_key(&(first, pieces)))
        });
        self.changed.retain(|_, c| !c.is_empty());
    }

    /// Submission `number`'s compare found `piece` of `copy` changed.
    pub(super) fn found(&mut self, copy: u64, piece: u32, number: u64) {
        let at = self.changed.entry(copy).or_default().entry(piece).or_insert(number);
        *at = (*at).max(number);
    }
}

/// The frame-rate line's part ([`LEAN_STATS`]), if the switch is on.
pub(super) fn lean_line(frames: f64) {
    let Some(every) = every() else {
        return;
    };
    let s: Vec<f64> = LEAN_STATS.iter().map(|n| n.swap(0, Ordering::Relaxed) as f64 / frames).collect();
    tracing::info!(
        "declared ranges read whole once in {every} submissions (VICTORY_CARD_COMPARE_EVERY, hot for {} submissions) per frame: {:.1} read whole, \
         {:.1} read in their hot pieces only, {:.0} pieces read of those, {:.0} left; {:.1} pieces left so compared ahead of \
         sends that hash them again, {:.1} of them found changed, {:.1} fetched whole for want of room",
        hot_span(),
        s[0],
        s[1],
        s[2],
        s[3],
        s[lean_stat::AHEAD],
        s[lean_stat::AHEAD_FOUND],
        s[lean_stat::AHEAD_UNCOMPARED],
    );
}

#[cfg(test)]
mod tests {
    type Cells = (u64, u64);

    fn lean_model(seed: u64, every: u64, fix: bool) -> Result<u32, String> {
        const PIECES: usize = 10;
        const RANGES: [(u32, u32); 4] = [(0, 10), (2, 3), (5, 4), (8, 2)];
        let mut seed = seed | 1;
        let mut rand = move |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        let mut lean = super::Lean::default();
        let (mut card, mut stored, mut held, mut title) = ([(0u64, 0u64); PIECES], [(0, 0); PIECES], [(0, 0); PIECES], [(0, 0); PIECES]);
        let compare = |pieces: &[u32], card: &[Cells; PIECES], stored: &mut [Cells; PIECES]| -> Vec<u32> {
            let flagged = pieces.iter().copied().filter(|&p| card[p as usize] != stored[p as usize]).collect();
            for &p in pieces {
                stored[p as usize] = card[p as usize];
            }
            flagged
        };
        let mut version = 0u64;
        let mut dirty: Vec<u32> = Vec::new();
        let mut writes: Vec<(u32, u64, u64)> = Vec::new();
        let mut line: std::collections::VecDeque<(u64, Vec<u32>, Vec<(u32, u32)>)> = Default::default();
        let mut landings = 0;
        let mut land = |line: &mut std::collections::VecDeque<(u64, Vec<u32>, Vec<(u32, u32)>)>,
                        card: &[Cells; PIECES],
                        held: &mut [Cells; PIECES],
                        title: &mut [Cells; PIECES],
                        lean: &mut super::Lean,
                        writes: &[(u32, u64, u64)]|
         -> Result<(), String> {
            while let Some((flight, flagged, wholes)) = line.pop_front() {
                for &p in &flagged {
                    let p = p as usize;
                    if card[p].0 != held[p].0 {
                        (title[p].0, held[p].0) = (card[p].0, card[p].0);
                    }
                    lean.found(1, p as u32, flight);
                }
                for &(first, pieces) in &wholes {
                    let late = writes
                        .iter()
                        .find(|&&(p, v, by)| by <= flight && first <= p && p < first + pieces && title[p as usize].0 < v);
                    if let Some((p, v, by)) = late {
                        return Err(format!(
                            "flight {flight} read piece {first}+{pieces} whole and landed, flight {by}'s write {v} of piece {p} is not in title memory"
                        ));
                    }
                }
                landings += 1;
            }
            Ok(())
        };
        let mut number = 0u64;
        for _ in 0..600 {
            number += 1;
            if rand(3) != 0 {
                let p = rand(PIECES as u64) as u32;
                version += 1;
                (title[p as usize].1, held[p as usize].1) = (version, version);
                if !dirty.contains(&p) {
                    dirty.push(p);
                }
            }
            let mut flagged = Vec::new();
            if fix && !dirty.is_empty() {
                let runs: Vec<(u32, u32)> = dirty.iter().map(|&p| (p, p + 1)).collect();
                let ahead: Vec<u32> = lean.ahead(1, Some(&runs)).into_iter().map(|a| a.0).collect();
                flagged.extend(compare(&ahead, &card, &mut stored));
            }
            for p in dirty.drain(..).map(|p| p as usize) {
                card[p].1 = held[p].1;
                stored[p] = card[p];
            }
            let mut ranges: Vec<(u32, u32)> = (0..1 + rand(2)).map(|_| RANGES[rand(RANGES.len() as u64) as usize]).collect();
            ranges.dedup();
            let mut read: Vec<u32> = Vec::new();
            let mut wholes = Vec::new();
            for &(first, pieces) in &ranges {
                let bytes = (first * 65536, (first + pieces) * 65536);
                match lean.plan(number, every, 6, 1, first, pieces, bytes) {
                    None => {
                        read.extend(first..first + pieces);
                        wholes.push((first, pieces));
                    }
                    Some(chosen) => read.extend((first..first + pieces).zip(chosen).filter(|(_, c)| *c).map(|(p, _)| p)),
                }
            }
            read.sort_unstable();
            read.dedup();
            for &(first, pieces) in &ranges {
                for p in first..first + pieces {
                    if rand(4) == 0 {
                        version += 1;
                        card[p as usize].0 = version;
                        writes.push((p, version, number));
                    }
                }
            }
            flagged.extend(compare(&read, &card, &mut stored));
            line.push_back((number, flagged, wholes));
            if rand(3) == 0 {
                land(&mut line, &card, &mut held, &mut title, &mut lean, &writes)?;
            }
        }
        for _ in 0..2 {
            number += every;
            let mut read = Vec::new();
            let mut wholes = Vec::new();
            for &(first, pieces) in &RANGES {
                if lean.plan(number, every, 6, 1, first, pieces, (first * 65536, (first + pieces) * 65536)).is_none() {
                    read.extend(first..first + pieces);
                    wholes.push((first, pieces));
                }
            }
            read.sort_unstable();
            read.dedup();
            let flagged = compare(&read, &card, &mut stored);
            line.push_back((number, flagged, wholes));
            land(&mut line, &card, &mut held, &mut title, &mut lean, &writes)?;
        }
        if let Some(p) = (0..PIECES).find(|&p| title[p].0 != card[p].0) {
            return Err(format!("at the end piece {p} holds the shaders' {} on the card and {} in title memory", card[p].0, title[p].0));
        }
        Ok(landings)
    }

    #[test]
    fn no_write_is_lost_to_a_send_with_ranges_read_whole_once_in_so_many() {
        let seeds = [0x9e37_79b9_7f4a_7c15u64, 0x2545_f491_4f6c_dd1d, 0xd1b5_4a32_d192_ed03, 7, 12345, 99, 31337];
        for every in [1u64, 2, 3, 5, 8, 30] {
            for &seed in &seeds {
                let landed = lean_model(seed, every, true);
                assert!(landed.as_ref().is_ok_and(|&n| n > 100), "every {every}, seed {seed}: {landed:?}");
            }
        }
        let caught = seeds.iter().any(|&seed| [2u64, 3, 5, 8, 30].iter().any(|&every| lean_model(seed, every, false).is_err()));
        assert!(caught, "the model sees a write lost to a send without the compares ahead of it");
    }

    #[test]
    fn pieces_left_by_a_compare_are_compared_ahead_of_a_send_once() {
        let mut lean = super::Lean::default();
        assert_eq!(lean.plan(1, 30, 90, 7, 10, 8, (100, 900)), None);
        assert!(lean.ahead(7, Some(&[(0, 100)])).is_empty(), "read whole after its lists");
        assert_eq!(lean.plan(2, 30, 90, 7, 10, 8, (100, 900)), Some(vec![false; 8]));
        assert!(lean.ahead(8, None).is_empty(), "another copy");
        assert_eq!(lean.ahead(7, Some(&[(0, 11), (12, 14), (17, 40)])), vec![(10, 100, 900), (12, 100, 900), (13, 100, 900), (17, 100, 900)]);
        assert!(lean.ahead(7, Some(&[(10, 11)])).is_empty(), "compared already");
        assert_eq!(lean.plan(3, 30, 90, 7, 10, 8, (100, 900)), Some(vec![false; 8]));
        assert_eq!(lean.ahead(7, Some(&[(10, 11)])), vec![(10, 100, 900)]);
        assert_eq!(lean.plan(3, 30, 90, 7, 12, 2, (2000, 3000)), None);
        assert_eq!(lean.plan(4, 30, 90, 7, 12, 2, (2000, 3000)), Some(vec![false; 2]));
        assert_eq!(lean.ahead(7, Some(&[(12, 13)])), vec![(12, 100, 3000)]);
        lean.found(7, 12, 4);
        lean.found(7, 13, 4);
        assert_eq!(lean.plan(5, 30, 90, 7, 12, 2, (2000, 3000)), Some(vec![true; 2]));
        assert_eq!(lean.ahead(7, Some(&[(13, 14)])), vec![(13, 100, 900)]);
        assert_eq!(lean.plan(32, 30, 90, 7, 10, 8, (100, 900)), None);
        assert!(lean.ahead(7, None).is_empty());
    }
}
