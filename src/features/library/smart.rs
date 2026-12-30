//! Smart playlists: rule validation, O(n) live evaluation over saved library tracks,
//! rule-builder dialog, and `/smart/:id` detail page.

use std::collections::{HashMap, HashSet};

use dioxus::prelude::*;

use super::actions::{play_playlist_all, shuffle_playlist_all};
use super::cover::CoverMosaic;
use super::logic::{backdrop, mosaic};
use crate::backend::provider::{route_id, ProviderId};
use crate::features::shell::pages::{BackButton, Page};
use crate::features::tracks::common::IllustratedEmpty;
use crate::features::tracks::hero::{DetailHero, HeroButton};
use crate::features::tracks::state::{
    await_library_commit, library, try_update_library_with_gen, update_library,
};
use crate::features::tracks::TrackList;
use crate::i18n::{t, t_args, t_count};
use crate::model::{CountOp, SmartPlaylist, SmartRule, SmartSort, SmartSource, Track};
use crate::routes::Route;
use crate::store::library::{new_id, now_ms, Library};
use crate::ui::{
    toast, Button, ButtonVariant, Dialog, DialogSize, GradientPlayButton, Icon, PlaySize,
    SegmentedControl, TabItem, TextInput,
};

const MS_PER_DAY: u64 = 86_400_000;

/// Validate smart playlist name, limit, and rules before saving.
pub fn validate_smart_playlist(
    name: &str,
    rules: &[SmartRule],
    limit: Option<u32>,
) -> Result<(), &'static str> {
    if name.trim().is_empty() {
        return Err("smart.err.empty_name");
    }
    if limit == Some(0) {
        return Err("smart.err.limit_zero");
    }
    for rule in rules {
        match rule {
            SmartRule::ArtistContains { text } if text.trim().is_empty() => {
                return Err("smart.err.empty_artist");
            }
            SmartRule::DurationRange {
                min_ms: Some(lo),
                max_ms: Some(hi),
            } if lo > hi => {
                return Err("smart.err.duration_range");
            }
            _ => {}
        }
    }
    Ok(())
}

fn matches_source(track: &Track, provider: SmartSource) -> bool {
    let mapped = match route_id(&track.id) {
        Some(ProviderId::YouTube) => SmartSource::YouTube,
        Some(ProviderId::SoundCloud) => SmartSource::SoundCloud,
        Some(ProviderId::Local) => SmartSource::Local,
        Some(ProviderId::Audius) => SmartSource::Audius,
        Some(ProviderId::Jamendo) => SmartSource::Jamendo,
        Some(ProviderId::InternetArchive) => SmartSource::InternetArchive,
        Some(ProviderId::Radio | ProviderId::Podcast) | None => return false,
    };
    mapped == provider
}

fn matches_rule(
    track: &Track,
    rule: &SmartRule,
    liked_ids: &HashSet<&str>,
    stats: &HashMap<&str, (u32, u64)>,
    now_ms: u64,
) -> bool {
    match rule {
        SmartRule::Liked { value } => liked_ids.contains(track.id.as_str()) == *value,
        SmartRule::PlayCount { op, value } => {
            let plays = stats.get(track.id.as_str()).map_or(0, |s| s.0);
            match op {
                CountOp::AtLeast => plays >= *value,
                CountOp::AtMost => plays <= *value,
                CountOp::Exact => plays == *value,
            }
        }
        SmartRule::LastPlayed { days, within } => {
            let last = stats.get(track.id.as_str()).map_or(0, |s| s.1);
            let cutoff = now_ms.saturating_sub(u64::from(*days).saturating_mul(MS_PER_DAY));
            let is_within = last > 0 && last >= cutoff;
            is_within == *within
        }
        SmartRule::ArtistContains { text } => {
            let needle = text.trim().to_lowercase();
            !needle.is_empty() && track.artists_label().to_lowercase().contains(&needle)
        }
        SmartRule::DurationRange { min_ms, max_ms } => {
            let lo_ok = min_ms.is_none_or(|lo| track.duration_ms >= lo);
            let hi_ok = max_ms.is_none_or(|hi| track.duration_ms <= hi);
            lo_ok && hi_ok
        }
        SmartRule::Source { provider } => matches_source(track, *provider),
    }
}

