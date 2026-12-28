/// Version and audio engine (yt-dlp) status.
use dioxus::prelude::*;

use super::rows::{Card, Row, SectionTitle};
use crate::backend::api;
use crate::backend::error::Coded;
use crate::features::onboarding::engine::{self, percent, Engine, ENGINE};
use crate::i18n::{t, t_args};
use crate::ui::{Button, ButtonVariant, ProgressBar, Spinner};

pub fn app_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[derive(Clone, PartialEq)]
enum Update {
    Idle,
    Checking,
    UpToDate,
    Available(String),
    Failed(String),
}

#[component]
fn EngineRow() -> Element {
    use_hook(engine::refresh);
    let update = use_signal(|| Update::Idle);
    let state = ENGINE();
    let (summary, controls) = match state {
        Engine::Checking => (
            rsx! { Spinner { size: 18, label: t("engine.checking") } },
            rsx! {},
        ),
        Engine::Ready { version, managed } => {
            let source = if managed {
                t("engine.source.data_dir")
            } else {
                t("engine.source.path")
            };
            // A yt-dlp found on PATH is not run, so its version is unknown: name only where it is.
            let summary = if version == crate::backend::ytdlp::UNVERIFIED_VERSION {
                source
            } else {
                format!(
                    "{} · {source}",
                    t_args("engine.version", &[("version", &version)])
                )
            };
            (
                rsx! { span { class: "text-sm text-fg", "{summary}" } },
                update_controls(update, version),
            )
        }
        Engine::Missing => (
            rsx! { span { class: "text-sm text-fg", {t("engine.missing")} } },
            install_controls(false),
        ),
        Engine::Installing {
            downloaded, total, ..
        } => (
            rsx! {
                div { class: "w-56",
                    ProgressBar { value: percent(downloaded, total), label: t("engine.preparing") }
                }
            },
            rsx! {},
        ),
        Engine::Failed { message } => (
            rsx! { span { class: "text-sm text-danger-text", "{message}" } },
            install_controls(true),
        ),
    };
    let note = match update() {
        Update::Idle => None,
        Update::Checking => Some(t("engine.checking")),
        Update::UpToDate => Some(t("engine.up_to_date")),
        Update::Available(v) => Some(t_args("engine.update_available", &[("version", &v)])),
        Update::Failed(m) => Some(m),
    };
    rsx! {
        Row { label: t("settings.about.engine"), help: t("settings.about.engine.help"), stack: true,
            div { class: "flex flex-wrap items-center gap-3",
                {summary}
                {controls}
                if let Some(n) = note {
                    span { class: "text-sm text-muted", role: "status", "{n}" }
                }
                if matches!(update(), Update::Available(_)) {
                    Button { icon: "download", onclick: move |_| engine::install(), {t("engine.update")} }
                }
            }
        }
    }
}

fn install_controls(retry: bool) -> Element {
    rsx! {
        Button {
            icon: "download",
            onclick: move |_| engine::install(),
            if retry { {t("engine.retry")} } else { {t("engine.install")} }
        }
        Button {
            variant: ButtonVariant::Secondary,
            icon: "folder-open",
            onclick: move |_| engine::pick_manual(),
            {t("engine.pick_manual")}
        }
    }
}

fn update_controls(mut update: Signal<Update>, version: String) -> Element {
    rsx! {
        Button {
            variant: ButtonVariant::Secondary,
            icon: "refresh-cw",
            loading: update() == Update::Checking,
            onclick: move |_| {
                update.set(Update::Checking);
                let known = Some(version.clone());
                spawn(async move {
                    update.set(match api::ytdlp_check_update(known).await {
                        Ok(c) if c.update_available => Update::Available(c.latest),
                        Ok(_) => Update::UpToDate,
                        Err(e) => Update::Failed(e.user_message()),
                    });
                });
            },
            {t("engine.check_update")}
        }
    }
}

const REPO_URL: &str = if cfg!(target_os = "android") {
    "https://github.com/suyashyadav21/Whytify-mobile"
} else {
    "https://github.com/suyashyadav21/Whytify"
};

#[component]
pub fn About() -> Element {
    let tagline = if cfg!(target_os = "android") {
        "A private, ad-free local and online music player for Android.".to_owned()
    } else {
        t("settings.about.tagline")
    };
    rsx! {
        SectionTitle { title: t("settings.section.about"), intro: tagline.clone(), icon: "info" }
        Card {
            Row { label: "Whytify", help: t_args("settings.about.version", &[("version", app_version())]),
                span { class: "text-sm text-muted", "{tagline}" }
            }
            Row { label: t("settings.about.source"), help: REPO_URL,
                if !cfg!(target_os = "android") {
                    Button {
                        variant: ButtonVariant::Secondary,
                        icon: "external-link",
                        onclick: move |_| {
                            #[cfg(not(target_os = "android"))]
                            let _ = open::that(REPO_URL);
                        },
                        {t("settings.about.open_repo")}
                    }
                }
            }
            if !cfg!(target_os = "android") {
                EngineRow {}
            }
        }
        p { class: "mt-4 text-sm text-muted", {t("settings.about.tos_note")} }
        {diag_experiment_slot()}
    }
}

#[cfg(all(target_os = "android", feature = "lifecycle-diagnostics"))]
fn diag_experiment_slot() -> Element {
    rsx! { DiagExperimentCard {} }
}

#[cfg(not(all(target_os = "android", feature = "lifecycle-diagnostics")))]
fn diag_experiment_slot() -> Element {
    rsx! {}
}

#[cfg(all(target_os = "android", feature = "lifecycle-diagnostics"))]
#[component]
fn DiagExperimentCard() -> Element {
    use crate::lifecycle_diagnostics::{
        experiment_mode, reset_experiment_mode, set_experiment_mode, PerfExperiment,
    };
    let mut active = use_signal(experiment_mode);
    let current = active();
    rsx! {
        div { class: "mt-6", "data-diag-exp-panel": "true",
            Card {
                Row {
                    label: "Diagnostic Rendering Experiment (R7.3N)",
                    help: "In-memory only. Resets to A on process restart. Switching E/E+C remounts the tab wrapper once; settle before measuring.",
                    stack: true,
                    div { class: "flex flex-wrap items-center gap-2",
                        for mode in PerfExperiment::ALL {
                            Button {
                                variant: if current == mode {
                                    ButtonVariant::Primary
                                } else {
                                    ButtonVariant::Secondary
                                },
                                onclick: move |_| {
                                    set_experiment_mode(mode);
                                    active.set(mode);
                                },
                                "{mode.label()}"
                            }
                        }
                        Button {
                            variant: ButtonVariant::Ghost,
                            onclick: move |_| {
                                reset_experiment_mode();
                                active.set(PerfExperiment::A);
                            },
                            "Reset (A)"
                        }
                    }
                    p { class: "mt-2 text-xs text-muted",
                        "Active mode code: {current.code()} ({current.label()})"
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_comes_from_cargo() {
        assert_eq!(app_version(), env!("CARGO_PKG_VERSION"));
        assert!(!app_version().is_empty());
    }
}
