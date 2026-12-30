//! Android platform integration: app-private directories via JNI (`ndk_context`) and bridges for
//! Media3 playback and Storage Access Framework (SAF) file selection.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

pub use crate::player::native_bridge::AndroidEvent;
use crate::player::native_bridge::EventChannel;
use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::sys::{jint, jlong};
use jni::{JNIEnv, JavaVM};
use tokio::sync::mpsc::UnboundedReceiver;

static FILES_DIR: OnceLock<PathBuf> = OnceLock::new();
static CACHE_DIR: OnceLock<PathBuf> = OnceLock::new();
static BRIDGE_CLASS: OnceLock<GlobalRef> = OnceLock::new();
static EVENT_TX: EventChannel = EventChannel::new();
static NEXT_LOCAL_LIBRARY_REQUEST: AtomicU64 = AtomicU64::new(1);

pub fn init_event_channel() -> UnboundedReceiver<AndroidEvent> {
    let rx = EVENT_TX.subscribe();
    media3_connect();
    rx
}

pub fn media3_connect() {
    with_bridge(|env, cls, ctx| {
        let _ = env.call_static_method(
            cls,
            "connect",
            "(Landroid/content/Context;)V",
            &[JValue::Object(ctx)],
        );
    });
}

fn emit_event(ev: AndroidEvent) {
    EVENT_TX.emit(ev);
}

fn query_context_dir(method: &str) -> Option<PathBuf> {
    let ctx = ndk_context::android_context();
    let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) }.ok()?;
    let mut env = vm.attach_current_thread().ok()?;
    env.with_local_frame(16, |env| -> jni::errors::Result<PathBuf> {
        let context = unsafe { JObject::from_raw(ctx.context().cast()) };
        let file = env
            .call_method(&context, method, "()Ljava/io/File;", &[])?
            .l()?;
        let path = env
            .call_method(&file, "getAbsolutePath", "()Ljava/lang/String;", &[])?
            .l()?;
        let path = JString::from(path);
        let path: String = env.get_string(&path)?.into();
        Ok(PathBuf::from(path))
    })
    .map_err(|error| {
        let _ = env.exception_clear();
        error
    })
    .ok()
}

/// Returns Android's app-private files directory (`Context.getFilesDir()`), cached for the process.
pub fn files_dir() -> PathBuf {
    FILES_DIR
        .get_or_init(|| {
            query_context_dir("getFilesDir")
                .expect("Android app-private files directory unavailable")
        })
        .clone()
}

/// Returns Android's app-private cache directory (`Context.getCacheDir()`), cached for the process.
pub fn cache_dir() -> PathBuf {
    CACHE_DIR
        .get_or_init(|| {
            query_context_dir("getCacheDir").unwrap_or_else(|| files_dir().join("cache"))
        })
        .clone()
}

fn bridge_class<'local>(
    env: &mut JNIEnv<'local>,
    context: &JObject<'local>,
) -> Option<JClass<'local>> {
    if let Some(g) = BRIDGE_CLASS.get() {
        let obj = env.new_local_ref(g.as_obj()).ok()?;
        return Some(JClass::from(obj));
    }
    let loader = env
        .call_method(context, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])
        .ok()?
        .l()
        .ok()?;
    let cls_name = env
        .new_string("com.suyashyadav21.whytify.poc.WhytifyAudioBridge")
        .ok()?;
    let cls_obj = env
        .call_method(
            &loader,
            "loadClass",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            &[JValue::Object(&cls_name)],
        )
        .ok()?
        .l()
        .ok()?;
    if let Ok(global) = env.new_global_ref(&cls_obj) {
        let _ = BRIDGE_CLASS.set(global);
    }
    Some(JClass::from(cls_obj))
}

