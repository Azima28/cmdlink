use crate::autostart::wide;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use windows_sys::Win32::Foundation::{FreeLibrary, GetLastError, ERROR_SUCCESS, NO_ERROR};
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegQueryValueExW, RegSetValueExW, HKEY, HKEY_LOCAL_MACHINE,
    KEY_QUERY_VALUE, KEY_SET_VALUE, REG_DWORD,
};
use windows_sys::Win32::System::Services::{
    RegisterServiceCtrlHandlerExW, SetServiceStatus, StartServiceCtrlDispatcherW,
    SERVICE_ACCEPT_SHUTDOWN, SERVICE_ACCEPT_STOP, SERVICE_CONTROL_INTERROGATE,
    SERVICE_CONTROL_SHUTDOWN, SERVICE_CONTROL_STOP, SERVICE_RUNNING, SERVICE_STATUS,
    SERVICE_STATUS_HANDLE, SERVICE_STOPPED, SERVICE_STOP_PENDING, SERVICE_START_PENDING,
    SERVICE_TABLE_ENTRYW, SERVICE_WIN32_OWN_PROCESS,
};

pub const SERVICE_NAME: &str = "CmdLinkHost";
const POLICIES_SUBKEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System";
const SAS_VALUE: &str = "SoftwareSASGeneration";

struct SvcArgs {
    port: Option<u16>,
    bind: Option<String>,
    pin: Option<String>,
    reset_pin: bool,
}

static SVC_ARGS: OnceLock<SvcArgs> = OnceLock::new();
static SVC_STOP: OnceLock<Arc<AtomicBool>> = OnceLock::new();
static SVC_HANDLE: Mutex<isize> = Mutex::new(0);

pub fn send_sas() -> Result<(), String> {
    unsafe {
        let hmod = LoadLibraryExW(wide("sas.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if hmod.is_null() {
            return Err(format!("LoadLibraryExW(sas.dll) failed: Win32 {}", GetLastError()));
        }
        let proc = GetProcAddress(hmod, b"SendSAS\0".as_ptr());
        let res = match proc {
            Some(p) => {
                let func: unsafe extern "system" fn(i32) = std::mem::transmute(p);
                func(0);
                Ok(())
            }
            None => Err("SendSAS symbol not found in sas.dll".to_string()),
        };
        FreeLibrary(hmod);
        res
    }
}

pub fn ensure_software_sas_generation() -> Result<(), String> {
    let subkey = wide(POLICIES_SUBKEY);
    let val_name = wide(SAS_VALUE);
    unsafe {
        let mut hkey: HKEY = null_mut();
        let rc = RegCreateKeyExW(
            HKEY_LOCAL_MACHINE,
            subkey.as_ptr(),
            0,
            null(),
            0,
            KEY_QUERY_VALUE | KEY_SET_VALUE,
            null(),
            &mut hkey,
            null_mut(),
        );
        if rc != ERROR_SUCCESS {
            return Err(format!("RegCreateKeyExW({}) failed: {}", POLICIES_SUBKEY, rc));
        }
        let mut cur: u32 = 0;
        let mut sz: u32 = size_of::<u32>() as u32;
        let mut ty: u32 = 0;
        let has_val = RegQueryValueExW(
            hkey,
            val_name.as_ptr(),
            null_mut(),
            &mut ty,
            &mut cur as *mut u32 as *mut u8,
            &mut sz,
        ) == ERROR_SUCCESS
            && ty == REG_DWORD
            && cur >= 1;
        let rc2 = if has_val {
            ERROR_SUCCESS
        } else {
            let one: u32 = 1;
            RegSetValueExW(
                hkey,
                val_name.as_ptr(),
                0,
                REG_DWORD,
                &one as *const u32 as *const u8,
                size_of::<u32>() as u32,
            )
        };
        RegCloseKey(hkey);
        if rc2 != ERROR_SUCCESS {
            return Err(format!("RegSetValueExW({}) failed: {}", SAS_VALUE, rc2));
        }
        Ok(())
    }
}

pub fn run_service_mode(
    port: Option<u16>,
    bind: Option<String>,
    pin: Option<String>,
    reset_pin: bool,
) -> Result<(), String> {
    let _ = SVC_ARGS.set(SvcArgs { port, bind, pin, reset_pin });
    let _ = SVC_STOP.set(Arc::new(AtomicBool::new(false)));
    let mut name_w = wide(SERVICE_NAME);
    let table = [
        SERVICE_TABLE_ENTRYW { lpServiceName: name_w.as_mut_ptr(), lpServiceProc: Some(service_main) },
        unsafe { zeroed() },
    ];
    unsafe {
        if StartServiceCtrlDispatcherW(table.as_ptr()) == 0 {
            return Err(format!("StartServiceCtrlDispatcherW failed: Win32 {}", GetLastError()));
        }
    }
    Ok(())
}

unsafe fn set_svc_status(handle: SERVICE_STATUS_HANDLE, state: u32, accepted: u32, exit_code: u32, wait_hint: u32) {
    if handle.is_null() { return; }
    let st = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: state,
        dwControlsAccepted: accepted,
        dwWin32ExitCode: exit_code,
        dwServiceSpecificExitCode: 0,
        dwCheckPoint: 0,
        dwWaitHint: wait_hint,
    };
    SetServiceStatus(handle, &st);
}

unsafe extern "system" fn service_ctrl_handler(
    ctrl: u32,
    _event_type: u32,
    _event_data: *mut core::ffi::c_void,
    _ctx: *mut core::ffi::c_void,
) -> u32 {
    match ctrl {
        SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => {
            let h = *SVC_HANDLE.lock().unwrap() as SERVICE_STATUS_HANDLE;
            set_svc_status(h, SERVICE_STOP_PENDING, 0, 0, 3000);
            if let Some(flag) = SVC_STOP.get() {
                flag.store(true, Ordering::Release);
            }
            NO_ERROR
        }
        SERVICE_CONTROL_INTERROGATE => NO_ERROR,
        _ => NO_ERROR,
    }
}

unsafe extern "system" fn service_main(_argc: u32, _argv: *mut windows_sys::core::PWSTR) {
    let name = wide(SERVICE_NAME);
    let handle = RegisterServiceCtrlHandlerExW(name.as_ptr(), Some(service_ctrl_handler), null());
    if handle.is_null() { return; }
    *SVC_HANDLE.lock().unwrap() = handle as isize;
    set_svc_status(handle, SERVICE_START_PENDING, 0, 0, 5000);

    let _ = ensure_software_sas_generation();
    let args = SVC_ARGS.get();
    let forwarded = crate::session_broker::build_forwarded_args(
        args.and_then(|a| a.port),
        args.and_then(|a| a.bind.as_deref()),
        args.and_then(|a| a.pin.as_deref()),
        args.map(|a| a.reset_pin).unwrap_or(false),
        None,
    );
    let exe = std::env::current_exe().unwrap_or_else(|_| std::path::PathBuf::from("cmdlink.exe"));
    let stop_flag = SVC_STOP
        .get()
        .cloned()
        .unwrap_or_else(|| Arc::new(AtomicBool::new(false)));

    set_svc_status(handle, SERVICE_RUNNING, SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN, 0, 0);
    let _ = crate::session_broker::run_session0_supervisor(&exe, &forwarded, Some(stop_flag));
    set_svc_status(handle, SERVICE_STOPPED, 0, 0, 0);
}
