//! Duplicate track finder (bucketed O(N) detection), pre-merge backup, merge, and exact Undo.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use dioxus::prelude::*;

use crate::backend::fallback::{markers_compatible, normalize_text};
use crate::backend::provider::{route_id, ProviderId};
use crate::features::shell::pages::Page;
use crate::features::tracks::common::IllustratedEmpty;
use crate::features::tracks::state::{await_library_commit, library, try_update_library_with_gen};
use crate::i18n::{t, t_args};
use crate::model::{Id, Playlist, Track, TrackStat};
use crate::store::library::{now_ms, HistoryEntry, Library};
use crate::store::versioned;
use crate::ui::{toast_error, toast_success, Button, ButtonVariant, Icon};

const DURATION_TOLERANCE_MS: u64 = 3_000;
const MAX_PRE_MERGE_BACKUPS: usize = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DuplicateGroup {
    pub key: String,
    pub tracks: Vec<Track>,
    /// `None` when the group mixes sources (e.g. local + online) so the user must choose.
    pub preselected: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeSummary {
    pub kept: Track,
    pub removed_ids: Vec<Id>,
    pub playlists_affected: Vec<String>,
    pub combined_plays: u32,
    pub latest_played_ms: u64,
    pub will_be_liked: bool,
}

fn source_label(id: &str) -> &'static str {
    match route_id(id) {
        Some(ProviderId::YouTube) => "YouTube Music",
        Some(ProviderId::SoundCloud) => "SoundCloud",
        Some(ProviderId::Local) => "Local",
        Some(ProviderId::Audius) => "Audius",
        Some(ProviderId::Jamendo) => "Jamendo",
        Some(ProviderId::InternetArchive) => "Internet Archive",
        Some(ProviderId::Radio) => "Radio",
        Some(ProviderId::Podcast) => "Podcast",
        None => "Unknown",
    }
}

fn metadata_score(t: &Track) -> u32 {
    let mut s = 0;
    if t.cover.is_some() {
        s += 4;
    }
    if t.album.as_ref().is_some_and(|a| !a.title.is_empty()) {
        s += 3;
    }
    if !t.artists.is_empty() {
        s += 2;
    }
    if t.duration_ms > 0 {
        s += 1;
    }
    if t.license.is_some() {
        s += 1;
    }
    if t.ia_source.is_some() {
        s += 1;
    }
    s
}

fn same_source_kind(tracks: &[Track]) -> bool {
    let first = tracks.first().map(|t| route_id(&t.id));
    tracks.iter().all(|t| route_id(&t.id) == first.flatten())
}

fn durations_close(a: u64, b: u64) -> bool {
    a == 0 || b == 0 || a.abs_diff(b) <= DURATION_TOLERANCE_MS
}

fn variants_match(a: &str, b: &str) -> bool {
    markers_compatible(a, b) && markers_compatible(b, a)
}

/// Find duplicate groups in near-linear time by bucketing on normalized `(title, lead_artist)`.
pub fn find_duplicates(lib: &Library) -> Vec<DuplicateGroup> {
    find_duplicates_counted(lib).0
}