fn with_bridge<F>(f: F)
where
    F: FnOnce(&mut JNIEnv<'_>, &JClass<'_>, &JObject<'_>),
{
    let ctx = ndk_context::android_context();
    let Ok(vm) = (unsafe { JavaVM::from_raw(ctx.vm().cast()) }) else {
        return;
    };
    let Ok(mut env) = vm.attach_current_thread() else {
        return;
    };
    let _ = env.with_local_frame(32, |env| -> jni::errors::Result<()> {
        // ndk_context owns this Activity reference; JObject is a non-owning wrapper.
        let context = unsafe { JObject::from_raw(ctx.context().cast()) };
        if let Some(cls) = bridge_class(env, &context) {
            f(env, &cls, &context);
        }
        // Do not leave Java exceptions pending on an attached Rust worker.
        if env.exception_check()? {
            env.exception_clear()?;
        }
        Ok(())
    });
}

/// Builds a `rustls::ClientConfig` backed by `webpki_roots::TLS_SERVER_ROOTS` so `reqwest 0.13`
/// (`ytmapi-rs`) works on Android without requiring `rustls-platform-verifier` Kotlin setup.
pub fn rustls_client_config() -> rustls::ClientConfig {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("rustls default protocol versions")
        .with_root_certificates(roots)
        .with_no_client_auth()
}

pub(crate) fn apply_dom(payload: &str) {
    let script = payload.to_owned();
    with_bridge(|env, cls, ctx| {
        let Ok(j_script) = env.new_string(&script) else {
            return;
        };
        let _ = env.call_static_method(
            cls,
            "applyDom",
            "(Landroid/content/Context;Ljava/lang/String;)V",
            &[JValue::Object(ctx), JValue::Object(&j_script)],
        );
    });
}

pub fn media3_load(
    gen: u64,
    uri: &str,
    play: bool,
    start_ms: u64,
    title: &str,
    artist: &str,
    album: &str,
    artwork_url: &str,
) {
    if gen == 0 || gen > i64::MAX as u64 || start_ms > i64::MAX as u64 {
        return;
    }
    with_bridge(|env, cls, ctx| {
        let Ok(j_uri) = env.new_string(uri) else {
            return;
        };
        let Ok(j_title) = env.new_string(title) else {
            return;
        };
        let Ok(j_artist) = env.new_string(artist) else {
            return;
        };
        let Ok(j_album) = env.new_string(album) else {
            return;
        };
        let Ok(j_artwork) = env.new_string(artwork_url) else {
            return;
        };
        let _ = env.call_static_method(
            cls,
            "load",
            "(Landroid/content/Context;JLjava/lang/String;ZJLjava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
            &[
                JValue::Object(ctx),
                JValue::Long(gen as jlong),
                JValue::Object(&j_uri),
                JValue::Bool(u8::from(play)),
                JValue::Long(start_ms as jlong),
                JValue::Object(&j_title),
                JValue::Object(&j_artist),
                JValue::Object(&j_album),
                JValue::Object(&j_artwork),
            ],
        );
    });
}

pub fn media3_set_capabilities(can_next: bool, can_prev: bool) {
    with_bridge(|env, cls, _ctx| {
        let _ = env.call_static_method(
            cls,
            "setQueueCapabilities",
            "(ZZ)V",
            &[
                JValue::Bool(u8::from(can_next)),
                JValue::Bool(u8::from(can_prev)),
            ],
        );
    });
}

pub fn media3_play() {
    with_bridge(|env, cls, ctx| {
        let _ = env.call_static_method(
            cls,
            "play",
            "(Landroid/content/Context;)V",
            &[JValue::Object(ctx)],
        );
    });
}

pub fn media3_pause() {
    with_bridge(|env, cls, _ctx| {
        let _ = env.call_static_method(cls, "pause", "()V", &[]);
    });
}

pub fn media3_seek(pos_ms: u64) {
    let clamped = pos_ms.min(i64::MAX as u64) as jlong;
    with_bridge(|env, cls, _ctx| {
        let _ = env.call_static_method(cls, "seekTo", "(J)V", &[JValue::Long(clamped)]);
    });
}

pub fn media3_stop() {
    with_bridge(|env, cls, _ctx| {
        let _ = env.call_static_method(cls, "stopAndRelease", "()V", &[]);
    });
}

pub fn media3_set_stop_on_task_removed(enabled: bool) {
    with_bridge(|env, cls, ctx| {
        let _ = env.call_static_method(
            cls,
            "setStopOnTaskRemoved",
            "(Landroid/content/Context;Z)V",
            &[JValue::Object(ctx), JValue::Bool(u8::from(enabled))],
        );
    });
}

pub fn media3_set_playback_params(speed: f32, pitch: f32) {
    let s = if speed.is_finite() {
        speed.clamp(0.5, 2.0)
    } else {
        1.0
    };
    let p = if pitch.is_finite() {
        pitch.clamp(0.5, 2.0)
    } else {
        1.0
    };
    with_bridge(|env, cls, ctx| {
        let _ = env.call_static_method(
            cls,
            "setPlaybackParams",
            "(Landroid/content/Context;FF)V",
            &[JValue::Object(ctx), JValue::Float(s), JValue::Float(p)],
        );
    });
}

pub fn media3_set_volume(gain: f32) {
    let v = if gain.is_finite() {
        gain.clamp(0.0, 1.0)
    } else {
        1.0
    };
    with_bridge(|env, cls, ctx| {
        let _ = env.call_static_method(
            cls,
            "setVolume",
            "(Landroid/content/Context;F)V",
            &[JValue::Object(ctx), JValue::Float(v)],
        );
    });
}

pub fn media3_set_equalizer(gains_db: &[i8; 10]) {
    let ints: [i32; 10] = gains_db.map(|g| i32::from(g.clamp(-12, 12)));
    with_bridge(|env, cls, _ctx| {
        let Ok(arr) = env.new_int_array(10) else {
            return;
        };
        if env.set_int_array_region(&arr, 0, &ints).is_err() {
            return;
        }
        let _ = env.call_static_method(cls, "setEqualizer", "([I)V", &[JValue::Object(&arr)]);
    });
}

pub fn media3_set_bass_boost(strength: u16) {
    let clamped = i32::from(strength.min(1000));
    with_bridge(|env, cls, _ctx| {
        let _ = env.call_static_method(cls, "setBassBoost", "(I)V", &[JValue::Int(clamped)]);
    });
}

#[allow(dead_code)]
pub fn media3_set_next_item(
    expected_current_gen: u64,
    next_gen: u64,
    uri: &str,
    title: &str,
    artist: &str,
    album: &str,
    artwork_url: &str,
) {
    if expected_current_gen == 0 || next_gen <= expected_current_gen || next_gen > i64::MAX as u64 {
        return;
    }
    with_bridge(|env, cls, ctx| {
        let Ok(j_uri) = env.new_string(uri) else {
            return;
        };
        let Ok(j_title) = env.new_string(title) else {
            return;
        };
        let Ok(j_artist) = env.new_string(artist) else {
            return;
        };
        let Ok(j_album) = env.new_string(album) else {
            return;
        };
        let Ok(j_artwork) = env.new_string(artwork_url) else {
            return;
        };
        let _ = env.call_static_method(
            cls,
            "setNextItem",
            "(Landroid/content/Context;JJLjava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
            &[
                JValue::Object(ctx),
                JValue::Long(expected_current_gen as jlong),
                JValue::Long(next_gen as jlong),
                JValue::Object(&j_uri),
                JValue::Object(&j_title),
                JValue::Object(&j_artist),
                JValue::Object(&j_album),
                JValue::Object(&j_artwork),
            ],
        );
    });
}

#[allow(dead_code)]
pub fn media3_clear_next_item() {
    with_bridge(|env, cls, _ctx| {
        let _ = env.call_static_method(cls, "clearNextItem", "()V", &[]);
    });
}

/// Returns the device's current UTC offset in minutes east of UTC (DST-aware, synchronous JNI).
pub fn local_tz_offset_minutes() -> i32 {
    let mut offset = 0i32;
    with_bridge(|env, cls, _ctx| {
        if let Ok(v) = env.call_static_method(cls, "localTzOffsetMinutes", "()I", &[]) {
            if let Ok(mins) = v.i() {
                offset = mins;
            }
        }
    });
    offset
}

pub fn is_ignoring_battery_optimizations() -> bool {
    let mut ignoring = false;
    with_bridge(|env, cls, ctx| {
        if let Ok(v) = env.call_static_method(
            cls,
            "isIgnoringBatteryOptimizations",
            "(Landroid/content/Context;)Z",
            &[JValue::Object(ctx)],
        ) {
            if let Ok(b) = v.z() {
                ignoring = b;
            }
        }
    });
    ignoring
}

pub fn can_open_battery_settings() -> bool {
    let mut supported = false;
    with_bridge(|env, cls, ctx| {
        if let Ok(v) = env.call_static_method(
            cls,
            "canOpenBatterySettings",
            "(Landroid/content/Context;)Z",
            &[JValue::Object(ctx)],
        ) {
            if let Ok(b) = v.z() {
                supported = b;
            }
        }
    });
    supported
}

pub fn open_battery_settings() -> bool {
    let mut opened = false;
    with_bridge(|env, cls, ctx| {
        if let Ok(v) = env.call_static_method(
            cls,
            "openBatterySettings",
            "(Landroid/content/Context;)Z",
            &[JValue::Object(ctx)],
        ) {
            if let Ok(b) = v.z() {
                opened = b;
            }
        }
    });
    opened
}

pub fn pick_saf_audio() {
    with_bridge(|env, cls, ctx| {
        let _ = env.call_static_method(
            cls,
            "pickAudioUri",
            "(Landroid/content/Context;)V",
            &[JValue::Object(ctx)],
        );
    });
}

pub fn next_local_library_request() -> Option<u64> {
    let request_id = NEXT_LOCAL_LIBRARY_REQUEST.fetch_add(1, Ordering::Relaxed);
    if request_id == 0 || request_id > i64::MAX as u64 {
        return None;
    }
    Some(request_id)
}

pub fn dispatch_local_library_action(action: &str, request_id: u64) -> bool {
    if request_id == 0 || request_id > i64::MAX as u64 {
        return false;
    }
    let action = action.to_owned();
    let mut dispatched = false;
    with_bridge(|env, cls, ctx| {
        let Ok(j_action) = env.new_string(action) else {
            return;
        };
        dispatched = env
            .call_static_method(
                cls,
                "startLocalLibraryAction",
                "(Landroid/content/Context;Ljava/lang/String;J)V",
                &[
                    JValue::Object(ctx),
                    JValue::Object(&j_action),
                    JValue::Long(request_id as jlong),
                ],
            )
            .is_ok();
    });
    dispatched
}

pub fn pick_local_files() {
    if let Some(request_id) = next_local_library_request() {
        let _ = dispatch_local_library_action("files", request_id);
    }
}

pub fn pick_local_folder() {
    if let Some(request_id) = next_local_library_request() {
        let _ = dispatch_local_library_action("folder", request_id);
    }
}

pub fn scan_local_library() {
    if let Some(request_id) = next_local_library_request() {
        let _ = dispatch_local_library_action("scan", request_id);
    }
}

#[no_mangle]
pub extern "system" fn Java_com_suyashyadav21_whytify_poc_WhytifyAudioBridge_nativeOnState(
    _env: JNIEnv,
    _cls: JClass,
    gen: jlong,
    sequence: jlong,
    state: jint,
    duration_ms: jlong,
) {
    if gen <= 0 || sequence <= 0 {
        return;
    }
    if !(0..=4).contains(&state) {
        return;
    }
    emit_event(AndroidEvent::State {
        gen: gen as u64,
        sequence: sequence as u64,
        state,
        duration_ms: duration_ms.max(0) as u64,
    });
}

#[no_mangle]
pub extern "system" fn Java_com_suyashyadav21_whytify_poc_WhytifyAudioBridge_nativeOnPosition(
    _env: JNIEnv,
    _cls: JClass,
    gen: jlong,
    sequence: jlong,
    pos_ms: jlong,
) {
    if gen <= 0 || sequence <= 0 {
        return;
    }
    emit_event(AndroidEvent::Position {
        gen: gen as u64,
        sequence: sequence as u64,
        pos_ms: pos_ms.max(0) as u64,
    });
}

#[no_mangle]
pub extern "system" fn Java_com_suyashyadav21_whytify_poc_WhytifyAudioBridge_nativeOnError(
    mut env: JNIEnv,
    _cls: JClass,
    gen: jlong,
    sequence: jlong,
    message: JString,
) {
    if gen <= 0 || sequence <= 0 {
        return;
    }
    let msg: String = env
        .get_string(&message)
        .map(Into::into)
        .unwrap_or_else(|_| "Media3 playback error".to_string());
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
    emit_event(AndroidEvent::Error {
        gen: gen as u64,
        sequence: sequence as u64,
        message: msg,
    });
}

#[no_mangle]
pub extern "system" fn Java_com_suyashyadav21_whytify_poc_WhytifyAudioBridge_nativeOnSafPicked(
    mut env: JNIEnv,
    _cls: JClass,
    uri: JString,
    display_name: JString,
) {
    let uri_str: String = env.get_string(&uri).map(Into::into).unwrap_or_default();
    let name_str: String = env
        .get_string(&display_name)
        .map(Into::into)
        .unwrap_or_default();
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
    if !uri_str.starts_with("content://") || uri_str.len() > 16384 {
        return;
    }
    emit_event(AndroidEvent::SafPicked {
        uri: uri_str,
        display_name: name_str,
    });
}

#[no_mangle]
pub extern "system" fn Java_com_suyashyadav21_whytify_poc_WhytifyAudioBridge_nativeOnLocalLibraryResult(
    mut env: JNIEnv,
    _cls: JClass,
    request_id: jlong,
    payload: JString,
) {
    if request_id <= 0 {
        return;
    }
    let Ok(json) = env.get_string(&payload) else {
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_clear();
        }
        return;
    };
    let json: String = json.into();
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
        return;
    }
    if json.len() > 2 * 1024 * 1024 {
        return;
    }
    #[cfg(all(target_os = "android", debug_assertions))]
    eprintln!(
        "R4Scan jni_receive request={} bytes={} thread={:?}",
        request_id,
        json.len(),
        std::thread::current().id()
    );
    emit_event(AndroidEvent::LocalLibraryJson {
        request_id: request_id as u64,
        json,
    });
}

