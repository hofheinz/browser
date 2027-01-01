//! Java interface of `browser_core`, for `minimal.browser.core.Native`.
//!
//! Everything is passed as bytes. Results start with a byte that is 0 for success and 1 for an
//! error, whose message follows.

use browser_core::api;
use browser_core::engine::Engine;
use browser_core::storage::{Http, HttpRequest, HttpResponse};
use jni::errors::ThrowRuntimeExAndDefault;
use jni::objects::{JByteArray, JClass, JObject};
use jni::sys::jlong;
use jni::{Env, EnvUnowned, JValue, jni_mangle, jni_sig, jni_str};
use std::cell::RefCell;
use std::path::Path;

/// Sends requests with an object that implements `Http` in Kotlin.
struct JavaHttp<'env, 'local, 'object> {
    env: RefCell<&'env mut Env<'local>>,
    object: &'env JObject<'object>,
}

impl Http for JavaHttp<'_, '_, '_> {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, String> {
        let env = &mut *self.env.borrow_mut();
        // Without a frame, the arrays of all requests would stay in memory until the end.
        let answer = env.with_local_frame(8, |env| -> jni::errors::Result<Vec<u8>> {
            let argument = env.byte_array_from_slice(&api::encode_request(request))?;
            let result = env
                .call_method(self.object, jni_str!("send"), jni_sig!("([B)[B"), &[JValue::Object(&argument)])?
                .l()?;
            let result = env.cast_local::<JByteArray>(result)?;
            env.convert_byte_array(&result)
        });
        match answer {
            Ok(bytes) => api::decode_response(&bytes),
            Err(e) => {
                env.exception_clear();
                Err(e.to_string())
            }
        }
    }
}

fn result<'local>(env: &mut Env<'local>, result: Result<Vec<u8>, String>) -> jni::errors::Result<JByteArray<'local>> {
    let (status, content) = match result {
        Ok(bytes) => (0, bytes),
        Err(message) => (1, message.into_bytes()),
    };
    let mut bytes = Vec::with_capacity(content.len() + 1);
    bytes.push(status);
    bytes.extend(content);
    env.byte_array_from_slice(&bytes)
}

/// Opens a directory. The result is the address of the engine as text. It is never closed.
#[jni_mangle("minimal.browser.core.Native")]
pub fn open<'local>(mut env: EnvUnowned<'local>, _class: JClass<'local>, directory: JByteArray<'local>, languages: JByteArray<'local>) -> JByteArray<'local> {
    env.with_env(|env| -> jni::errors::Result<_> {
        let directory = String::from_utf8_lossy(&env.convert_byte_array(&directory)?).into_owned();
        let languages = String::from_utf8_lossy(&env.convert_byte_array(&languages)?).into_owned();
        let languages: Vec<String> = languages.lines().map(Into::into).collect();
        let opened = Engine::open(Path::new(&directory), &languages)
            .map(|e| (Box::into_raw(Box::new(e)) as jlong).to_string().into_bytes())
            .map_err(|e| e.to_string());
        result(env, opened)
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

/// Calls a method of `browser_core::api`. `http` may be null.
///
/// `engine` must come from [`open`].
#[jni_mangle("minimal.browser.core.Native")]
pub fn call<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    engine: jlong,
    method: JByteArray<'local>,
    argument: JByteArray<'local>,
    http: JObject<'local>,
) -> JByteArray<'local> {
    env.with_env(|env| -> jni::errors::Result<_> {
        // SAFETY: The Kotlin side only passes addresses it got from `open`, and engines are never
        // freed.
        let engine = unsafe { &*(engine as *const Engine) };
        let method = String::from_utf8_lossy(&env.convert_byte_array(&method)?).into_owned();
        let argument = env.convert_byte_array(&argument)?;
        let answer = if http.is_null() {
            api::call(engine, &method, &argument, None)
        } else {
            let http = JavaHttp { env: RefCell::new(env), object: &http };
            api::call(engine, &method, &argument, Some(&http))
        };
        result(env, answer)
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}