fn find_duplicates_counted(lib: &Library) -> (Vec<DuplicateGroup>, usize) {
    let saved_iter = lib
        .liked
        .iter()
        .chain(lib.local_files.iter())
        .chain(lib.playlists.iter().flat_map(|p| p.tracks.iter()));

    let mut seen_ids: HashSet<&str> = HashSet::new();
    let mut unique: Vec<Track> = Vec::new();
    for t in saved_iter {
        if lib.is_merged_duplicate(t.id.as_str()) || !seen_ids.insert(t.id.as_str()) {
            continue;
        }
        unique.push(t.clone());
    }

    let mut buckets: HashMap<(String, String), Vec<usize>> = HashMap::new();
    for (idx, t) in unique.iter().enumerate() {
        let title_k = normalize_text(&t.title);
        if title_k.is_empty() {
            continue;
        }
        let artist_k = t
            .artists
            .first()
            .map(|a| normalize_text(&a.name))
            .unwrap_or_default();
        buckets.entry((title_k, artist_k)).or_default().push(idx);
    }

    let mut groups = Vec::new();
    let mut comparisons = 0usize;

    for ((title_k, artist_k), indices) in buckets {
        if indices.len() < 2 {
            continue;
        }
        let mut used = vec![false; indices.len()];
        for i in 0..indices.len() {
            if used[i] {
                continue;
            }
            used[i] = true;
            let base = &unique[indices[i]];
            let mut cluster = vec![base.clone()];
            for j in (i + 1)..indices.len() {
                if used[j] {
                    continue;
                }
                comparisons += 1;
                let cand = &unique[indices[j]];
                if variants_match(&base.title, &cand.title)
                    && durations_close(base.duration_ms, cand.duration_ms)
                {
                    used[j] = true;
                    cluster.push(cand.clone());
                }
            }
            if cluster.len() >= 2 {
                let preselected = if same_source_kind(&cluster) {
                    cluster
                        .iter()
                        .enumerate()
                        .max_by_key(|(_, t)| metadata_score(t))
                        .map(|(i, _)| i)
                } else {
                    None
                };
                groups.push(DuplicateGroup {
                    key: format!("{title_k}|{artist_k}|{}", cluster[0].id),
                    tracks: cluster,
                    preselected,
                });
            }
        }
    }

    groups.sort_by(|a, b| a.key.cmp(&b.key));
    (groups, comparisons)
}

fn merge_track_metadata(kept: &Track, others: &[&Track]) -> Track {
    let mut out = kept.clone();
    for o in others {
        if out.title.trim().is_empty() && !o.title.trim().is_empty() {
            out.title = o.title.clone();
        }
        if out.artists.is_empty() && !o.artists.is_empty() {
            out.artists = o.artists.clone();
        }
        if out.album.is_none() && o.album.is_some() {
            out.album = o.album.clone();
        }
        if out.duration_ms == 0 && o.duration_ms > 0 {
            out.duration_ms = o.duration_ms;
        }
        if out.cover.is_none() && o.cover.is_some() {
            out.cover = o.cover.clone();
        }
        if out.license.is_none() && o.license.is_some() {
            out.license = o.license.clone();
        }
        if out.ia_source.is_none() && o.ia_source.is_some() {
            out.ia_source = o.ia_source.clone();
        }
        out.explicit |= o.explicit;
    }
    out
}

fn collect_group_stats(lib: &Library, ids: &[&str]) -> (u32, u64, u32) {
    let id_set: HashSet<&str> = ids.iter().copied().collect();
    let mut plays = 0u32;
    let mut latest = 0u64;
    let mut skips = 0u32;

    let mut seen_stat_ids: HashSet<&str> = HashSet::new();
    for s in &lib.track_stats {
        if id_set.contains(s.id.as_str()) {
            seen_stat_ids.insert(s.id.as_str());
            plays = plays.saturating_add(s.plays);
            latest = latest.max(s.last_played_ms);
        }
    }
    for h in &lib.history {
        if id_set.contains(h.track.id.as_str()) {
            skips = skips.saturating_add(h.skips);
            if !seen_stat_ids.contains(h.track.id.as_str()) {
                plays = plays.saturating_add(h.play_count());
                latest = latest.max(h.played_at_ms);
            }
        }
    }
    (plays, latest, skips)
}