/// Open Android's native share sheet for a strictly validated public share link.
pub fn share_text(title: &str, text: &str) -> bool {
    if !crate::backend::share::is_allowed_share_link(text) {
        return false;
    }
    with_bridge(|env, cls, ctx| {
        let Ok(j_title) = env.new_string(title) else {
            return;
        };
        let Ok(j_text) = env.new_string(text) else {
            return;
        };
        let _ = env.call_static_method(
            cls,
            "shareText",
            "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)V",
            &[
                JValue::Object(ctx),
                JValue::Object(&j_title),
                JValue::Object(&j_text),
            ],
        );
    });
    true
}

pub fn launch_backup_picker(request_id: u64, action: &str, staged_path: &str, filename: &str) {
    with_bridge(|env, cls, ctx| {
        let Ok(j_action) = env.new_string(action) else {
            return;
        };
        let Ok(j_path) = env.new_string(staged_path) else {
            return;
        };
        let Ok(j_name) = env.new_string(filename) else {
            return;
        };
        let _ = env.call_static_method(
            cls,
            "launchBackupPicker",
            "(Landroid/content/Context;JLjava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
            &[
                JValue::Object(ctx),
                JValue::Long(request_id as jlong),
                JValue::Object(&j_action),
                JValue::Object(&j_path),
                JValue::Object(&j_name),
            ],
        );
    });
}

