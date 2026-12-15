//! System-wide global hotkeys (opt-in, OFF by default) using `dioxus-desktop`'s dynamic
//! `create_shortcut` / `remove_all_shortcuts` API (`global-hotkey` / Win32 `RegisterHotKey`).
//!
//! No low-level keyboard hooks and no keystroke logging: Windows only delivers explicitly
//! registered combinations.

#![cfg_attr(target_os = "android", allow(dead_code, unused_imports))]

#[cfg(not(target_os = "android"))]
mod desktop_impl {
    use std::collections::HashMap;
    use std::str::FromStr;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Mutex, OnceLock};

    use dioxus::desktop::{use_window, DesktopContext, HotKeyState};
    use dioxus::prelude::*;
    use global_hotkey::hotkey::{Code, HotKey, Modifiers};
    use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

    use crate::i18n::{t, t_args};
    use crate::player::controller as ctl;
    use crate::store::{self, GlobalHotkeyAction};

    /// True while the user is actively recording a new global shortcut in Settings.
    /// Stored in an atomic so the OS hotkey callback never touches Dioxus runtime state.
    static RECORDING: AtomicBool = AtomicBool::new(false);

    static HOTKEY_TX: OnceLock<Mutex<Option<UnboundedSender<GlobalHotkeyAction>>>> =
        OnceLock::new();

    pub fn set_recording(recording: bool) {
        RECORDING.store(recording, Ordering::Relaxed);
    }

    pub fn is_recording() -> bool {
        RECORDING.load(Ordering::Relaxed)
    }

    /// Latest per-action validation or OS registration errors (cleared on disable).
    pub static HOTKEY_ERRORS: GlobalSignal<HashMap<GlobalHotkeyAction, String>> =
        Signal::global(HashMap::new);

    pub fn default_combo(action: GlobalHotkeyAction) -> &'static str {
        match action {
            GlobalHotkeyAction::PlayPause => "Ctrl+Alt+Space",
            GlobalHotkeyAction::Next => "Ctrl+Alt+ArrowRight",
            GlobalHotkeyAction::Previous => "Ctrl+Alt+ArrowLeft",
            GlobalHotkeyAction::VolumeUp => "Ctrl+Alt+ArrowUp",
            GlobalHotkeyAction::VolumeDown => "Ctrl+Alt+ArrowDown",
            GlobalHotkeyAction::Mute => "Ctrl+Alt+End",
            GlobalHotkeyAction::ShowHide => "Ctrl+Alt+Home",
        }
    }

    pub fn suggested_defaults() -> HashMap<GlobalHotkeyAction, String> {
        GlobalHotkeyAction::ALL
            .into_iter()
            .map(|a| (a, default_combo(a).to_owned()))
            .collect()
    }

    pub fn action_label_key(action: GlobalHotkeyAction) -> &'static str {
        match action {
            GlobalHotkeyAction::PlayPause => "shortcuts.play_pause",
            GlobalHotkeyAction::Next => "shortcuts.global.next",
            GlobalHotkeyAction::Previous => "shortcuts.global.previous",
            GlobalHotkeyAction::VolumeUp => "shortcuts.global.volume_up",
            GlobalHotkeyAction::VolumeDown => "shortcuts.global.volume_down",
            GlobalHotkeyAction::Mute => "shortcuts.mute",
            GlobalHotkeyAction::ShowHide => "shortcuts.global.show_hide",
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct ParsedCombo {
        pub ctrl: bool,
        pub alt: bool,
        pub shift: bool,
        pub code: Code,
    }

    impl ParsedCombo {
        pub fn format(self) -> String {
            let mut parts: Vec<&'static str> = Vec::new();
            if self.ctrl {
                parts.push("Ctrl");
            }
            if self.alt {
                parts.push("Alt");
            }
            if self.shift {
                parts.push("Shift");
            }
            let mut out = parts.join("+");
            if !out.is_empty() {
                out.push('+');
            }
            out.push_str(code_to_str(self.code));
            out
        }

        pub fn to_hotkey(self) -> HotKey {
            let mut mods = Modifiers::empty();
            if self.ctrl {
                mods |= Modifiers::CONTROL;
            }
            if self.alt {
                mods |= Modifiers::ALT;
            }
            if self.shift {
                mods |= Modifiers::SHIFT;
            }
            HotKey::new(if mods.is_empty() { None } else { Some(mods) }, self.code)
        }
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum ComboError {
        Empty,
        InvalidFormat,
        NeedsModifier,
        WinKeyReserved,
        MediaKey,
        ReservedSystem,
        InAppConflict(&'static str),
        Duplicate(GlobalHotkeyAction),
    }

    impl ComboError {
        pub fn user_message(&self) -> String {
            match self {
                Self::Empty => String::new(),
                Self::InvalidFormat => t("shortcuts.global.err.invalid"),
                Self::NeedsModifier => t("shortcuts.global.err.modifier"),
                Self::WinKeyReserved => t("shortcuts.global.err.win_key"),
                Self::MediaKey => t("shortcuts.global.err.media_key"),
                Self::ReservedSystem => t("shortcuts.global.err.reserved"),
                Self::InAppConflict(label_key) => {
                    let name = t(label_key);
                    t_args("shortcuts.global.err.in_app", &[("name", &name)])
                }
                Self::Duplicate(other) => {
                    let name = t(action_label_key(*other));
                    t_args("shortcuts.global.err.duplicate", &[("name", &name)])
                }
            }
        }
    }

    fn is_media_code(code: Code) -> bool {
        matches!(
            code,
            Code::MediaPlayPause
                | Code::MediaTrackNext
                | Code::MediaTrackPrevious
                | Code::MediaStop
                | Code::AudioVolumeUp
                | Code::AudioVolumeDown
                | Code::AudioVolumeMute
        )
    }

    fn code_to_str(code: Code) -> &'static str {
        match code {
            Code::Space => "Space",
            Code::ArrowLeft => "ArrowLeft",
            Code::ArrowRight => "ArrowRight",
            Code::ArrowUp => "ArrowUp",
            Code::ArrowDown => "ArrowDown",
            Code::Home => "Home",
            Code::End => "End",
            Code::PageUp => "PageUp",
            Code::PageDown => "PageDown",
            Code::Insert => "Insert",
            Code::Delete => "Delete",
            Code::Backspace => "Backspace",
            Code::Enter => "Enter",
            Code::Tab => "Tab",
            Code::Escape => "Escape",
            Code::PrintScreen => "PrintScreen",
            Code::KeyA => "KeyA",
            Code::KeyB => "KeyB",
            Code::KeyC => "KeyC",
            Code::KeyD => "KeyD",
            Code::KeyE => "KeyE",
            Code::KeyF => "KeyF",
            Code::KeyG => "KeyG",
            Code::KeyH => "KeyH",
            Code::KeyI => "KeyI",
            Code::KeyJ => "KeyJ",
            Code::KeyK => "KeyK",
            Code::KeyL => "KeyL",
            Code::KeyM => "KeyM",
            Code::KeyN => "KeyN",
            Code::KeyO => "KeyO",
            Code::KeyP => "KeyP",
            Code::KeyQ => "KeyQ",
            Code::KeyR => "KeyR",
            Code::KeyS => "KeyS",
            Code::KeyT => "KeyT",
            Code::KeyU => "KeyU",
            Code::KeyV => "KeyV",
            Code::KeyW => "KeyW",
            Code::KeyX => "KeyX",
            Code::KeyY => "KeyY",
            Code::KeyZ => "KeyZ",
            Code::Digit0 => "Digit0",
            Code::Digit1 => "Digit1",
            Code::Digit2 => "Digit2",
            Code::Digit3 => "Digit3",
            Code::Digit4 => "Digit4",
            Code::Digit5 => "Digit5",
            Code::Digit6 => "Digit6",
            Code::Digit7 => "Digit7",
            Code::Digit8 => "Digit8",
            Code::Digit9 => "Digit9",
            Code::F1 => "F1",
            Code::F2 => "F2",
            Code::F3 => "F3",
            Code::F4 => "F4",
            Code::F5 => "F5",
            Code::F6 => "F6",
            Code::F7 => "F7",
            Code::F8 => "F8",
            Code::F9 => "F9",
            Code::F10 => "F10",
            Code::F11 => "F11",
            Code::F12 => "F12",
            _ => "Unknown",
        }
    }

    fn parse_code(token: &str) -> Option<Code> {
        let t = token.trim();
        if let Ok(c) = Code::from_str(t) {
            return Some(c);
        }
        match t.to_ascii_lowercase().as_str() {
            "space" => Some(Code::Space),
            "left" | "arrowleft" => Some(Code::ArrowLeft),
            "right" | "arrowright" => Some(Code::ArrowRight),
            "up" | "arrowup" => Some(Code::ArrowUp),
            "down" | "arrowdown" => Some(Code::ArrowDown),
            "home" => Some(Code::Home),
            "end" => Some(Code::End),
            "pageup" => Some(Code::PageUp),
            "pagedown" => Some(Code::PageDown),
            "ins" | "insert" => Some(Code::Insert),
            "del" | "delete" => Some(Code::Delete),
            "esc" | "escape" => Some(Code::Escape),
            "printscreen" | "prtsc" => Some(Code::PrintScreen),
            s if s.len() == 1 && s.as_bytes()[0].is_ascii_alphabetic() => {
                let upper = s.to_ascii_uppercase();
                Code::from_str(&format!("Key{upper}")).ok()
            }
            s if s.len() == 1 && s.as_bytes()[0].is_ascii_digit() => {
                Code::from_str(&format!("Digit{s}")).ok()
            }
            _ => None,
        }
    }

    fn validate_parsed(c: ParsedCombo) -> Result<ParsedCombo, ComboError> {
        if is_media_code(c.code) {
            return Err(ComboError::MediaKey);
        }
        if c.code == Code::PrintScreen {
            return Err(ComboError::ReservedSystem);
        }
        if !c.ctrl && !c.alt {
            return Err(ComboError::NeedsModifier);
        }
        // Reserved OS and common desktop/editor shortcuts.
        let ctrl_only = c.ctrl && !c.alt && !c.shift;
        let alt_only = c.alt && !c.ctrl && !c.shift;
        let reserved = (ctrl_only
            && matches!(
                c.code,
                Code::KeyC
                    | Code::KeyV
                    | Code::KeyX
                    | Code::KeyZ
                    | Code::KeyY
                    | Code::KeyA
                    | Code::KeyS
                    | Code::KeyP
                    | Code::Escape
            ))
            || (alt_only && matches!(c.code, Code::F4 | Code::Tab | Code::Escape | Code::Space))
            || (c.ctrl && c.shift && !c.alt && c.code == Code::Escape)
            || (c.ctrl && c.alt && !c.shift && c.code == Code::Delete);
        if reserved {
            return Err(ComboError::ReservedSystem);
        }
        // Existing in-app shortcuts (from shortcut_list.rs).
        if ctrl_only {
            let conflict = match c.code {
                Code::KeyK => Some("shortcuts.palette"),
                Code::KeyL => Some("shortcuts.like"),
                Code::KeyF => Some("shortcuts.search"),
                Code::KeyB => Some("shortcuts.visualizer"),
                Code::KeyM => Some("shortcuts.mini"),
                Code::KeyQ => Some("shortcuts.queue"),
                _ => None,
            };
            if let Some(lbl) = conflict {
                return Err(ComboError::InAppConflict(lbl));
            }
        }
        if alt_only && c.code == Code::ArrowLeft {
            return Err(ComboError::InAppConflict("shortcuts.back"));
        }
        Ok(c)
    }

    pub fn parse_and_validate_combo(raw: &str) -> Result<ParsedCombo, ComboError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(ComboError::Empty);
        }
        let mut ctrl = false;
        let mut alt = false;
        let mut shift = false;
        let mut key: Option<Code> = None;
        for part in trimmed.split('+') {
            let p = part.trim();
            if p.is_empty() {
                return Err(ComboError::InvalidFormat);
            }
            match p.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => ctrl = true,
                "alt" => alt = true,
                "shift" => shift = true,
                "win" | "super" | "meta" | "cmd" => return Err(ComboError::WinKeyReserved),
                _ => {
                    if key.is_some() {
                        return Err(ComboError::InvalidFormat);
                    }
                    key = Some(parse_code(p).ok_or(ComboError::InvalidFormat)?);
                }
            }
        }
        let code = key.ok_or(ComboError::InvalidFormat)?;
        validate_parsed(ParsedCombo {
            ctrl,
            alt,
            shift,
            code,
        })
    }

    /// Convert a browser `KeyboardEvent` (`code` + modifiers) into a validated canonical physical
    /// combo string. Returns `None` for bare modifier keys so the recorder waits for the main key.
    pub fn from_browser_key_event(
        ctrl: bool,
        alt: bool,
        shift: bool,
        meta: bool,
        code_str: &str,
    ) -> Option<Result<String, ComboError>> {
        if matches!(
            code_str,
            "ControlLeft"
                | "ControlRight"
                | "AltLeft"
                | "AltRight"
                | "ShiftLeft"
                | "ShiftRight"
                | "MetaLeft"
                | "MetaRight"
        ) {
            return None;
        }
        if meta {
            return Some(Err(ComboError::WinKeyReserved));
        }
        let Some(code) = parse_code(code_str) else {
            return Some(Err(ComboError::InvalidFormat));
        };
        Some(
            validate_parsed(ParsedCombo {
                ctrl,
                alt,
                shift,
                code,
            })
            .map(ParsedCombo::format),
        )
    }

    pub fn should_suppress_dispatch(recording: bool) -> bool {
        recording
    }

    pub trait HotkeyRegistrar {
        fn register(&mut self, action: GlobalHotkeyAction, hotkey: HotKey) -> Result<(), String>;
        fn unregister_all(&mut self);
    }

    /// Build the OS hotkey callback. Must remain 100% Dioxus-runtime-free because
    /// `dioxus-desktop::create_shortcut` invokes it directly from the event loop.
    pub fn make_shortcut_callback(
        action: GlobalHotkeyAction,
        tx: UnboundedSender<GlobalHotkeyAction>,
    ) -> impl FnMut(HotKeyState) + 'static {
        move |state| {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                if state != HotKeyState::Pressed || should_suppress_dispatch(is_recording()) {
                    return;
                }
                #[cfg(debug_assertions)]
                eprintln!("[hotkey] callback action={action:?}");
                let _ = tx.send(action);
            }));
        }
    }

    struct DesktopRegistrar {
        window: DesktopContext,
        tx: UnboundedSender<GlobalHotkeyAction>,
    }

    impl HotkeyRegistrar for DesktopRegistrar {
        fn register(&mut self, action: GlobalHotkeyAction, hotkey: HotKey) -> Result<(), String> {
            let cb = make_shortcut_callback(action, self.tx.clone());
            self.window
                .create_shortcut(hotkey, cb)
                .map(|_| ())
                .map_err(|_| t("shortcuts.global.err.taken"))
        }

        fn unregister_all(&mut self) {
            self.window.remove_all_shortcuts();
        }
    }

    pub trait HotkeyDispatcher {
        fn toggle_pause(&mut self);
        fn next(&mut self);
        fn previous(&mut self);
        fn volume_by(&mut self, delta: f64);
        fn toggle_mute(&mut self);
        fn toggle_show_hide(&mut self);
    }

    struct LiveDispatcher<'a> {
        window: &'a DesktopContext,
    }

    impl HotkeyDispatcher for LiveDispatcher<'_> {
        fn toggle_pause(&mut self) {
            ctl::toggle_pause_from(ctl::PauseSource::GlobalHotkey);
        }
        fn next(&mut self) {
            ctl::next();
        }
        fn previous(&mut self) {
            ctl::previous();
        }
        fn volume_by(&mut self, delta: f64) {
            ctl::volume_by(delta);
        }
        fn toggle_mute(&mut self) {
            ctl::toggle_mute();
        }
        fn toggle_show_hide(&mut self) {
            crate::features::shell::window::toggle_show_hide(self.window);
        }
    }

    pub fn dispatch_action_with(action: GlobalHotkeyAction, d: &mut impl HotkeyDispatcher) {
        #[cfg(debug_assertions)]
        eprintln!("[hotkey] dispatch action={action:?}");
        match action {
            GlobalHotkeyAction::PlayPause => d.toggle_pause(),
            GlobalHotkeyAction::Next => d.next(),
            GlobalHotkeyAction::Previous => d.previous(),
            GlobalHotkeyAction::VolumeUp => d.volume_by(0.05),
            GlobalHotkeyAction::VolumeDown => d.volume_by(-0.05),
            GlobalHotkeyAction::Mute => d.toggle_mute(),
            GlobalHotkeyAction::ShowHide => d.toggle_show_hide(),
        }
    }

    pub fn dispatch_action(action: GlobalHotkeyAction, window: &DesktopContext) {
        let mut live = LiveDispatcher { window };
        dispatch_action_with(action, &mut live);
    }

    /// Synchronize OS global hotkeys with `enabled` and `bindings`.
    /// Always unregisters existing shortcuts first; records per-binding errors without aborting others.
    pub fn sync_hotkeys(
        registrar: &mut impl HotkeyRegistrar,
        enabled: bool,
        bindings: &HashMap<GlobalHotkeyAction, String>,
    ) -> HashMap<GlobalHotkeyAction, String> {
        registrar.unregister_all();
        let mut errors = HashMap::new();
        if !enabled {
            return errors;
        }
        let mut seen: HashMap<String, GlobalHotkeyAction> = HashMap::new();
        for action in GlobalHotkeyAction::ALL {
            let Some(raw) = bindings.get(&action).map(String::as_str) else {
                continue;
            };
            if raw.trim().is_empty() {
                continue;
            }
            let parsed = match parse_and_validate_combo(raw) {
                Ok(p) => p,
                Err(e) => {
                    errors.insert(action, e.user_message());
                    continue;
                }
            };
            let canonical = parsed.format();
            if let Some(&first_action) = seen.get(&canonical) {
                errors.insert(action, ComboError::Duplicate(first_action).user_message());
                continue;
            }
            seen.insert(canonical, action);
            if let Err(msg) = registrar.register(action, parsed.to_hotkey()) {
                errors.insert(action, msg);
            }
        }
        errors
    }

    /// Apply current settings to the live `DesktopContext` immediately without restart.
    pub fn apply_to_window(window: &DesktopContext) {
        let tx = HOTKEY_TX
            .get()
            .and_then(|cell| cell.lock().ok().and_then(|g| g.clone()));
        let Some(tx) = tx else {
            return;
        };
        let cfg = store::settings().get();
        let mut reg = DesktopRegistrar {
            window: window.clone(),
            tx,
        };
        let errs = sync_hotkeys(&mut reg, cfg.global_hotkeys_enabled, &cfg.global_hotkeys);
        *HOTKEY_ERRORS.write() = errs;
    }

    /// Mount once inside `Shell`: keeps global hotkeys synced on startup and on setting changes,
    /// and dispatches queued hotkey actions inside the Dioxus runtime.
    #[component]
    pub fn GlobalHotkeysHost() -> Element {
        let window = use_window();
        use_hook(move || {
            let (tx, mut rx) = unbounded_channel::<GlobalHotkeyAction>();
            let cell = HOTKEY_TX.get_or_init(|| Mutex::new(None));
            if let Ok(mut guard) = cell.lock() {
                *guard = Some(tx);
            }
            apply_to_window(&window);
            let win = window.clone();
            spawn(async move {
                while let Some(action) = rx.recv().await {
                    dispatch_action(action, &win);
                }
            });
        });
        rsx! {}
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[derive(Default)]
        struct FakeRegistrar {
            registered: Vec<(GlobalHotkeyAction, HotKey)>,
            unregister_calls: usize,
            fail_for: Option<GlobalHotkeyAction>,
        }

        impl HotkeyRegistrar for FakeRegistrar {
            fn register(
                &mut self,
                action: GlobalHotkeyAction,
                hotkey: HotKey,
            ) -> Result<(), String> {
                if self.fail_for == Some(action) {
                    return Err("already in use".into());
                }
                self.registered.push((action, hotkey));
                Ok(())
            }
            fn unregister_all(&mut self) {
                self.unregister_calls += 1;
                self.registered.clear();
            }
        }

        #[test]
        fn combo_parser_and_formatter_round_trip_physical_codes() {
            for raw in [
                "Ctrl+Alt+Space",
                "Ctrl+Alt+ArrowRight",
                "Ctrl+Alt+Shift+KeyM",
                "Ctrl+Alt+End",
                "Ctrl+Alt+Home",
            ] {
                let parsed = parse_and_validate_combo(raw).unwrap();
                assert_eq!(parsed.format(), raw);
            }
        }

        #[test]
        fn validation_rejects_bare_shift_only_win_media_reserved_and_in_app_conflicts() {
            assert_eq!(
                parse_and_validate_combo("Space"),
                Err(ComboError::NeedsModifier)
            );
            assert_eq!(
                parse_and_validate_combo("Shift+KeyA"),
                Err(ComboError::NeedsModifier)
            );
            assert_eq!(
                parse_and_validate_combo("Win+KeyL"),
                Err(ComboError::WinKeyReserved)
            );
            assert_eq!(
                parse_and_validate_combo("Ctrl+MediaPlayPause"),
                Err(ComboError::MediaKey)
            );
            assert_eq!(
                parse_and_validate_combo("Ctrl+Alt+PrintScreen"),
                Err(ComboError::ReservedSystem)
            );
            for res in [
                "Ctrl+KeyC",
                "Ctrl+KeyV",
                "Alt+F4",
                "Alt+Tab",
                "Alt+Space",
                "Alt+Escape",
                "Ctrl+Escape",
                "Ctrl+Shift+Escape",
                "Ctrl+Alt+Delete",
            ] {
                assert_eq!(
                    parse_and_validate_combo(res),
                    Err(ComboError::ReservedSystem),
                    "{res}"
                );
            }
            assert_eq!(
                parse_and_validate_combo("Ctrl+KeyL"),
                Err(ComboError::InAppConflict("shortcuts.like"))
            );
            assert_eq!(
                parse_and_validate_combo("Ctrl+KeyK"),
                Err(ComboError::InAppConflict("shortcuts.palette"))
            );
            assert_eq!(
                parse_and_validate_combo("Alt+ArrowLeft"),
                Err(ComboError::InAppConflict("shortcuts.back"))
            );
        }

        #[test]
        fn duplicate_detection_per_binding_failure_and_disable_lifecycle() {
            let mut reg = FakeRegistrar {
                fail_for: Some(GlobalHotkeyAction::Next),
                ..Default::default()
            };
            let mut map = HashMap::new();
            map.insert(GlobalHotkeyAction::PlayPause, "Ctrl+Alt+Space".into());
            map.insert(GlobalHotkeyAction::Next, "Ctrl+Alt+ArrowRight".into());
            map.insert(GlobalHotkeyAction::Previous, "Ctrl+Alt+Space".into()); // dup of PlayPause

            let errs = sync_hotkeys(&mut reg, true, &map);
            // Next failed OS registration; Previous failed duplicate; PlayPause still registered!
            assert!(errs.contains_key(&GlobalHotkeyAction::Next));
            assert!(errs.contains_key(&GlobalHotkeyAction::Previous));
            assert!(!errs.contains_key(&GlobalHotkeyAction::PlayPause));
            assert_eq!(reg.registered.len(), 1);
            assert_eq!(reg.registered[0].0, GlobalHotkeyAction::PlayPause);

            // Disabling unregisters all and clears errors.
            let errs2 = sync_hotkeys(&mut reg, false, &map);
            assert!(errs2.is_empty());
            assert!(reg.registered.is_empty());
            assert_eq!(reg.unregister_calls, 2);
        }

        #[test]
        fn recording_flag_suppresses_dispatch_and_browser_code_maps_physically() {
            assert!(should_suppress_dispatch(true));
            assert!(!should_suppress_dispatch(false));
            assert_eq!(
                from_browser_key_event(true, true, false, false, "ControlLeft"),
                None
            );
            assert_eq!(
                from_browser_key_event(true, true, false, false, "KeyM"),
                Some(Ok("Ctrl+Alt+KeyM".into()))
            );
        }

        static TEST_REC_LOCK: Mutex<()> = Mutex::new(());

        #[test]
        fn production_callback_runs_safely_outside_dioxus_runtime() {
            let _g = TEST_REC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            set_recording(false);
            let (tx, mut rx) = unbounded_channel();
            let actions = GlobalHotkeyAction::ALL;

            std::thread::spawn(move || {
                for action in actions {
                    let mut cb = make_shortcut_callback(action, tx.clone());
                    cb(HotKeyState::Released);
                    cb(HotKeyState::Pressed);
                }
            })
            .join()
            .expect("callback must not panic outside Dioxus runtime");

            let mut received = Vec::new();
            while let Ok(a) = rx.try_recv() {
                received.push(a);
            }
            assert_eq!(received, GlobalHotkeyAction::ALL.to_vec());
        }

        #[test]
        fn recording_atomic_suppresses_production_callback() {
            let _g = TEST_REC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let (tx, mut rx) = unbounded_channel();
            set_recording(true);
            std::thread::spawn({
                let tx = tx.clone();
                move || {
                    let mut cb = make_shortcut_callback(GlobalHotkeyAction::PlayPause, tx);
                    cb(HotKeyState::Pressed);
                }
            })
            .join()
            .unwrap();
            assert!(rx.try_recv().is_err());

            set_recording(false);
            std::thread::spawn(move || {
                let mut cb = make_shortcut_callback(GlobalHotkeyAction::PlayPause, tx);
                cb(HotKeyState::Pressed);
            })
            .join()
            .unwrap();
            assert_eq!(rx.try_recv(), Ok(GlobalHotkeyAction::PlayPause));
        }

        #[test]
        fn consumer_dispatches_every_action_in_order() {
            #[derive(Default)]
            struct FakeDispatcher {
                log: Vec<&'static str>,
                vol_deltas: Vec<f64>,
            }
            impl HotkeyDispatcher for FakeDispatcher {
                fn toggle_pause(&mut self) {
                    self.log.push("toggle_pause");
                }
                fn next(&mut self) {
                    self.log.push("next");
                }
                fn previous(&mut self) {
                    self.log.push("previous");
                }
                fn volume_by(&mut self, delta: f64) {
                    self.log.push("volume_by");
                    self.vol_deltas.push(delta);
                }
                fn toggle_mute(&mut self) {
                    self.log.push("toggle_mute");
                }
                fn toggle_show_hide(&mut self) {
                    self.log.push("toggle_show_hide");
                }
            }

            let _g = TEST_REC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            set_recording(false);
            let (tx, mut rx) = unbounded_channel();
            for action in GlobalHotkeyAction::ALL {
                let mut cb = make_shortcut_callback(action, tx.clone());
                cb(HotKeyState::Pressed);
            }
            drop(tx);

            let mut disp = FakeDispatcher::default();
            while let Some(action) = rx.blocking_recv() {
                dispatch_action_with(action, &mut disp);
            }

            assert_eq!(
                disp.log,
                vec![
                    "toggle_pause",
                    "next",
                    "previous",
                    "volume_by",
                    "volume_by",
                    "toggle_mute",
                    "toggle_show_hide",
                ]
            );
            assert_eq!(disp.vol_deltas, vec![0.05, -0.05]);
        }

        #[cfg(windows)]
        #[test]
        #[ignore = "registers a real OS hotkey via Win32 RegisterHotKey"]
        fn real_os_register_hotkey_blocks_duplicate_and_releases_on_unregister() {
            use global_hotkey::GlobalHotKeyManager;

            let hk = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::F12);
            let mgr1 = GlobalHotKeyManager::new().unwrap();
            let mgr2 = GlobalHotKeyManager::new().unwrap();
            mgr1.register(hk).unwrap();
            // Second registration of the same combo must fail while active.
            assert!(mgr2.register(hk).is_err());
            // Unregistering frees the combo so registration succeeds again.
            mgr1.unregister(hk).unwrap();
            mgr2.register(hk).unwrap();
            mgr2.unregister(hk).unwrap();
        }
    }
}