/// Evaluate `sp` live over saved library tracks (`liked`, `local_files`, `playlists`) in O(n)
/// using prebuilt lookup maps. Never includes history-only tracks or other smart playlists.
pub fn evaluate_smart_playlist(lib: &Library, sp: &SmartPlaylist, now_ms: u64) -> Vec<Track> {
    evaluate_smart_playlist_counted(lib, sp, now_ms).0
}

fn evaluate_smart_playlist_counted(
    lib: &Library,
    sp: &SmartPlaylist,
    now_ms: u64,
) -> (Vec<Track>, usize) {
    let mut liked_ids: HashSet<&str> = HashSet::with_capacity(lib.liked.len());
    for t in &lib.liked {
        liked_ids.insert(t.id.as_str());
    }

    let mut stats: HashMap<&str, (u32, u64)> =
        HashMap::with_capacity(lib.track_stats.len() + lib.history.len());
    for h in &lib.history {
        stats.insert(h.track.id.as_str(), (h.play_count(), h.played_at_ms));
    }
    for s in &lib.track_stats {
        stats
            .entry(s.id.as_str())
            .and_modify(|e| {
                e.0 = e.0.max(s.plays);
                e.1 = e.1.max(s.last_played_ms);
            })
            .or_insert((s.plays, s.last_played_ms));
    }

    let playlist_tracks = lib.playlists.iter().flat_map(|p| p.tracks.iter());
    let saved_iter = lib
        .liked
        .iter()
        .chain(lib.local_files.iter())
        .chain(playlist_tracks);

    let mut seen: HashSet<&str> = HashSet::new();
    let mut out: Vec<Track> = Vec::new();
    let mut rule_checks: usize = 0;
    for track in saved_iter {
        if lib.is_merged_duplicate(track.id.as_str())
            || lib.is_missing_local(track.id.as_str())
            || !seen.insert(track.id.as_str())
        {
            continue;
        }
        let ok = if sp.rules.is_empty() {
            true
        } else if sp.match_all {
            sp.rules.iter().all(|r| {
                rule_checks += 1;
                matches_rule(track, r, &liked_ids, &stats, now_ms)
            })
        } else {
            sp.rules.iter().any(|r| {
                rule_checks += 1;
                matches_rule(track, r, &liked_ids, &stats, now_ms)
            })
        };
        if ok {
            out.push(track.clone());
        }
    }

    if let Some(sort) = sp.sort {
        match sort {
            SmartSort::Title => {
                out.sort_by_cached_key(|t| t.title.to_lowercase());
            }
            SmartSort::Artist => {
                out.sort_by_cached_key(|t| t.artists_label().to_lowercase());
            }
            SmartSort::PlaysDesc => {
                out.sort_by(|a, b| {
                    let pa = stats.get(a.id.as_str()).map_or(0, |s| s.0);
                    let pb = stats.get(b.id.as_str()).map_or(0, |s| s.0);
                    pb.cmp(&pa)
                });
            }
            SmartSort::LastPlayedDesc => {
                out.sort_by(|a, b| {
                    let la = stats.get(a.id.as_str()).map_or(0, |s| s.1);
                    let lb = stats.get(b.id.as_str()).map_or(0, |s| s.1);
                    lb.cmp(&la)
                });
            }
            SmartSort::DurationAsc => out.sort_by_key(|t| t.duration_ms),
            SmartSort::DurationDesc => out.sort_by_key(|b| std::cmp::Reverse(b.duration_ms)),
        }
    }

    if let Some(limit) = sp.limit {
        out.truncate(limit as usize);
    }
    (out, rule_checks)
}

fn rule_kind_id(r: &SmartRule) -> &'static str {
    match r {
        SmartRule::Liked { .. } => "liked",
        SmartRule::PlayCount { .. } => "plays",
        SmartRule::LastPlayed { .. } => "last_played",
        SmartRule::ArtistContains { .. } => "artist",
        SmartRule::DurationRange { .. } => "duration",
        SmartRule::Source { .. } => "source",
    }
}

fn default_rule(kind: &str) -> SmartRule {
    match kind {
        "plays" => SmartRule::PlayCount {
            op: CountOp::AtLeast,
            value: 1,
        },
        "last_played" => SmartRule::LastPlayed {
            days: 30,
            within: true,
        },
        "artist" => SmartRule::ArtistContains {
            text: String::new(),
        },
        "duration" => SmartRule::DurationRange {
            min_ms: Some(60_000),
            max_ms: Some(300_000),
        },
        "source" => SmartRule::Source {
            provider: SmartSource::Local,
        },
        _ => SmartRule::Liked { value: true },
    }
}