#[no_mangle]
pub extern "system" fn Java_com_suyashyadav21_whytify_poc_WhytifyAudioBridge_nativeOnBackupResult(
    mut env: JNIEnv,
    _cls: JClass,
    request_id: jlong,
    action: JString,
    path: JString,
    error: JString,
) {
    if request_id <= 0 {
        return;
    }
    let read_str = |env: &mut JNIEnv, s: &JString| -> String {
        let out = env.get_string(s).map(String::from).unwrap_or_default();
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_clear();
        }
        out
    };
    let action = read_str(&mut env, &action);
    let path = read_str(&mut env, &path);
    let error = read_str(&mut env, &error);
    if action.len() > 64 || path.len() > 16384 || error.len() > 256 {
        return;
    }
    emit_event(AndroidEvent::BackupResult {
        request_id: request_id as u64,
        action,
        path,
        error,
    });
}

#[no_mangle]
pub extern "system" fn Java_com_suyashyadav21_whytify_poc_WhytifyAudioBridge_nativeOnTransport(
    _env: JNIEnv,
    _cls: JClass,
    action: jint,
) {
    if !(1..=8).contains(&action) {
        return;
    }
    emit_event(AndroidEvent::Transport { action });
}

extern "C" {
    fn dioxus_desktop_set_edits_foreground(fg: u8);
    #[cfg(feature = "lifecycle-diagnostics")]
    fn dioxus_desktop_set_host_foreground(fg: u8);
    #[cfg(feature = "lifecycle-diagnostics")]
    fn dioxus_desktop_dump_host_diag(buf: *mut u8, cap: usize) -> usize;
}

pub fn set_edits_foreground(foreground: bool) {
    unsafe {
        dioxus_desktop_set_edits_foreground(u8::from(foreground));
    }
}

#[cfg(feature = "lifecycle-diagnostics")]
pub fn set_host_foreground(foreground: bool) {
    unsafe {
        dioxus_desktop_set_host_foreground(u8::from(foreground));
    }
}

#[cfg(feature = "lifecycle-diagnostics")]
#[no_mangle]
pub extern "system" fn Java_com_suyashyadav21_whytify_poc_WhytifyAudioBridge_nativeDumpHostDiagnostics<
    'local,
>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jni::sys::jstring {
    let mut buf = vec![0u8; 16 * 1024];
    let n = unsafe { dioxus_desktop_dump_host_diag(buf.as_mut_ptr(), buf.len()) };
    let text = String::from_utf8_lossy(&buf[..n.min(buf.len())]);
    env.new_string(text.as_ref())
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}