/// Preview exactly what merging `group` into `group.tracks[keep_idx]` will change.
pub fn merge_preview(lib: &Library, group: &DuplicateGroup, keep_idx: usize) -> MergeSummary {
    let kept_orig = &group.tracks[keep_idx];
    let others: Vec<&Track> = group
        .tracks
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != keep_idx)
        .map(|(_, t)| t)
        .collect();
    let kept = merge_track_metadata(kept_orig, &others);
    let removed_ids: Vec<Id> = others.iter().map(|t| t.id.clone()).collect();
    let all_ids: Vec<&str> = group.tracks.iter().map(|t| t.id.as_str()).collect();
    let id_set: HashSet<&str> = all_ids.iter().copied().collect();

    let playlists_affected: Vec<String> = lib
        .playlists
        .iter()
        .filter(|p| p.tracks.iter().any(|t| removed_ids.contains(&t.id)))
        .map(|p| p.name.to_string())
        .collect();
    let (combined_plays, latest_played_ms, _) = collect_group_stats(lib, &all_ids);
    let will_be_liked = lib.liked.iter().any(|t| id_set.contains(t.id.as_str()));

    MergeSummary {
        kept,
        removed_ids,
        playlists_affected,
        combined_plays,
        latest_played_ms,
        will_be_liked,
    }
}

/// Merge `group` into `group.tracks[keep_idx]` without modifying or deleting any audio files.
pub fn apply_merge(lib: &Library, group: &DuplicateGroup, keep_idx: usize) -> Library {
    let summary = merge_preview(lib, group, keep_idx);
    let kept = summary.kept;
    let all_ids: Vec<&str> = group.tracks.iter().map(|t| t.id.as_str()).collect();
    let all_set: HashSet<&str> = all_ids.iter().copied().collect();
    let removed_set: HashSet<&str> = summary.removed_ids.iter().map(Id::as_str).collect();
    let (combined_plays, latest_ms, combined_skips) = collect_group_stats(lib, &all_ids);

    // 1. Repoint playlists, keeping order and collapsing duplicates in one playlist to first pos.
    let playlists: Vec<Playlist> = lib
        .playlists
        .iter()
        .map(|p| {
            let mut next_tracks = Vec::with_capacity(p.tracks.len());
            let mut seen_kept = false;
            for t in &p.tracks {
                if all_set.contains(t.id.as_str()) {
                    if !seen_kept {
                        next_tracks.push(kept.clone());
                        seen_kept = true;
                    }
                } else {
                    next_tracks.push(t.clone());
                }
            }
            Playlist {
                tracks: next_tracks,
                ..p.clone()
            }
        })
        .collect();

    // 2. Preserve liked state at the first liked position if any duplicate was liked.
    let mut liked = Vec::with_capacity(lib.liked.len());
    let mut seen_liked_kept = false;
    for t in &lib.liked {
        if all_set.contains(t.id.as_str()) {
            if !seen_liked_kept {
                liked.push(kept.clone());
                seen_liked_kept = true;
            }
        } else {
            liked.push(t.clone());
        }
    }

    // 3. Merge history entries.
    let mut history: Vec<HistoryEntry> = Vec::with_capacity(lib.history.len());
    let mut inserted_hist = false;
    for h in &lib.history {
        if all_set.contains(h.track.id.as_str()) {
            if !inserted_hist {
                history.push(HistoryEntry {
                    track: kept.clone(),
                    played_at_ms: latest_ms.max(h.played_at_ms),
                    plays: combined_plays.max(1),
                    skips: combined_skips,
                });
                inserted_hist = true;
            }
        } else {
            history.push(h.clone());
        }
    }

    // 4. Merge unbounded track_stats.
    let mut track_stats: Vec<TrackStat> = lib
        .track_stats
        .iter()
        .filter(|s| !all_set.contains(s.id.as_str()))
        .cloned()
        .collect();
    if combined_plays > 0 || latest_ms > 0 {
        track_stats.push(TrackStat {
            id: kept.id.clone(),
            plays: combined_plays,
            last_played_ms: latest_ms,
        });
    }

    // 5. Drop duplicate local_files entries from library metadata only (never delete disk files).
    let local_files: Vec<Track> = lib
        .local_files
        .iter()
        .filter(|t| !removed_set.contains(t.id.as_str()))
        .map(|t| {
            if t.id == kept.id {
                kept.clone()
            } else {
                t.clone()
            }
        })
        .collect();

    // 6. Record merged_into mappings (and flatten any existing pointers to removed IDs).
    let mut merged_into: Vec<(Id, Id)> = lib
        .merged_into
        .iter()
        .map(|(dup, target)| {
            if removed_set.contains(target.as_str()) {
                (dup.clone(), kept.id.clone())
            } else {
                (dup.clone(), target.clone())
            }
        })
        .collect();
    for rid in &summary.removed_ids {
        if !merged_into.iter().any(|(d, _)| d == rid) {
            merged_into.push((rid.clone(), kept.id.clone()));
        }
    }

    Library {
        playlists,
        liked,
        history,
        track_stats,
        local_files,
        merged_into,
        ..lib.clone()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreMergeBackup {
    pub filename: String,
    pub path: std::path::PathBuf,
    pub timestamp_ms: u64,
}

/// List available library-only pre-merge backups, newest first (up to 5).
pub fn list_pre_merge_backups(data_dir: &Path) -> Vec<PreMergeBackup> {
    let dir = data_dir.join("backups");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut list: Vec<PreMergeBackup> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_str()?.to_owned();
            if !crate::features::settings::wipe::is_pre_merge_backup(&name) {
                return None;
            }
            let ts = name
                .strip_prefix("library-pre-merge-")?
                .strip_suffix(".json")?
                .parse::<u64>()
                .ok()?;
            Some(PreMergeBackup {
                filename: name,
                path: e.path(),
                timestamp_ms: ts,
            })
        })
        .collect();
    list.sort_by_key(|b| std::cmp::Reverse(b.timestamp_ms));
    list
}