#[component]
pub fn SmartPlaylistDialog(
    open: bool,
    initial: Option<SmartPlaylist>,
    on_close: EventHandler<()>,
    on_saved: EventHandler<String>,
) -> Element {
    let mut name = use_signal(String::new);
    let mut match_all = use_signal(|| true);
    let mut rules = use_signal(|| vec![SmartRule::Liked { value: true }]);
    let mut limit_text = use_signal(String::new);
    let mut sort_sel = use_signal(|| String::from("none"));
    let mut err = use_signal(|| None::<&'static str>);
    let mut prev_open = use_signal(|| false);
    let mut saving = use_signal(|| false);
    let mut pending_commit = use_signal(|| None::<(u64, String)>);
    let mut save_seq = use_signal(|| 0u64);

    if open && !*prev_open.peek() {
        saving.set(false);
        pending_commit.set(None);
        if let Some(sp) = &initial {
            name.set(sp.name.to_string());
            match_all.set(sp.match_all);
            rules.set(if sp.rules.is_empty() {
                vec![SmartRule::Liked { value: true }]
            } else {
                sp.rules.clone()
            });
            limit_text.set(sp.limit.map(|l| l.to_string()).unwrap_or_default());
            sort_sel.set(
                match sp.sort {
                    None => "none",
                    Some(SmartSort::Title) => "title",
                    Some(SmartSort::Artist) => "artist",
                    Some(SmartSort::PlaysDesc) => "plays",
                    Some(SmartSort::LastPlayedDesc) => "recent",
                    Some(SmartSort::DurationAsc) => "dur_asc",
                    Some(SmartSort::DurationDesc) => "dur_desc",
                }
                .to_owned(),
            );
        } else {
            name.set(String::new());
            match_all.set(true);
            rules.set(vec![SmartRule::Liked { value: true }]);
            limit_text.set(String::new());
            sort_sel.set("none".into());
        }
        err.set(None);
    } else if !open && *prev_open.peek() {
        let next = *save_seq.peek() + 1;
        save_seq.set(next);
        saving.set(false);
        pending_commit.set(None);
    }
    prev_open.set(open);

    let edit_id = initial.as_ref().map(|s| s.id.clone());
    let created_ms_orig = initial.as_ref().map(|s| s.created_ms);
    let fx_orig = initial.as_ref().and_then(|s| s.fx_preset.clone());

    let dismiss = Callback::new(move |()| {
        if *saving.peek() {
            return;
        }
        let next = *save_seq.peek() + 1;
        save_seq.set(next);
        pending_commit.set(None);
        on_close.call(());
    });

    let save = move |_| {
        if *saving.peek() {
            return;
        }
        let (gen, saved_id) = if let Some(pending) = pending_commit.peek().clone() {
            pending
        } else {
            let lim_raw = limit_text().trim().to_owned();
            let limit = if lim_raw.is_empty() {
                None
            } else {
                match lim_raw.parse::<u32>() {
                    Ok(n) => Some(n),
                    Err(_) => {
                        err.set(Some("smart.err.limit_zero"));
                        return;
                    }
                }
            };
            let r = rules();
            let nm = name();
            if let Err(e) = validate_smart_playlist(&nm, &r, limit) {
                err.set(Some(e));
                return;
            }
            let sort = match sort_sel().as_str() {
                "title" => Some(SmartSort::Title),
                "artist" => Some(SmartSort::Artist),
                "plays" => Some(SmartSort::PlaysDesc),
                "recent" => Some(SmartSort::LastPlayedDesc),
                "dur_asc" => Some(SmartSort::DurationAsc),
                "dur_desc" => Some(SmartSort::DurationDesc),
                _ => None,
            };
            let ts = now_ms();
            let id = edit_id.clone().unwrap_or_else(new_id);
            let sp = SmartPlaylist {
                id: id.clone(),
                name: nm.trim().into(),
                rules: r,
                match_all: match_all(),
                sort,
                limit,
                created_ms: created_ms_orig.unwrap_or(ts),
                updated_ms: ts,
                fx_preset: fx_orig.clone(),
            };
            let is_edit = edit_id.is_some();
            let Some(gen) = try_update_library_with_gen(move |l| {
                if is_edit {
                    l.update_smart_playlist(sp.clone())
                } else {
                    l.create_smart_playlist(sp.clone())
                }
            }) else {
                return;
            };
            (gen, id.to_string())
        };
        pending_commit.set(Some((gen, saved_id.clone())));
        let seq = *save_seq.peek() + 1;
        save_seq.set(seq);
        saving.set(true);
        spawn(async move {
            let committed = await_library_commit(gen).await.is_ok();
            if *save_seq.peek() != seq {
                return;
            }
            saving.set(false);
            if committed {
                pending_commit.set(None);
                on_saved.call(saved_id);
                on_close.call(());
            }
        });
    };

    rsx! {
        Dialog {
            open,
            dismissable: !saving(),
            on_close: dismiss,
            title: if initial.is_some() { t("smart.edit") } else { t("smart.new") },
            description: Some(t("smart.scope_note")),
            size: DialogSize::Md,
            class: "ow-smart-dialog",
            footer: Some(rsx! {
                Button { variant: ButtonVariant::Ghost, class: "ow-smart-footer-btn", disabled: saving(), onclick: move |_| dismiss.call(()), {t("common.cancel")} }
                Button { variant: ButtonVariant::Primary, class: "ow-smart-footer-btn", icon: "check", disabled: saving(), loading: saving(), onclick: save, {t("common.save")} }
            }),
            div { class: "flex flex-col gap-3",
                TextInput {
                    label: t("smart.name_label"),
                    value: name(),
                    placeholder: t("smart.name_placeholder"),
                    oninput: move |v| {
                        name.set(v);
                        err.set(None);
                        if pending_commit.peek().is_some() {
                            pending_commit.set(None);
                        }
                    },
                }
                div { class: "ow-smart-match-wrap flex flex-col gap-1.5",
                    span { class: "text-sm font-semibold text-fg", {t("smart.match")} }
                    SegmentedControl {
                        items: vec![
                            TabItem::new("all", t("smart.match.all")),
                            TabItem::new("any", t("smart.match.any")),
                        ],
                        value: if match_all() { "all".to_owned() } else { "any".to_owned() },
                        group: "smart-match",
                        class: "ow-seg ow-smart-match",
                        aria_label: t("smart.match"),
                        on_change: move |v: String| match_all.set(v == "all"),
                    }
                }
                div { class: "flex flex-col gap-2",
                    for (idx, rule) in rules().into_iter().enumerate() {
                        {
                            let kind = rule_kind_id(&rule);
                            rsx! {
                                div { key: "rule-{idx}", class: "ow-smart-rule-row flex flex-wrap items-center gap-2 rounded-lg border border-line bg-surface/50 p-2",
                                    div { class: "ow-smart-rule-fields flex min-w-0 flex-1 flex-wrap items-center gap-2",
                                        select {
                                            class: "ow-smart-ctrl rounded-md border border-line-strong bg-surface-2 px-3 py-2 text-sm text-fg",
                                            value: "{kind}",
                                            onchange: move |ev| {
                                                let k = ev.value();
                                                rules.with_mut(|list| {
                                                    if let Some(slot) = list.get_mut(idx) {
                                                        *slot = default_rule(&k);
                                                    }
                                                });
                                                err.set(None);
                                            },
                                            option { value: "liked", {t("smart.rule.liked")} }
                                            option { value: "plays", {t("smart.rule.plays")} }
                                            option { value: "last_played", {t("smart.rule.last_played")} }
                                            option { value: "artist", {t("smart.rule.artist")} }
                                            option { value: "duration", {t("smart.rule.duration")} }
                                            option { value: "source", {t("smart.rule.source")} }
                                        }
                                        { render_rule_inputs(idx, &rule, rules, err) }
                                    }
                                    if rules().len() > 1 {
                                        Button {
                                            variant: ButtonVariant::Ghost,
                                            class: "ow-smart-remove-btn",
                                            icon: "x",
                                            aria_label: t("common.remove"),
                                            onclick: move |_| {
                                                rules.with_mut(|list| {
                                                    if idx < list.len() { list.remove(idx); }
                                                });
                                                err.set(None);
                                            },
                                            ""
                                        }
                                    }
                                }
                            }
                        }
                    }
                    Button {
                        variant: ButtonVariant::Secondary,
                        class: "ow-smart-add-rule w-full",
                        icon: "plus",
                        onclick: move |_| {
                            rules.with_mut(|list| list.push(SmartRule::Liked { value: true }));
                        },
                        {t("smart.add_rule")}
                    }
                }
                div { class: "ow-smart-meta-row flex flex-wrap items-end gap-3",
                    label { class: "ow-smart-sort flex flex-col gap-1.5 text-sm font-semibold text-fg",
                        {t("smart.sort")}
                        select {
                            class: "ow-smart-ctrl w-full rounded-md border border-line-strong bg-surface-2 px-3 py-2 text-sm font-normal text-fg",
                            value: "{sort_sel()}",
                            onchange: move |ev| sort_sel.set(ev.value()),
                            option { value: "none", {t("smart.sort.none")} }
                            option { value: "title", {t("smart.sort.title")} }
                            option { value: "artist", {t("smart.sort.artist")} }
                            option { value: "plays", {t("smart.sort.plays")} }
                            option { value: "recent", {t("smart.sort.recent")} }
                            option { value: "dur_asc", {t("smart.sort.dur_asc")} }
                            option { value: "dur_desc", {t("smart.sort.dur_desc")} }
                        }
                    }
                    label { class: "ow-smart-limit flex flex-col gap-1.5 text-sm font-semibold text-fg",
                        {t("smart.limit")}
                        input {
                            r#type: "number",
                            min: "1",
                            placeholder: "—",
                            class: "ow-smart-ctrl w-full rounded-md border border-line-strong bg-surface-2 px-3 py-2 text-sm font-normal text-fg",
                            value: "{limit_text()}",
                            oninput: move |ev| { limit_text.set(ev.value()); err.set(None); },
                        }
                    }
                }
                if let Some(code) = err() {
                    p { class: "text-xs font-medium text-danger-text", {t(code)} }
                }
            }
        }
    }
}

fn render_rule_inputs(
    idx: usize,
    rule: &SmartRule,
    mut rules: Signal<Vec<SmartRule>>,
    mut err: Signal<Option<&'static str>>,
) -> Element {
    match rule {
        SmartRule::Liked { value } => rsx! {
            select {
                class: "ow-smart-ctrl rounded-md border border-line-strong bg-surface-2 px-3 py-2 text-sm text-fg",
                value: if *value { "true" } else { "false" },
                onchange: move |ev| {
                    let v = ev.value() == "true";
                    rules.with_mut(|l| if let Some(r) = l.get_mut(idx) { *r = SmartRule::Liked { value: v }; });
                },
                option { value: "true", {t("smart.val.liked")} }
                option { value: "false", {t("smart.val.not_liked")} }
            }
        },
        SmartRule::PlayCount { op, value } => {
            let op_s = match op {
                CountOp::AtLeast => "ge",
                CountOp::AtMost => "le",
                CountOp::Exact => "eq",
            };
            let op_val = *op;
            let count_val = *value;
            rsx! {
                select {
                    class: "ow-smart-ctrl rounded-md border border-line-strong bg-surface-2 px-3 py-2 text-sm text-fg",
                    value: "{op_s}",
                    onchange: move |ev| {
                        let new_op = match ev.value().as_str() {
                            "le" => CountOp::AtMost,
                            "eq" => CountOp::Exact,
                            _ => CountOp::AtLeast,
                        };
                        rules.with_mut(|l| if let Some(r) = l.get_mut(idx) {
                            *r = SmartRule::PlayCount { op: new_op, value: count_val };
                        });
                    },
                    option { value: "ge", ">=" }
                    option { value: "le", "<=" }
                    option { value: "eq", "=" }
                }
                input {
                    r#type: "number",
                    min: "0",
                    class: "ow-smart-ctrl w-20 rounded-md border border-line-strong bg-surface-2 px-3 py-2 text-sm text-fg",
                    value: "{count_val}",
                    oninput: move |ev| {
                        if let Ok(n) = ev.value().parse::<u32>() {
                            rules.with_mut(|l| if let Some(r) = l.get_mut(idx) {
                                *r = SmartRule::PlayCount { op: op_val, value: n };
                            });
                        }
                    },
                }
            }
        }
        SmartRule::LastPlayed { days, within } => {
            let d_val = *days;
            let w_val = *within;
            rsx! {
                select {
                    class: "ow-smart-ctrl rounded-md border border-line-strong bg-surface-2 px-3 py-2 text-sm text-fg",
                    value: if w_val { "within" } else { "not_within" },
                    onchange: move |ev| {
                        let w = ev.value() == "within";
                        rules.with_mut(|l| if let Some(r) = l.get_mut(idx) {
                            *r = SmartRule::LastPlayed { days: d_val, within: w };
                        });
                    },
                    option { value: "within", {t("smart.val.within")} }
                    option { value: "not_within", {t("smart.val.not_within")} }
                }
                input {
                    r#type: "number",
                    min: "0",
                    class: "ow-smart-ctrl w-20 rounded-md border border-line-strong bg-surface-2 px-3 py-2 text-sm text-fg",
                    value: "{d_val}",
                    oninput: move |ev| {
                        if let Ok(n) = ev.value().parse::<u32>() {
                            rules.with_mut(|l| if let Some(r) = l.get_mut(idx) {
                                *r = SmartRule::LastPlayed { days: n, within: w_val };
                            });
                        }
                    },
                }
                span { class: "text-xs text-muted", {t("smart.val.days")} }
            }
        }
        SmartRule::ArtistContains { text } => rsx! {
            input {
                r#type: "text",
                class: "ow-smart-ctrl min-w-36 flex-1 rounded-md border border-line-strong bg-surface-2 px-3 py-2 text-sm text-fg",
                placeholder: t("smart.val.artist_placeholder"),
                value: "{text}",
                oninput: move |ev| {
                    let s = ev.value();
                    rules.with_mut(|l| if let Some(r) = l.get_mut(idx) {
                        *r = SmartRule::ArtistContains { text: s };
                    });
                    err.set(None);
                },
            }
        },
        SmartRule::DurationRange { min_ms, max_ms } => {
            let min_s = min_ms.map(|m| (m / 1000).to_string()).unwrap_or_default();
            let max_s = max_ms.map(|m| (m / 1000).to_string()).unwrap_or_default();
            let (lo, hi) = (*min_ms, *max_ms);
            rsx! {
                input {
                    r#type: "number",
                    min: "0",
                    placeholder: t("smart.val.min_secs"),
                    class: "ow-smart-ctrl w-20 rounded-md border border-line-strong bg-surface-2 px-3 py-2 text-sm text-fg",
                    value: "{min_s}",
                    oninput: move |ev| {
                        let parsed = ev.value().trim().parse::<u64>().ok().map(|s| s * 1000);
                        rules.with_mut(|l| if let Some(r) = l.get_mut(idx) {
                            *r = SmartRule::DurationRange { min_ms: parsed, max_ms: hi };
                        });
                        err.set(None);
                    },
                }
                span { class: "text-xs text-muted", "–" }
                input {
                    r#type: "number",
                    min: "0",
                    placeholder: t("smart.val.max_secs"),
                    class: "ow-smart-ctrl w-20 rounded-md border border-line-strong bg-surface-2 px-3 py-2 text-sm text-fg",
                    value: "{max_s}",
                    oninput: move |ev| {
                        let parsed = ev.value().trim().parse::<u64>().ok().map(|s| s * 1000);
                        rules.with_mut(|l| if let Some(r) = l.get_mut(idx) {
                            *r = SmartRule::DurationRange { min_ms: lo, max_ms: parsed };
                        });
                        err.set(None);
                    },
                }
                span { class: "text-xs text-muted", "s" }
            }
        }
        SmartRule::Source { provider } => {
            let cur = provider.id();
            rsx! {
                select {
                    class: "ow-smart-ctrl rounded-md border border-line-strong bg-surface-2 px-3 py-2 text-sm text-fg",
                    value: "{cur}",
                    onchange: move |ev| {
                        if let Some(p) = SmartSource::from_id(&ev.value()) {
                            rules.with_mut(|l| if let Some(r) = l.get_mut(idx) {
                                *r = SmartRule::Source { provider: p };
                            });
                        }
                    },
                    for p in SmartSource::ALL {
                        option { value: "{p.id()}", "{p.label()}" }
                    }
                }
            }
        }
    }
}

#[component]
pub fn SmartPlaylistPage(id: String) -> Element {
    let lib = library();
    let nav = navigator();
    let mut edit_open = use_signal(|| false);
    let mut confirm_delete = use_signal(|| false);

    let Some(sp) = lib.smart_playlist(&id).cloned() else {
        return rsx! {
            Page { title: t("detail.playlist"), back: true,
                IllustratedEmpty {
                    icon: "sliders-horizontal",
                    title: t("playlist.not_found.title"),
                    text: t("playlist.not_found.body"),
                    Button {
                        icon: "library",
                        onclick: move |_| { nav.replace(Route::Library { tab: "playlists".into() }); },
                        {t("playlist.not_found.back")}
                    }
                }
            }
        };
    };

    let tracks = evaluate_smart_playlist(&lib, &sp, now_ms());
    let empty = tracks.is_empty();
    let (play_set, shuffle_set) = (tracks.clone(), tracks.clone());
    let preset = sp.fx_preset.clone();
    let (play_preset, shuffle_preset) = (preset.clone(), preset);
    let name = sp.name.to_string();
    let meta = format!(
        "{} · {} · {}",
        t("smart.badge"),
        t_count("common.songs", tracks.len()),
        t("smart.scope_short")
    );
    let del_id = sp.id.to_string();
    let del_name = name.clone();
    let shown_del = name.clone();

    rsx! {
        div { class: "ow-enter ow-page pb-10 pt-4",
            BackButton {}
            DetailHero {
                backdrop: backdrop(&tracks),
                meta,
                art: rsx! { CoverMosaic { mosaic: mosaic(&tracks), size: 176, icon: "sliders-horizontal" } },
                title_slot: rsx! {
                    div { class: "ow-smart-title-wrap flex max-w-full items-center gap-2",
                        Icon { name: "sliders-horizontal", size: 22, class: "flex-none" }
                        h1 { class: "ow-hero-title line-clamp-2 min-w-0 break-words text-fg", "{name}" }
                    }
                },
                actions: rsx! {
                    GradientPlayButton {
                        size: PlaySize::Md,
                        label: t("common.play"),
                        disabled: empty,
                        onclick: move |_| play_playlist_all(&play_set, play_preset.as_ref()),
                    }
                    HeroButton {
                        icon: "shuffle",
                        disabled: empty,
                        onclick: move |_| shuffle_playlist_all(&shuffle_set, shuffle_preset.as_ref()),
                        {t("common.shuffle")}
                    }
                    HeroButton {
                        icon: "pencil",
                        onclick: move |_| edit_open.set(true),
                        {t("smart.edit")}
                    }
                    HeroButton {
                        icon: "trash-2",
                        onclick: move |_| confirm_delete.set(true),
                        {t("smart.delete")}
                    }
                },
            }
            TrackList {
                tracks: tracks.clone(),
                label: name.clone(),
                empty: rsx! {
                    IllustratedEmpty {
                        icon: "sliders-horizontal",
                        title: t("smart.empty.title"),
                        text: t("smart.empty.body"),
                        Button { icon: "pencil", onclick: move |_| edit_open.set(true), {t("smart.edit")} }
                    }
                },
            }
            SmartPlaylistDialog {
                open: edit_open(),
                initial: Some(sp),
                on_close: move |()| edit_open.set(false),
                on_saved: move |_| {},
            }
            Dialog {
                open: confirm_delete(),
                on_close: move |()| confirm_delete.set(false),
                title: t_args("playlist.delete.title", &[("name", &shown_del)]),
                description: Some(t("smart.delete.body")),
                size: DialogSize::Sm,
                footer: Some(rsx! {
                    Button { variant: ButtonVariant::Ghost, onclick: move |_| confirm_delete.set(false), {t("common.cancel")} }
                    Button {
                        variant: ButtonVariant::Danger,
                        icon: "trash-2",
                        onclick: move |_| {
                            let id = del_id.clone();
                            let nm = del_name.clone();
                            update_library(move |l| l.delete_smart_playlist(&id));
                            toast(t_args("playlist.deleted", &[("name", &nm)]));
                            confirm_delete.set(false);
                            nav.replace(Route::Library { tab: "playlists".into() });
                        },
                        {t("playlist.delete.confirm")}
                    }
                }),
                span {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ArtistRef, Playlist};

    fn tr(id: &str, title: &str, artist: &str, dur_ms: u64) -> Track {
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
    fn validate_rejects_zero_limit_empty_artist_and_inverted_duration() {
        assert_eq!(
            validate_smart_playlist("", &[], None),
            Err("smart.err.empty_name")
        );
        assert_eq!(
            validate_smart_playlist("My Mix", &[], Some(0)),
            Err("smart.err.limit_zero")
        );
        assert_eq!(
            validate_smart_playlist(
                "My Mix",
                &[SmartRule::ArtistContains { text: "  ".into() }],
                None
            ),
            Err("smart.err.empty_artist")
        );
        assert_eq!(
            validate_smart_playlist(
                "My Mix",
                &[SmartRule::DurationRange {
                    min_ms: Some(120_000),
                    max_ms: Some(60_000)
                }],
                None
            ),
            Err("smart.err.duration_range")
        );
        assert!(validate_smart_playlist(
            "Valid",
            &[
                SmartRule::LastPlayed {
                    days: 0,
                    within: true
                },
                SmartRule::DurationRange {
                    min_ms: Some(60_000),
                    max_ms: Some(60_000)
                },
            ],
            Some(10)
        )
        .is_ok());
    }

    #[test]
    fn evaluate_handles_all_rules_and_or_sort_limit_and_saved_only() {
        let now = 100 * MS_PER_DAY;
        let t_liked = tr("yt111111111", "Alpha", "Daft Punk", 180_000);
        let t_local = tr("local-1", "Beta", "Miles Davis", 240_000);
        let t_hist_only = tr("yt222222222", "Gamma", "Daft Punk", 200_000);

        let mut lib = Library {
            liked: vec![t_liked.clone()],
            local_files: vec![t_local.clone()],
            playlists: vec![Playlist {
                id: "p1".into(),
                name: "P".into(),
                tracks: vec![t_liked.clone()],
                ..Default::default()
            }],
            ..Default::default()
        };
        lib = lib.record_play(&t_liked, now - 2 * MS_PER_DAY);
        lib = lib.record_play(&t_liked, now - MS_PER_DAY);
        lib = lib.record_play(&t_local, now - 40 * MS_PER_DAY);
        // Played, but NOT saved in liked/local_files/playlists -> must be excluded.
        lib = lib.record_play(&t_hist_only, now - MS_PER_DAY);

        let sp = SmartPlaylist {
            id: "sp1".into(),
            name: "Recent Liked".into(),
            rules: vec![
                SmartRule::Liked { value: true },
                SmartRule::PlayCount {
                    op: CountOp::AtLeast,
                    value: 2,
                },
                SmartRule::LastPlayed {
                    days: 7,
                    within: true,
                },
                SmartRule::ArtistContains {
                    text: "daft".into(),
                },
                SmartRule::DurationRange {
                    min_ms: Some(100_000),
                    max_ms: Some(200_000),
                },
                SmartRule::Source {
                    provider: SmartSource::YouTube,
                },
            ],
            match_all: true,
            sort: Some(SmartSort::PlaysDesc),
            limit: Some(5),
            ..Default::default()
        };
        let res = evaluate_smart_playlist(&lib, &sp, now);
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].id.as_str(), "yt111111111");

        // OR rule matches local track not played within 7 days.
        let sp_or = SmartPlaylist {
            id: "sp2".into(),
            name: "Local or Stale".into(),
            rules: vec![
                SmartRule::Source {
                    provider: SmartSource::Local,
                },
                SmartRule::LastPlayed {
                    days: 7,
                    within: false,
                },
            ],
            match_all: false,
            sort: Some(SmartSort::DurationAsc),
            limit: Some(1),
            ..Default::default()
        };
        let res_or = evaluate_smart_playlist(&lib, &sp_or, now);
        assert_eq!(res_or.len(), 1);
        assert_eq!(res_or[0].id.as_str(), "local-1");
    }

    #[test]
    fn evaluate_10000_tracks_scales_linearly() {
        let mut local_files = Vec::with_capacity(10_000);
        let mut track_stats = Vec::with_capacity(10_000);
        for i in 0..10_000u32 {
            let id = format!("local-{i:05}");
            local_files.push(tr(
                &id,
                &format!("Track {i}"),
                if i % 7 == 0 { "Target Artist" } else { "Other" },
                180_000 + u64::from(i % 60) * 1000,
            ));
            track_stats.push(crate::model::TrackStat {
                id: id.into(),
                plays: i % 5,
                last_played_ms: 50 * MS_PER_DAY,
            });
        }
        let lib = Library {
            local_files,
            track_stats,
            ..Default::default()
        };
        let sp = SmartPlaylist {
            id: "sp-big".into(),
            name: "Big".into(),
            rules: vec![
                SmartRule::ArtistContains {
                    text: "target".into(),
                },
                SmartRule::PlayCount {
                    op: CountOp::AtLeast,
                    value: 2,
                },
            ],
            match_all: true,
            sort: Some(SmartSort::PlaysDesc),
            limit: Some(50),
            ..Default::default()
        };
        let (res, ops) = evaluate_smart_playlist_counted(&lib, &sp, 55 * MS_PER_DAY);
        assert_eq!(res.len(), 50);
        // Linear O(N * rules): at most 10_000 * 2 rule checks (no O(n^2) scans).
        assert!(ops <= 10_000 * 2, "expected linear rule checks, got {ops}");
    }
}
