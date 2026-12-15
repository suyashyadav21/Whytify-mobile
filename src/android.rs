//! Android platform integration: app-private directories via JNI (`ndk_context`) and bridges for
//! Media3 playback and Storage Access Framework (SAF) file selection.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::sys::{jint, jlong};
use jni::{JNIEnv, JavaVM};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

static FILES_DIR: OnceLock<PathBuf> = OnceLock::new();
static CACHE_DIR: OnceLock<PathBuf> = OnceLock::new();
static BRIDGE_CLASS: OnceLock<GlobalRef> = OnceLock::new();
static EVENT_TX: OnceLock<Mutex<Option<UnboundedSender<AndroidEvent>>>> = OnceLock::new();

#[derive(Clone, Debug)]
pub enum AndroidEvent {
    State {
        gen: u64,
        state: i32,
        duration_ms: u64,
    },
    Position {
        gen: u64,
        pos_ms: u64,
    },
    Error {
        gen: u64,
        message: String,
    },
    SafPicked {
        uri: String,
        display_name: String,
    },
}

pub fn init_event_channel() -> UnboundedReceiver<AndroidEvent> {
    let (tx, rx) = unbounded_channel();
    let cell = EVENT_TX.get_or_init(|| Mutex::new(None));
    *cell.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
    rx
}

fn emit_event(ev: AndroidEvent) {
    if let Some(cell) = EVENT_TX.get() {
        if let Some(tx) = cell.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            let _ = tx.send(ev);
        }
    }
}

fn query_context_dir(method: &str) -> Option<PathBuf> {
    let ctx = ndk_context::android_context();
    let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) }.ok()?;
    let mut env = vm.attach_current_thread().ok()?;
    let context = unsafe { JObject::from_raw(ctx.context().cast()) };
    let file_obj = env
        .call_method(&context, method, "()Ljava/io/File;", &[])
        .ok()?
        .l()
        .ok()?;
    if file_obj.is_null() {
        std::mem::forget(context);
        return None;
    }
    let path_obj = env
        .call_method(&file_obj, "getAbsolutePath", "()Ljava/lang/String;", &[])
        .ok()?
        .l()
        .ok()?;
    let jstr = JString::from(path_obj);
    let rust_str: String = env.get_string(&jstr).ok()?.into();
    std::mem::forget(context);
    Some(PathBuf::from(rust_str))
}

/// Returns Android's app-private files directory (`Context.getFilesDir()`), cached for the process.
pub fn files_dir() -> PathBuf {
    FILES_DIR
        .get_or_init(|| {
            query_context_dir("getFilesDir")
                .unwrap_or_else(|| PathBuf::from("/data/local/tmp/whytify"))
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
    let context = unsafe { JObject::from_raw(ctx.context().cast()) };
    if let Some(cls) = bridge_class(&mut env, &context) {
        f(&mut env, &cls, &context);
    }
    std::mem::forget(context);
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

pub fn eval_js(script: &str) {
    let script = script.to_owned();
    with_bridge(|env, cls, ctx| {
        let Ok(j_script) = env.new_string(&script) else {
            return;
        };
        let _ = env.call_static_method(
            cls,
            "evalJs",
            "(Landroid/content/Context;Ljava/lang/String;)V",
            &[JValue::Object(ctx), JValue::Object(&j_script)],
        );
    });
}

pub fn media3_load(gen: u64, uri: &str, play: bool, start_ms: u64, title: &str, artist: &str) {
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
        let _ = env.call_static_method(
            cls,
            "load",
            "(Landroid/content/Context;JLjava/lang/String;ZJLjava/lang/String;Ljava/lang/String;)V",
            &[
                JValue::Object(ctx),
                JValue::Long(gen as jlong),
                JValue::Object(&j_uri),
                JValue::Bool(u8::from(play)),
                JValue::Long(start_ms as jlong),
                JValue::Object(&j_title),
                JValue::Object(&j_artist),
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
    with_bridge(|env, cls, _ctx| {
        let _ = env.call_static_method(cls, "seekTo", "(J)V", &[JValue::Long(pos_ms as jlong)]);
    });
}

pub fn media3_stop() {
    with_bridge(|env, cls, _ctx| {
        let _ = env.call_static_method(cls, "stopAndRelease", "()V", &[]);
    });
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

#[no_mangle]
pub extern "system" fn Java_com_suyashyadav21_whytify_poc_WhytifyAudioBridge_nativeOnState(
    _env: JNIEnv,
    _cls: JClass,
    gen: jlong,
    state: jint,
    duration_ms: jlong,
) {
    emit_event(AndroidEvent::State {
        gen: gen.max(0) as u64,
        state,
        duration_ms: duration_ms.max(0) as u64,
    });
}

#[no_mangle]
pub extern "system" fn Java_com_suyashyadav21_whytify_poc_WhytifyAudioBridge_nativeOnPosition(
    _env: JNIEnv,
    _cls: JClass,
    gen: jlong,
    pos_ms: jlong,
) {
    emit_event(AndroidEvent::Position {
        gen: gen.max(0) as u64,
        pos_ms: pos_ms.max(0) as u64,
    });
}

#[no_mangle]
pub extern "system" fn Java_com_suyashyadav21_whytify_poc_WhytifyAudioBridge_nativeOnError(
    mut env: JNIEnv,
    _cls: JClass,
    gen: jlong,
    message: JString,
) {
    let msg: String = env
        .get_string(&message)
        .map(Into::into)
        .unwrap_or_else(|_| "Media3 playback error".to_string());
    emit_event(AndroidEvent::Error {
        gen: gen.max(0) as u64,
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
    emit_event(AndroidEvent::SafPicked {
        uri: uri_str,
        display_name: name_str,
    });
}
