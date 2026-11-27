mod identity;
mod jni_support;
mod path_info;
mod proxy;
mod rd_audio;
mod rd_client;
mod rd_ring;
mod tunnel;

use std::sync::{Arc, Once};

use jni::objects::{JByteArray, JByteBuffer, JClass, JObject, JString};
use jni::sys::{jboolean, jint, jlong};
use jni::EnvUnowned;

use jni_support::{
    StoreErrorAndDefault, StoreErrorAndNegOne, clear_last_error, get_last_error, read_jstring,
    read_opt_jstring, set_last_error,
};
use rd_ring::RdRing;

static INIT_CONTEXT: Once = Once::new();

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_cmdlink_app_data_IrohBridge_nativeInitContext<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _cls: JClass<'caller>,
    app_context: JObject<'caller>,
) {
    unowned_env
        .with_env(|env| -> jni::errors::Result<()> {
            if app_context.is_null() {
                set_last_error("nativeInitContext called with null Context");
                return Ok(());
            }
            let mut init_err: Option<String> = None;
            INIT_CONTEXT.call_once(|| {
                let vm = match env.get_java_vm() {
                    Ok(vm) => vm,
                    Err(e) => {
                        init_err = Some(format!("Failed to get JavaVM: {e}"));
                        return;
                    }
                };
                let global_ctx = match env.new_global_ref(&app_context) {
                    Ok(g) => g,
                    Err(e) => {
                        init_err = Some(format!("Failed to create GlobalRef for Context: {e}"));
                        return;
                    }
                };
                let vm_ptr = vm.get_raw().cast::<std::ffi::c_void>();
                let global_ctx_ptr = global_ctx.into_raw().cast::<std::ffi::c_void>();
                #[cfg(target_os = "android")]
                unsafe {
                    iroh::dns::install_android_jni_context(vm_ptr, global_ctx_ptr);
                }
                #[cfg(not(target_os = "android"))]
                let _ = (vm_ptr, global_ctx_ptr);
            });
            if let Some(err) = init_err {
                set_last_error(err);
            }
            Ok(())
        })
        .resolve::<StoreErrorAndDefault>();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_cmdlink_app_data_IrohBridge_nativeStartTunnel<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _cls: JClass<'caller>,
    j_node_id: JString<'caller>,
    j_relay_url: JString<'caller>,
    j_pin: JString<'caller>,
) -> jint {
    unowned_env
        .with_env(|env| -> jni::errors::Result<jint> {
            let Ok(node_id) = read_jstring(env, &j_node_id, "nodeId").map_err(|e| set_last_error(e)) else {
                return Ok(-1);
            };
            let Ok(relay_url) = read_opt_jstring(env, &j_relay_url).map_err(|e| set_last_error(e)) else {
                return Ok(-1);
            };
            let Ok(pin) = read_jstring(env, &j_pin, "pin").map_err(|e| set_last_error(e)) else {
                return Ok(-1);
            };
            match tunnel::start_tunnel(&node_id, relay_url.as_deref(), &pin) {
                Ok(port) => {
                    clear_last_error();
                    Ok(port as jint)
                }
                Err(err) => {
                    set_last_error(err);
                    Ok(-1)
                }
            }
        })
        .resolve::<StoreErrorAndNegOne>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_cmdlink_app_data_IrohBridge_nativeProbePeer<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _cls: JClass<'caller>,
    j_node_id: JString<'caller>,
    j_relay_url: JString<'caller>,
) -> jlong {
    unowned_env
        .with_env(|env| -> jni::errors::Result<jlong> {
            let Ok(node_id) = read_jstring(env, &j_node_id, "nodeId").map_err(|e| set_last_error(e)) else {
                return Ok(-1);
            };
            let Ok(relay_url) = read_opt_jstring(env, &j_relay_url).map_err(|e| set_last_error(e)) else {
                return Ok(-1);
            };
            match tunnel::probe_peer(&node_id, relay_url.as_deref()) {
                Ok(rtt_ms) => {
                    clear_last_error();
                    Ok(rtt_ms as jlong)
                }
                Err(err) => {
                    set_last_error(err);
                    Ok(-1)
                }
            }
        })
        .resolve::<StoreErrorAndNegOne>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_cmdlink_app_data_IrohBridge_nativeStopTunnel<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _cls: JClass<'caller>,
    local_port: jint,
) {
    unowned_env
        .with_env(|_env| -> jni::errors::Result<()> {
            tunnel::stop_tunnel(local_port);
            Ok(())
        })
        .resolve::<StoreErrorAndDefault>();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_cmdlink_app_data_IrohBridge_nativeNotifyNetworkChange<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _cls: JClass<'caller>,
) {
    unowned_env
        .with_env(|_env| -> jni::errors::Result<()> {
            tunnel::notify_network_change();
            Ok(())
        })
        .resolve::<StoreErrorAndDefault>();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_cmdlink_app_data_IrohBridge_nativeInitIdentity<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _cls: JClass<'caller>,
    j_key_path: JString<'caller>,
) -> JString<'caller> {
    unowned_env
        .with_env(|env| -> jni::errors::Result<JString<'caller>> {
            let Ok(key_path) = read_jstring(env, &j_key_path, "keyPath").map_err(|e| set_last_error(e)) else {
                return JString::from_str(env, "");
            };
            match tunnel::init_identity(&key_path) {
                Ok(node_id) => {
                    clear_last_error();
                    JString::from_str(env, &node_id)
                }
                Err(err) => {
                    set_last_error(err);
                    JString::from_str(env, "")
                }
            }
        })
        .resolve::<StoreErrorAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_cmdlink_app_data_IrohBridge_nativeGetPathInfo<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _cls: JClass<'caller>,
    j_node_id: JString<'caller>,
) -> JString<'caller> {
    unowned_env
        .with_env(|env| -> jni::errors::Result<JString<'caller>> {
            let Ok(node_id) = read_jstring(env, &j_node_id, "nodeId").map_err(|e| set_last_error(e)) else {
                return JString::from_str(env, path_info::DISCONNECTED_JSON);
            };
            match tunnel::get_path_info(&node_id) {
                Ok(json) => {
                    clear_last_error();
                    JString::from_str(env, &json)
                }
                Err(err) => {
                    set_last_error(err);
                    JString::from_str(env, path_info::DISCONNECTED_JSON)
                }
            }
        })
        .resolve::<StoreErrorAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_cmdlink_app_data_IrohBridge_nativeLastError<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _cls: JClass<'caller>,
) -> JString<'caller> {
    unowned_env
        .with_env(|env| -> jni::errors::Result<JString<'caller>> {
            JString::from_str(env, &get_last_error())
        })
        .resolve::<jni::errors::LogErrorAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_cmdlink_app_data_IrohBridge_nativeRdConnect<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _cls: JClass<'caller>,
    j_node_id: JString<'caller>,
    j_relay_url: JString<'caller>,
    j_pin: JString<'caller>,
    j_label: JString<'caller>,
) -> jlong {
    unowned_env
        .with_env(|env| -> jni::errors::Result<jlong> {
            let Ok(node_id) = read_jstring(env, &j_node_id, "nodeId").map_err(|e| set_last_error(e)) else {
                return Ok(-1);
            };
            let Ok(relay_url) = read_opt_jstring(env, &j_relay_url).map_err(|e| set_last_error(e)) else {
                return Ok(-1);
            };
            let Ok(pin) = read_jstring(env, &j_pin, "pin").map_err(|e| set_last_error(e)) else {
                return Ok(-1);
            };
            let label = if j_label.is_null() {
                "Android".to_string()
            } else {
                read_jstring(env, &j_label, "label").unwrap_or_else(|_| "Android".to_string())
            };
            match rd_client::connect_rd(&node_id, relay_url.as_deref(), &pin, &label) {
                Ok(handle) => {
                    clear_last_error();
                    Ok(handle as jlong)
                }
                Err(err) => {
                    set_last_error(err);
                    Ok(-1)
                }
            }
        })
        .resolve::<StoreErrorAndNegOne>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_cmdlink_app_data_IrohBridge_nativeRdAttachRing<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _cls: JClass<'caller>,
    handle: jlong,
    ring_buf: JByteBuffer<'caller>,
) -> jboolean {
    unowned_env
        .with_env(|env| -> jni::errors::Result<jboolean> {
            if ring_buf.is_null() {
                set_last_error("DirectByteBuffer is null");
                return Ok(false);
            }
            let ptr = match env.get_direct_buffer_address(&ring_buf) {
                Ok(p) => p,
                Err(e) => {
                    set_last_error(format!("get_direct_buffer_address failed: {e}"));
                    return Ok(false);
                }
            };
            let cap = match env.get_direct_buffer_capacity(&ring_buf) {
                Ok(c) => c,
                Err(e) => {
                    set_last_error(format!("get_direct_buffer_capacity failed: {e}"));
                    return Ok(false);
                }
            };
            let global_ref = match env.new_global_ref(&ring_buf) {
                Ok(g) => g,
                Err(e) => {
                    set_last_error(format!("new_global_ref failed: {e}"));
                    return Ok(false);
                }
            };
            let ring = match unsafe { RdRing::from_raw(ptr, cap, Some(Box::new(global_ref))) } {
                Ok(r) => Arc::new(r),
                Err(e) => {
                    set_last_error(e);
                    return Ok(false);
                }
            };
            match rd_client::attach_ring(handle, ring) {
                Ok(()) => {
                    clear_last_error();
                    Ok(true)
                }
                Err(e) => {
                    set_last_error(e);
                    Ok(false)
                }
            }
        })
        .resolve::<StoreErrorAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_cmdlink_app_data_IrohBridge_nativeRdWaitFrame<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _cls: JClass<'caller>,
    handle: jlong,
    timeout_ms: jint,
) -> jint {
    unowned_env
        .with_env(|_env| -> jni::errors::Result<jint> {
            let res = rd_client::wait_frame(handle, timeout_ms);
            if res == -2 {
                let reason = rd_client::close_reason(handle);
                if !reason.is_empty() {
                    set_last_error(reason);
                }
            }
            Ok(res as jint)
        })
        .resolve::<StoreErrorAndNegOne>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_cmdlink_app_data_IrohBridge_nativeRdSendCtrl<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _cls: JClass<'caller>,
    handle: jlong,
    j_json: JString<'caller>,
) -> jboolean {
    unowned_env
        .with_env(|env| -> jni::errors::Result<jboolean> {
            let Ok(json) = read_jstring(env, &j_json, "json").map_err(|e| set_last_error(e)) else {
                return Ok(false);
            };
            match rd_client::send_ctrl(handle, &json) {
                Ok(()) => Ok(true),
                Err(e) => {
                    set_last_error(e);
                    Ok(false)
                }
            }
        })
        .resolve::<StoreErrorAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_cmdlink_app_data_IrohBridge_nativeRdSendInput<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _cls: JClass<'caller>,
    handle: jlong,
    j_packet: JByteArray<'caller>,
) -> jboolean {
    unowned_env
        .with_env(|env| -> jni::errors::Result<jboolean> {
            if j_packet.is_null() {
                set_last_error("Input packet is null");
                return Ok(false);
            }
            let bytes = match env.convert_byte_array(&j_packet) {
                Ok(v) => v,
                Err(e) => {
                    set_last_error(format!("Failed to read input packet: {e}"));
                    return Ok(false);
                }
            };
            match rd_client::send_input(handle, &bytes) {
                Ok(()) => Ok(true),
                Err(e) => {
                    set_last_error(e);
                    Ok(false)
                }
            }
        })
        .resolve::<StoreErrorAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_cmdlink_app_data_IrohBridge_nativeRdPollCtrl<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _cls: JClass<'caller>,
    handle: jlong,
) -> JString<'caller> {
    unowned_env
        .with_env(|env| -> jni::errors::Result<JString<'caller>> {
            let txt = rd_client::poll_ctrl(handle);
            JString::from_str(env, &txt)
        })
        .resolve::<StoreErrorAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_cmdlink_app_data_IrohBridge_nativeRdPollCursorMove<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _cls: JClass<'caller>,
    handle: jlong,
) -> jlong {
    unowned_env
        .with_env(|_env| -> jni::errors::Result<jlong> {
            Ok(rd_client::poll_cursor_move(handle) as jlong)
        })
        .resolve::<StoreErrorAndNegOne>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_cmdlink_app_data_IrohBridge_nativeRdPollCursorShape<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _cls: JClass<'caller>,
    handle: jlong,
) -> JByteArray<'caller> {
    unowned_env
        .with_env(|env| -> jni::errors::Result<JByteArray<'caller>> {
            match rd_client::poll_cursor_shape(handle) {
                Some(bytes) => env.byte_array_from_slice(&bytes),
                None => Ok(JByteArray::default()),
            }
        })
        .resolve::<StoreErrorAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_cmdlink_app_data_IrohBridge_nativeRdPollAudio<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _cls: JClass<'caller>,
    handle: jlong,
    timeout_ms: jint,
) -> JByteArray<'caller> {
    unowned_env
        .with_env(|env| -> jni::errors::Result<JByteArray<'caller>> {
            match rd_client::poll_audio(handle, timeout_ms) {
                Some(bytes) => env.byte_array_from_slice(&bytes),
                None => Ok(JByteArray::default()),
            }
        })
        .resolve::<StoreErrorAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_cmdlink_app_data_IrohBridge_nativeRdClose<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _cls: JClass<'caller>,
    handle: jlong,
) {
    unowned_env
        .with_env(|_env| -> jni::errors::Result<()> {
            rd_client::close_rd(handle);
            Ok(())
        })
        .resolve::<StoreErrorAndDefault>();
}
