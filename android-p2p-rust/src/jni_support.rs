use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;

use jni::Env;
use jni::errors::ErrorPolicy;
use jni::objects::JString;

static LAST_ERROR: Mutex<String> = Mutex::new(String::new());

pub(crate) fn set_last_error(msg: impl Into<String>) {
    let mut guard = LAST_ERROR.lock().unwrap_or_else(|e| e.into_inner());
    *guard = msg.into();
}

pub(crate) fn clear_last_error() {
    let mut guard = LAST_ERROR.lock().unwrap_or_else(|e| e.into_inner());
    guard.clear();
}

pub(crate) fn get_last_error() -> String {
    LAST_ERROR
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

fn extract_panic_message(payload: Box<dyn Any + Send + 'static>) -> String {
    if let Some(s) = payload.downcast_ref::<&'static str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        if let Err(drop_panic) = catch_unwind(AssertUnwindSafe(|| drop(payload))) {
            std::mem::forget(drop_panic);
        }
        "unexpected panic in native P2P bridge".to_string()
    }
}

pub(crate) struct StoreErrorAndNegOne;

impl<T, E> ErrorPolicy<T, E> for StoreErrorAndNegOne
where
    T: Default + From<i8>,
    E: std::fmt::Display,
{
    type Captures<'unowned_env_local: 'native_method, 'native_method> = ();

    fn on_error<'unowned_env_local: 'native_method, 'native_method>(
        _env: &mut Env<'unowned_env_local>,
        _cap: &mut Self::Captures<'unowned_env_local, 'native_method>,
        err: E,
    ) -> jni::errors::Result<T> {
        set_last_error(err.to_string());
        Ok(T::from(-1i8))
    }

    fn on_panic<'unowned_env_local: 'native_method, 'native_method>(
        _env: &mut Env<'unowned_env_local>,
        _cap: &mut Self::Captures<'unowned_env_local, 'native_method>,
        payload: Box<dyn Any + Send + 'static>,
    ) -> jni::errors::Result<T> {
        set_last_error(format!("Native panic: {}", extract_panic_message(payload)));
        Ok(T::from(-1i8))
    }

    fn on_internal_jni_error<'unowned_env_local: 'native_method, 'native_method>(
        _captures: &mut Self::Captures<'unowned_env_local, 'native_method>,
        err: jni::errors::Error,
    ) -> T {
        set_last_error(err.to_string());
        T::from(-1i8)
    }

    fn on_internal_panic<'unowned_env_local: 'native_method, 'native_method>(
        _captures: &mut Self::Captures<'unowned_env_local, 'native_method>,
        payload: Box<dyn Any + Send + 'static>,
    ) -> T {
        set_last_error(format!("Native panic: {}", extract_panic_message(payload)));
        T::from(-1i8)
    }
}

pub(crate) struct StoreErrorAndDefault;

impl<T, E> ErrorPolicy<T, E> for StoreErrorAndDefault
where
    T: Default,
    E: std::fmt::Display,
{
    type Captures<'unowned_env_local: 'native_method, 'native_method> = ();

    fn on_error<'unowned_env_local: 'native_method, 'native_method>(
        _env: &mut Env<'unowned_env_local>,
        _cap: &mut Self::Captures<'unowned_env_local, 'native_method>,
        err: E,
    ) -> jni::errors::Result<T> {
        set_last_error(err.to_string());
        Ok(T::default())
    }

    fn on_panic<'unowned_env_local: 'native_method, 'native_method>(
        _env: &mut Env<'unowned_env_local>,
        _cap: &mut Self::Captures<'unowned_env_local, 'native_method>,
        payload: Box<dyn Any + Send + 'static>,
    ) -> jni::errors::Result<T> {
        set_last_error(format!("Native panic: {}", extract_panic_message(payload)));
        Ok(T::default())
    }
}

pub(crate) fn read_jstring(env: &Env<'_>, s: &JString<'_>, label: &str) -> Result<String, String> {
    if s.is_null() {
        return Err(format!("{label} is null"));
    }
    s.try_to_string(env)
        .map_err(|e| format!("Failed to read {label}: {e}"))
}

pub(crate) fn read_opt_jstring(env: &Env<'_>, s: &JString<'_>) -> Result<Option<String>, String> {
    if s.is_null() {
        return Ok(None);
    }
    s.try_to_string(env)
        .map(Some)
        .map_err(|e| format!("Failed to read relay URL: {e}"))
}