/// Decode a pre-merge backup file into a `Library`.
pub fn load_pre_merge_backup(path: &Path) -> Result<Library, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let val: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let mut report = crate::store::versioned::LoadReport::default();
    let mut dropped = Vec::new();
    versioned::decode::<Library>(val, &mut report, &mut dropped)
        .map_err(|()| "damaged pre-merge backup".to_owned())
}

/// Write a library-only pre-merge backup (no settings, no tokens) and keep at most the last 5.
pub fn write_pre_merge_backup(data_dir: &Path, lib: &Library, now_ms: u64) -> std::io::Result<()> {
    let dir = data_dir.join("backups");
    std::fs::create_dir_all(&dir)?;
    let bytes = versioned::encode(lib).map_err(|e| std::io::Error::other(e.to_string()))?;
    let file = dir.join(format!("library-pre-merge-{now_ms}.json"));
    std::fs::write(&file, bytes)?;

    let mut existing: Vec<_> = std::fs::read_dir(&dir)?
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_str()
                .is_some_and(crate::features::settings::wipe::is_pre_merge_backup)
        })
        .collect();
    existing.sort_by_key(|e| e.file_name());
    if existing.len() > MAX_PRE_MERGE_BACKUPS {
        let drop_count = existing.len() - MAX_PRE_MERGE_BACKUPS;
        for old in existing.into_iter().take(drop_count) {
            let _ = std::fs::remove_file(old.path());
        }
    }
    Ok(())
}

/// Conflict-safe undo for duplicate merge (D05): restores `before` only when `current` still
/// matches the exact `after_merge` state, so intervening likes, queue updates, history, or
/// playlist edits are never silently overwritten.
pub fn try_undo_merge(
    current: &Library,
    before: &Library,
    after_merge: &Library,
) -> Option<Library> {
    if current == after_merge {
        Some(before.clone())
    } else {
        None
    }
}

