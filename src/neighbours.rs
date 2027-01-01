//! "Members like this one": tag overlap, and an answer when there is no overlap.
//!
//! This is the surface D48 named: a *new* list has no previous order to regress, so the pool-level IDF weighting
//! (`overlap::Overlap::from_sets`) is on from the first row instead of waiting behind `orbital eval`. Sharing a tag
//! only two people carry is worth more than sharing one everybody carries, which is the difference between "this
//! person also lists rust" and "this person is like you".
//!
//! Two rules the shape enforces:
//!
//! 1. **Absence is a reason, not a shorter list.** A member with no tags is not similar to nobody — the question
//!    cannot be asked. `Reason::NoTags`, `Reason::NothingShared` and `Reason::Alone` are three different facts, and
//!    the page says which one it is instead of rendering an empty box that looks like a bug.
//! 2. **Determinism is the promise.** Order by overlap, ties by handle; shared tags by rarity, ties alphabetical.
//!    No random tiebreak, no clock, no visitor: twenty samples computed twice from the same data are the same
//!    answer, which `twenty_samples_are_stable_across_a_rebuild` proves by rebuilding the pool in reverse order.
//!
//! The `Option` contract from `polaris_candidates::Signal` is what makes the first rule expressible: `None` means
//! "this candidate has nothing to say about overlap", and it is not the same as "overlaps by zero".

use crate::models::MemberStat;
use crate::overlap::Overlap;

/// D74: boilerplate is not evidence. A tag that a thousand members or more carry ("performer"
/// 46,250, "instagram" 33,892, "onlyfans" 31,104) cannot tell two creators apart; before this rule the
/// sidebar on /@itstokyotime answered "shares onlyfans, instagram, performer" for every profile in
/// the nsfw vertical. The two functions that produce the list — this one and `store::similar_members`
/// — apply the same rule, and the number lives here only.
pub const BOILERPLATE_DF: i64 = 1000;

/// ...and boilerplate also requires the tag to be carried by at least one member in ten. Both
/// conditions: the absolute floor keeps a small pool from calling every tag boilerplate, and the
/// share keeps a big directory from treating "loyalfans" (2,053 of 62,317 — 3%) as everybody's tag.
/// On live today this excludes 7 tags (performer 46,250, instagram 33,892, onlyfans 31,104, amateur
/// 22,430, x 11,876, tiktok 10,807, youtube) and keeps loyalfans, throne, sextpanther, justforfans.
pub const BOILERPLATE_SHARE: f64 = 0.10;

/// Why a neighbourhood is empty — or that it is not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// There are neighbours below this one.
    Shared,
    /// The member has no tags, so there is nothing to compare.
    NoTags,
    /// The member has tags and nobody else shares any of them.
    NothingShared,
    /// There is no one else in the directory.
    Alone,
}

impl Reason {
    /// A stable machine token, for the API. The sentence is for people; a client should switch on this.
    pub fn code(self) -> &'static str {
        match self {
            Reason::Shared => "shared",
            Reason::NoTags => "no_tags",
            Reason::NothingShared => "nothing_shared",
            Reason::Alone => "alone",
        }
    }

    /// The sentence a reader sees. Never a number, never a vocabulary word: what the page can say is why the list
    /// is not there, and that is all it says.
    pub fn sentence(self) -> &'static str {
        match self {
            Reason::Shared => "",
            Reason::NoTags => "No tags yet, so there is nothing to compare with anyone.",
            Reason::NothingShared => "Nothing in common with anyone here yet.",
            Reason::Alone => "The only profile here so far.",
        }
    }
}

/// One member who shares tags with the target.
#[derive(Debug, Clone)]
pub struct Neighbour {
    pub handle: String,
    pub display_name: String,
    pub shared_tags: Vec<String>,
    pub overlap: f64,
}

/// The whole answer: who, or why nobody.
#[derive(Debug, Clone)]
pub struct Neighbourhood {
    pub reason: Reason,
    pub members: Vec<Neighbour>,
}

/// The neighbours of `target` among `members`, at most `n` of them.
///
/// `members` is the candidate pool and should include the target; it is skipped by id. Tags of the whole pool set
/// the IDF weights, so the same pair of members can overlap identically in counts and differently in meaning
/// depending on how rare their shared tags are.
pub fn similar(members: &[MemberStat], target: &MemberStat, n: usize) -> Neighbourhood {
    if target.tags.is_empty() {
        return Neighbourhood {
            reason: Reason::NoTags,
            members: Vec::new(),
        };
    }
    let others: Vec<&MemberStat> = members
        .iter()
        .filter(|m| m.id != target.id && !m.tags.is_empty())
        .collect();
    if others.is_empty() {
        return Neighbourhood {
            reason: Reason::Alone,
            members: Vec::new(),
        };
    }

    // D74: document frequency over the pool; a tag at or above the boilerplate floor is dropped
    // from both sides before the overlap is scored.
    let mut df: std::collections::HashMap<&str, i64> = std::collections::HashMap::new();
    for m in members {
        for t in &m.tags {
            *df.entry(t.as_str()).or_default() += 1;
        }
    }
    let pool = members.len().max(1) as f64;
    let evidence = |t: &String| {
        let d = df.get(t.as_str()).copied().unwrap_or(0);
        d < BOILERPLATE_DF || (d as f64) < BOILERPLATE_SHARE * pool
    };
    let target_tags: Vec<String> = target.tags.iter().filter(|t| evidence(t)).cloned().collect();
    if target_tags.is_empty() {
        return Neighbourhood {
            reason: Reason::NothingShared,
            members: Vec::new(),
        };
    }

    let ov = Overlap::from_sets(members.iter().map(|m| m.tags.as_slice()));
    let mut scored: Vec<Neighbour> = others
        .into_iter()
        .filter_map(|m| {
            let cand: Vec<String> = m.tags.iter().filter(|t| evidence(t)).cloned().collect();
            // The `Option` contract, live: `None` is "this candidate says nothing about overlap", which is a
            // filter, not a zero score. A zero score would sort as "the least similar" and pad the list.
            let overlap = ov.pair(&target_tags, &cand)?;
            if overlap <= 0.0 {
                return None;
            }
            let mut shared: Vec<String> = target_tags
                .iter()
                .filter(|t| cand.contains(t))
                .cloned()
                .collect();
            shared.sort_by(|a, b| {
                let ra = ov.rarity(a);
                let rb = ov.rarity(b);
                rb.partial_cmp(&ra)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| a.cmp(b))
            });
            Some(Neighbour {
                handle: m.handle.clone(),
                display_name: m.display_name.clone(),
                shared_tags: shared,
                overlap,
            })
        })
        .collect();

    if scored.is_empty() {
        return Neighbourhood {
            reason: Reason::NothingShared,
            members: Vec::new(),
        };
    }

    scored.sort_by(|a, b| {
        b.overlap
            .partial_cmp(&a.overlap)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.handle.cmp(&b.handle))
    });
    scored.truncate(n);
    Neighbourhood {
        reason: Reason::Shared,
        members: scored,
    }
}
