//! Seeded shuffling used by the queue: deterministic for a given seed, so it is testable.
use std::collections::{BinaryHeap, HashMap, VecDeque};

use super::QueueEntry;

/// A random seed for shuffling.
pub fn fresh_seed() -> u64 {
    let id = uuid::Uuid::new_v4().as_u128();
    (id as u64) ^ ((id >> 64) as u64)
}

/// splitmix64: tiny, fast, good enough for shuffling, and deterministic.
fn next_random(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Fisher–Yates, then separate equal neighbours and keep `avoid_first` off the front.
pub(super) fn shuffled(
    mut items: Vec<QueueEntry>,
    state: &mut u64,
    avoid_first: Option<&str>,
) -> Vec<QueueEntry> {
    for i in (1..items.len()).rev() {
        let j = (next_random(state) % (i as u64 + 1)) as usize;
        items.swap(i, j);
    }
    if let Some(avoid) = avoid_first {
        if items.first().is_some_and(|e| e.track.id == avoid) {
            if let Some(j) = items.iter().position(|e| e.track.id != avoid) {
                items.swap(0, j);
            }
        }
    }
    separate_duplicates(&mut items, avoid_first, state);
    items
}

/// Reorder shuffled entries so equal tracks are not neighbors whenever the queue allows it.
/// Greedily choosing the largest remaining group avoids dead ends when a track is duplicated.
fn separate_duplicates(items: &mut [QueueEntry], avoid_first: Option<&str>, state: &mut u64) {
    let mut groups: Vec<(String, VecDeque<QueueEntry>)> = Vec::new();
    let mut group_indices = HashMap::<String, usize>::new();
    for entry in items.iter().cloned() {
        let id = entry.track.id.to_string();
        let index = if let Some(index) = group_indices.get(&id) {
            *index
        } else {
            let index = groups.len();
            groups.push((id.clone(), VecDeque::new()));
            group_indices.insert(id, index);
            index
        };
        groups[index].1.push_back(entry);
    }

    let mut remaining = BinaryHeap::<(usize, u64, usize)>::new();
    for (index, (_, entries)) in groups.iter().enumerate() {
        remaining.push((entries.len(), next_random(state), index));
    }
    let mut previous = avoid_first.and_then(|id| group_indices.get(id).copied());
    let mut arranged = Vec::with_capacity(items.len());

    while !remaining.is_empty() {
        let mut blocked = None;
        let chosen = loop {
            let Some(candidate @ (_, _, index)) = remaining.pop() else {
                break blocked.take();
            };
            if Some(index) == previous {
                blocked = Some(candidate);
            } else {
                break Some(candidate);
            }
        };
        let Some((count, _, index)) = chosen else {
            break;
        };
        if let Some(candidate) = blocked {
            remaining.push(candidate);
        }
        arranged.push(groups[index].1.pop_front().expect("group count is nonzero"));
        previous = Some(index);
        if count > 1 {
            remaining.push((count - 1, next_random(state), index));
        }
    }

    items.clone_from_slice(&arranged);
}