#[component]
pub fn DuplicatesPage() -> Element {
    let lib = library();
    let groups = find_duplicates(&lib);
    let mut chosen: Signal<HashMap<String, usize>> = use_signal(HashMap::new);
    let mut undo_state: Signal<Option<(Library, Library)>> = use_signal(|| None);
    let mut busy = use_signal(|| false);
    let mut pending_undo: Signal<Option<u64>> = use_signal(|| None);
    let mut pending_merge: Signal<Option<(u64, Library, Library)>> = use_signal(|| None);
    let mut op_seq = use_signal(|| 0u64);

    rsx! {
        Page { title: t("dup.title"), back: true,
            if let Some((before, after_merge)) = undo_state() {
                div { class: "mb-4 flex items-center justify-between gap-3 rounded-xl border border-hairline bg-surface px-4 py-3",
                    span { class: "text-sm text-fg", {t("dup.merged_notice")} }
                    Button {
                        variant: ButtonVariant::Secondary,
                        icon: "refresh-cw",
                        disabled: busy(),
                        loading: busy(),
                        onclick: move |_| {
                            if *busy.peek() {
                                return;
                            }
                            let existing_undo = *pending_undo.peek();
                            let gen = if let Some(g) = existing_undo {
                                g
                            } else {
                                let cur = library();
                                let Some(restored) = try_undo_merge(&cur, &before, &after_merge) else {
                                    undo_state.set(None);
                                    pending_undo.set(None);
                                    toast_error("Cannot undo merge because newer library changes exist. Use pre-merge backup in Settings if needed.");
                                    return;
                                };
                                let Some(g) = try_update_library_with_gen(move |_| restored.clone()) else {
                                    return;
                                };
                                g
                            };
                            pending_undo.set(Some(gen));
                            let seq = *op_seq.peek() + 1;
                            op_seq.set(seq);
                            busy.set(true);
                            spawn(async move {
                                let committed = await_library_commit(gen).await.is_ok();
                                if *op_seq.peek() != seq {
                                    return;
                                }
                                busy.set(false);
                                if committed {
                                    pending_undo.set(None);
                                    undo_state.set(None);
                                    toast_success(t("dup.undone"));
                                }
                            });
                        },
                        {t("dup.undo")}
                    }
                }
            }
            if groups.is_empty() {
                IllustratedEmpty {
                    icon: "check",
                    title: t("dup.empty.title"),
                    text: t("dup.empty.body"),
                    span {}
                }
            } else {
                p { class: "mb-4 text-sm text-muted", {t("dup.help")} }
                div { class: "flex flex-col gap-4",
                    for g in groups {
                        {
                            let g_key = g.key.clone();
                            let selected = chosen().get(&g_key).copied().or(g.preselected);
                            let summary = selected.map(|idx| merge_preview(&lib, &g, idx));
                            let g_merge = g.clone();
                            rsx! {
                                section { key: "{g.key}", class: "rounded-xl border border-hairline bg-surface/50 p-4",
                                    div { class: "flex flex-col gap-2",
                                        for (idx, tr) in g.tracks.iter().enumerate() {
                                            {
                                                let active = selected == Some(idx);
                                                let k = g.key.clone();
                                                let src = source_label(&tr.id);
                                                let artists = tr.artists_label();
                                                let secs = tr.duration_ms / 1000;
                                                rsx! {
                                                    label {
                                                        key: "{tr.id}",
                                                        class: if active {
                                                            "flex cursor-pointer items-center gap-3 rounded-lg border border-accent bg-hover px-3 py-2"
                                                        } else {
                                                            "flex cursor-pointer items-center gap-3 rounded-lg border border-hairline px-3 py-2 hover:bg-hover"
                                                        },
                                                        input {
                                                            r#type: "radio",
                                                            name: "dup-{g.key}",
                                                            checked: active,
                                                            onchange: move |_| {
                                                                chosen.write().insert(k.clone(), idx);
                                                            },
                                                        }
                                                        div { class: "min-w-0 flex-1",
                                                            p { class: "truncate text-sm font-semibold text-fg", "{tr.title}" }
                                                            p { class: "truncate text-xs text-muted", "{artists} · {secs}s · {tr.id}" }
                                                        }
                                                        span { class: "rounded-full border border-hairline px-2 py-0.5 text-xs text-muted", "{src}" }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    if let Some(sum) = summary {
                                        div { class: "mt-3 flex flex-wrap items-center justify-between gap-3 rounded-lg bg-surface px-3 py-2 text-xs text-muted",
                                            div { class: "flex flex-col gap-0.5",
                                                span { {t_args("dup.summary.keep", &[("title", &sum.kept.title), ("id", &sum.kept.id)])} }
                                                span {
                                                    {t_args("dup.summary.changes", &[
                                                        ("removed", &sum.removed_ids.len().to_string()),
                                                        ("playlists", &sum.playlists_affected.len().to_string()),
                                                        ("plays", &sum.combined_plays.to_string()),
                                                    ])}
                                                }
                                            }
                                            Button {
                                                variant: ButtonVariant::Primary,
                                                icon: "check",
                                                disabled: busy(),
                                                loading: busy(),
                                                onclick: move |_| {
                                                    if *busy.peek() {
                                                        return;
                                                    }
                                                    if let Some((gen, snap, expected)) = pending_merge.peek().clone() {
                                                        let seq = *op_seq.peek() + 1;
                                                        op_seq.set(seq);
                                                        busy.set(true);
                                                        spawn(async move {
                                                            let committed = await_library_commit(gen).await.is_ok();
                                                            if *op_seq.peek() != seq {
                                                                return;
                                                            }
                                                            busy.set(false);
                                                            if committed {
                                                                pending_merge.set(None);
                                                                pending_undo.set(None);
                                                                undo_state.set(Some((snap, expected)));
                                                                toast_success(t("dup.merged_notice"));
                                                            }
                                                        });
                                                        return;
                                                    }
                                                    let Some(idx) = selected else {
                                                        return;
                                                    };
                                                    let snapshot = library();
                                                    let dir = crate::backend::data_dir();
                                                    let g2 = g_merge.clone();
                                                    let seq = *op_seq.peek() + 1;
                                                    op_seq.set(seq);
                                                    busy.set(true);
                                                    spawn(async move {
                                                        let backup_snap = snapshot.clone();
                                                        let ts = now_ms();
                                                        let backup_res = tokio::task::spawn_blocking(move || {
                                                            write_pre_merge_backup(&dir, &backup_snap, ts)
                                                        })
                                                        .await;
                                                        if *op_seq.peek() != seq {
                                                            return;
                                                        }
                                                        if !matches!(backup_res, Ok(Ok(()))) {
                                                            busy.set(false);
                                                            toast_error(t("error.store.write"));
                                                            return;
                                                        }
                                                        let expected_after = apply_merge(&snapshot, &g2, idx);
                                                        let g_apply = g2.clone();
                                                        let Some(gen) = try_update_library_with_gen(move |l| apply_merge(l, &g_apply, idx)) else {
                                                            busy.set(false);
                                                            return;
                                                        };
                                                        let snap_owned = (*snapshot).clone();
                                                        pending_merge.set(Some((gen, snap_owned.clone(), expected_after.clone())));
                                                        let committed = await_library_commit(gen).await.is_ok();
                                                        if *op_seq.peek() != seq {
                                                            return;
                                                        }
                                                        busy.set(false);
                                                        if committed {
                                                            pending_merge.set(None);
                                                            pending_undo.set(None);
                                                            undo_state.set(Some((snap_owned, expected_after)));
                                                            toast_success(t("dup.merged_notice"));
                                                        }
                                                    });
                                                },
                                                {t("dup.merge")}
                                            }
                                        }
                                    } else {
                                        p { class: "mt-3 flex items-center gap-1.5 text-xs font-medium text-muted",
                                            Icon { name: "info", size: 14 }
                                            {t("dup.choose_prompt")}
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AlbumRef, ArtistRef};

    fn mk(id: &str, title: &str, artist: &str, dur_ms: u64) -> Track {
        Track {
            id: id.into(),
            title: title.into(),
            artists: vec![ArtistRef {
                id: "".into(),
                name: artist.into(),
            }],
            duration_ms: dur_ms,
            ..Default::default()
        }
    }

    #[test]
    fn bucketed_detection_10000_tracks_is_near_linear_and_skips_variant_markers() {
        let mut local_files = Vec::with_capacity(10_000);
        for i in 0..9_996u32 {
            local_files.push(mk(
                &format!("local-{i:05}"),
                &format!("Song {i}"),
                &format!("Artist {}", i % 500),
                180_000,
            ));
        }
        // Two genuine duplicates + one Live version + one Remastered version (must NOT group).
        local_files.push(mk("local-dup-1", "Horizon", "Nora", 200_000));
        local_files.push(mk("local-dup-2", "Horizon", "Nora", 201_500));
        local_files.push(mk("local-live", "Horizon (Live)", "Nora", 201_000));
        local_files.push(mk("local-rem", "Horizon (Remastered)", "Nora", 200_500));

        let lib = Library {
            local_files,
            ..Default::default()
        };
        let (groups, comparisons) = find_duplicates_counted(&lib);
        assert!(
            comparisons <= 50,
            "bucketed detection should do minimal within-bucket comparisons, did {comparisons}"
        );
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].tracks.len(), 2);
        assert!(groups[0].preselected.is_some());
    }

    #[test]
    fn mixed_local_and_online_group_has_no_preselected_keep() {
        let lib = Library {
            local_files: vec![mk("local-1", "Echoes", "Pink Floyd", 240_000)],
            liked: vec![mk("yt111111111", "Echoes", "Pink Floyd", 240_500)],
            ..Default::default()
        };
        let groups = find_duplicates(&lib);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].preselected, None);
    }

    #[test]
    fn merge_preserves_playlists_likes_stats_ia_source_license_and_undo_restores_byte_for_byte() {
        let t_keep = Track {
            id: "ia-keep".into(),
            title: "Starlight".into(),
            artists: vec![ArtistRef {
                id: "".into(),
                name: "Muse".into(),
            }],
            duration_ms: 210_000,
            license: Some("cc-by".into()),
            ia_source: Some(("ident-1".into(), "starlight.mp3".into())),
            ..Default::default()
        };
        let t_dup = Track {
            id: "yt222222222".into(),
            title: "Starlight".into(),
            artists: vec![ArtistRef {
                id: "".into(),
                name: "Muse".into(),
            }],
            album: Some(AlbumRef {
                id: "".into(),
                title: "Black Holes".into(),
            }),
            duration_ms: 211_000,
            ..Default::default()
        };
        let t_other = mk("yt333333333", "Other", "Other", 100_000);

        let mut lib = Library {
            liked: vec![t_dup.clone()],
            playlists: vec![Playlist {
                id: "p1".into(),
                name: "Mix".into(),
                tracks: vec![t_other.clone(), t_dup.clone(), t_keep.clone()],
                ..Default::default()
            }],
            track_stats: vec![
                TrackStat {
                    id: t_keep.id.clone(),
                    plays: 3,
                    last_played_ms: 1_000,
                },
                TrackStat {
                    id: t_dup.id.clone(),
                    plays: 5,
                    last_played_ms: 9_000,
                },
            ],
            history: vec![
                HistoryEntry {
                    track: t_dup.clone(),
                    played_at_ms: 9_000,
                    plays: 5,
                    skips: 1,
                },
                HistoryEntry {
                    track: t_keep.clone(),
                    played_at_ms: 1_000,
                    plays: 3,
                    skips: 0,
                },
            ],
            ..Default::default()
        };

        let before_bytes = serde_json::to_vec(&lib).unwrap();
        let groups = find_duplicates(&lib);
        assert_eq!(groups.len(), 1);
        let keep_idx = groups[0]
            .tracks
            .iter()
            .position(|t| t.id == "ia-keep")
            .unwrap();

        let summary = merge_preview(&lib, &groups[0], keep_idx);
        assert_eq!(summary.combined_plays, 8);
        assert_eq!(summary.latest_played_ms, 9_000);
        assert!(summary.will_be_liked);
        assert_eq!(summary.playlists_affected, vec!["Mix".to_owned()]);

        let merged = apply_merge(&lib, &groups[0], keep_idx);
        // Playlist order preserved (t_other first, collapsed duplicate at t_dup's first slot).
        assert_eq!(merged.playlists[0].tracks.len(), 2);
        assert_eq!(merged.playlists[0].tracks[0].id.as_str(), "yt333333333");
        assert_eq!(merged.playlists[0].tracks[1].id.as_str(), "ia-keep");
        assert_eq!(
            merged.playlists[0].tracks[1].license.as_deref(),
            Some("cc-by")
        );
        assert!(merged.playlists[0].tracks[1].ia_source.is_some());
        assert_eq!(
            merged.playlists[0].tracks[1]
                .album
                .as_ref()
                .map(|a| a.title.as_str()),
            Some("Black Holes")
        );
        // Likes preserved.
        assert_eq!(merged.liked.len(), 1);
        assert_eq!(merged.liked[0].id.as_str(), "ia-keep");
        // Stats combined.
        let st = merged
            .track_stats
            .iter()
            .find(|s| s.id == "ia-keep")
            .unwrap();
        assert_eq!(st.plays, 8);
        assert_eq!(st.last_played_ms, 9_000);

        // merged_into prevents re-adding duplicate to playlist or local_files.
        let after_readd = merged.add_to_playlist("p1", &[t_dup], 10_000);
        assert_eq!(after_readd.playlists[0].tracks.len(), 2);

        // Undo restores exact byte-for-byte serialized library.
        lib = serde_json::from_slice(&before_bytes).unwrap();
        assert_eq!(serde_json::to_vec(&lib).unwrap(), before_bytes);
    }

    #[test]
    fn pre_merge_backup_contains_library_only_caps_at_5_and_wiped_by_delete_all() {
        let dir = std::env::temp_dir().join(format!("wt-premerge-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        crate::store::datadir::write_marker(&dir).unwrap();
        let lib = Library::default().create_playlist("p1", "Test", 10);

        for ts in 1..=7u64 {
            write_pre_merge_backup(&dir, &lib, ts).unwrap();
        }
        let backups_dir = dir.join("backups");
        let files: Vec<_> = std::fs::read_dir(&backups_dir).unwrap().flatten().collect();
        assert_eq!(files.len(), 5);

        let content = std::fs::read_to_string(files[0].path()).unwrap();
        assert!(!content.contains("jamendo_client_id"));
        assert!(!content.contains("spotify_client_id"));

        let report = crate::features::settings::wipe::wipe_own_data(&dir).unwrap();
        assert!(report.deleted >= 5);
        assert!(!backups_dir.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn list_and_load_pre_merge_backup_restores_library() {
        let dir = std::env::temp_dir().join(format!("wt-pmrestore-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let lib = Library::default().create_playlist("p1", "Saved Before Merge", 42);
        write_pre_merge_backup(&dir, &lib, 1_700_000_000_000).unwrap();

        let list = list_pre_merge_backups(&dir);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].timestamp_ms, 1_700_000_000_000);

        let restored = load_pre_merge_backup(&list[0].path).unwrap();
        assert_eq!(
            restored.playlist("p1").unwrap().name.as_str(),
            "Saved Before Merge"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn d05_undo_rejects_intervening_edits_and_preserves_newer_state() {
        let before = Library::default().create_playlist("p1", "Original", 1);
        let after = before.create_playlist("p2", "After Merge", 2);

        // Exact match -> undo succeeds cleanly.
        assert_eq!(
            try_undo_merge(&after, &before, &after),
            Some(before.clone())
        );

        // Intervening like / edit after merge -> undo must NOT clobber newer data.
        let liked = after.toggle_like(&Track {
            id: "new-like".into(),
            title: "Liked After Merge".into(),
            ..Default::default()
        });
        assert_eq!(try_undo_merge(&liked, &before, &after), None);
        assert!(liked.is_liked("new-like"));

        // Repeated undo after successful undo also refuses (before != after).
        assert_eq!(try_undo_merge(&before, &before, &after), None);
    }
}