#[cfg(not(target_os = "android"))]
pub use desktop_impl::*;

#[cfg(target_os = "android")]
mod android_stub {
    use crate::store::GlobalHotkeyAction;
    use dioxus::html::input_data::keyboard_types::{Code as HtmlCode, Key, Modifiers};
    use dioxus::mobile::DesktopContext;
    use dioxus::prelude::*;
    use std::collections::HashMap;

    pub static HOTKEY_ERRORS: GlobalSignal<HashMap<GlobalHotkeyAction, String>> =
        Signal::global(HashMap::new);

    pub fn set_recording(_recording: bool) {}
    pub fn default_combo(_action: GlobalHotkeyAction) -> &'static str {
        ""
    }
    pub fn suggested_defaults() -> HashMap<GlobalHotkeyAction, String> {
        HashMap::new()
    }
    pub fn action_label_key(_action: GlobalHotkeyAction) -> &'static str {
        ""
    }
    pub struct ComboError;
    impl ComboError {
        pub fn user_message(&self) -> String {
            String::new()
        }
    }

    pub fn from_browser_key_event(
        _ctrl: bool,
        _alt: bool,
        _shift: bool,
        _meta: bool,
        _code_str: &str,
    ) -> Option<Result<String, ComboError>> {
        None
    }
    pub fn apply_to_window(_window: &DesktopContext) {}

    #[component]
    pub fn GlobalHotkeysHost() -> Element {
        rsx! {}
    }
}

#[cfg(target_os = "android")]
pub use android_stub::*;
