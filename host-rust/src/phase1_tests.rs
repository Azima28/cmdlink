use crate::config::{config_dir, set_config_dir_override};
use crate::fs_api::route_fs;
use crate::fs_paths::{resolve_existing_dir, resolve_existing_path, resolve_list_dir, resolve_open_target};
use crate::fs_transfer::{handle_fs_download, handle_fs_upload};
use crate::trust;
use crate::win_tasks::verify_boot_task_paths;
use crate::ws::{read_http_body, read_http_headers, HttpRequest};
use std::collections::HashMap;
use std::sync::Mutex;

static TRUST_TEST_LOCK: Mutex<()> = Mutex::new(());
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::thread;

static TEST_ROOT: OnceLock<PathBuf> = OnceLock::new();

fn test_root() -> &'static PathBuf {
    TEST_ROOT.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("cmdlink_p1_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let cfg = dir.join("cfg");
        fs::create_dir_all(&cfg).unwrap();
        set_config_dir_override(cfg);
        dir
    })
}

fn tcp_pair() -> (TcpStream, TcpStream) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let client = TcpStream::connect(addr).unwrap();
    let (server, _) = listener.accept().unwrap();
    (client, server)
}

#[test]
fn test_trust_policy_persistence_and_ops() {
    let _guard = TRUST_TEST_LOCK.lock().unwrap();
    let _ = test_root();
    let _ = fs::remove_file(trust::policy_path());

    let p0 = trust::load();
    assert_eq!(p0.access_mode, "personal");
    assert!(p0.allow_files && p0.allow_terminal && p0.allow_screen);
    assert!(p0.trusted_peers.is_empty());

    trust::set_mode("guest");
    assert_eq!(trust::toggle_flag("files"), false);
    assert_eq!(trust::toggle_flag("terminal"), false);
    trust::add_or_touch_peer("node-aaa-111", "Pixel 9");
    trust::add_or_touch_peer("node-bbb-222", "Galaxy S24");

    let p1 = trust::load();
    assert_eq!(p1.access_mode, "guest");
    assert!(!p1.allow_files);
    assert!(!p1.allow_terminal);
    assert!(p1.allow_screen);
    assert_eq!(p1.trusted_peers.len(), 2);

    assert!(trust::revoke_peer("node-aaa-111"));
    assert_eq!(trust::load().trusted_peers.len(), 1);
    trust::clear_peers();
    assert!(trust::load().trusted_peers.is_empty());

    trust::set_mode("personal");
    trust::toggle_flag("files");
    trust::toggle_flag("terminal");
}

#[test]
fn test_fs_paths_security_rules() {
    let root = test_root();
    let work = root.join("work_paths");
    fs::create_dir_all(&work).unwrap();
    let sample = work.join("script.exe");
    fs::write(&sample, b"MZ").unwrap();

    assert!(resolve_existing_path(&sample.to_string_lossy()).is_ok());
    assert!(resolve_existing_dir(&work.to_string_lossy()).is_ok());
    assert!(resolve_open_target(&sample.to_string_lossy()).is_ok());
    assert!(resolve_open_target(&work.to_string_lossy()).is_ok());

    assert!(resolve_existing_path(r"\\server\share\file.txt").is_err());
    assert!(resolve_existing_path(r"\??\C:\Windows\System32\cmd.exe").is_err());
    assert!(resolve_existing_path(r"C:\Windows\System32\cmd.exe").is_err());
    assert!(resolve_existing_dir(r"C:\Windows").is_err());
    assert!(resolve_existing_dir(&config_dir().to_string_lossy()).is_err());
}

#[test]
fn test_large_content_length_header_and_small_body_cap() {
    let (mut client, mut server) = tcp_pair();
    let h = thread::spawn(move || {
        client
            .write_all(b"POST /api/fs/upload HTTP/1.1\r\nHost: localhost\r\nContent-Length: 10737418240\r\n\r\n")
            .unwrap();
    });
    let (mut req, pending) = read_http_headers(&mut server).unwrap();
    assert_eq!(pending.content_length, 10_737_418_240u64);
    assert!(read_http_body(&mut server, &mut req, pending).is_err());
    h.join().unwrap();
}

#[test]
fn test_upload_content_length_rename_overwrite_and_zero_bytes() {
    let root = test_root();
    let dir = root.join("uploads");
    fs::create_dir_all(&dir).unwrap();
    let dir_enc = crate::config::percent_encode_simple(&dir.to_string_lossy());

    // 1. Initial upload
    let (mut c1, mut s1) = tcp_pair();
    let payload = b"hello binary \x00\x01\xfe\xff world";
    let req_str = format!(
        "POST /api/fs/upload?dir={}&name=photo.jpg HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n",
        dir_enc,
        payload.len()
    );
    let th1 = thread::spawn(move || {
        c1.write_all(req_str.as_bytes()).unwrap();
        c1.write_all(payload).unwrap();
        let mut resp = String::new();
        let _ = c1.read_to_string(&mut resp);
        resp
    });
    let (req1, pend1) = read_http_headers(&mut s1).unwrap();
    handle_fs_upload(&mut s1, &req1, pend1);
    let r1 = th1.join().unwrap();
    assert!(r1.contains("\"name\":\"photo.jpg\""), "r1={}", r1);
    assert_eq!(fs::read(dir.join("photo.jpg")).unwrap(), payload);

    // 2. Auto-rename upload
    let (mut c2, mut s2) = tcp_pair();
    let req_str2 = format!(
        "POST /api/fs/upload?dir={}&name=photo.jpg&conflict=rename HTTP/1.1\r\nHost: localhost\r\nContent-Length: 3\r\n\r\nabc",
        dir_enc
    );
    let th2 = thread::spawn(move || {
        c2.write_all(req_str2.as_bytes()).unwrap();
        let mut resp = String::new();
        let _ = c2.read_to_string(&mut resp);
        resp
    });
    let (req2, pend2) = read_http_headers(&mut s2).unwrap();
    handle_fs_upload(&mut s2, &req2, pend2);
    let r2 = th2.join().unwrap();
    assert!(r2.contains("\"name\":\"photo (1).jpg\""), "r2={}", r2);
    assert_eq!(fs::read(dir.join("photo (1).jpg")).unwrap(), b"abc");

    // 3. Overwrite upload
    let (mut c3, mut s3) = tcp_pair();
    let req_str3 = format!(
        "POST /api/fs/upload?dir={}&name=photo.jpg&conflict=overwrite HTTP/1.1\r\nHost: localhost\r\nContent-Length: 4\r\n\r\nzzzz",
        dir_enc
    );
    let th3 = thread::spawn(move || {
        c3.write_all(req_str3.as_bytes()).unwrap();
        let mut resp = String::new();
        let _ = c3.read_to_string(&mut resp);
        resp
    });
    let (req3, pend3) = read_http_headers(&mut s3).unwrap();
    handle_fs_upload(&mut s3, &req3, pend3);
    let r3 = th3.join().unwrap();
    assert!(r3.contains("\"size\":4"), "r3={}", r3);
    assert_eq!(fs::read(dir.join("photo.jpg")).unwrap(), b"zzzz");

    // 4. Zero-byte empty file upload
    let (mut c4, mut s4) = tcp_pair();
    let req_str4 = format!(
        "POST /api/fs/upload?dir={}&name=empty.dat HTTP/1.1\r\nHost: localhost\r\nContent-Length: 0\r\n\r\n",
        dir_enc
    );
    let th4 = thread::spawn(move || {
        c4.write_all(req_str4.as_bytes()).unwrap();
        let mut resp = String::new();
        let _ = c4.read_to_string(&mut resp);
        resp
    });
    let (req4, pend4) = read_http_headers(&mut s4).unwrap();
    handle_fs_upload(&mut s4, &req4, pend4);
    let r4 = th4.join().unwrap();
    assert!(r4.contains("\"size\":0"), "r4={}", r4);
    assert_eq!(fs::read(dir.join("empty.dat")).unwrap().len(), 0);
}

#[test]
fn test_upload_chunked_and_download_range() {
    let root = test_root();
    let dir = root.join("chunked");
    fs::create_dir_all(&dir).unwrap();
    let dir_enc = crate::config::percent_encode_simple(&dir.to_string_lossy());

    // Chunked upload split across writes
    let (mut c1, mut s1) = tcp_pair();
    let req_head = format!(
        "POST /api/fs/upload?dir={}&name=archive.zip HTTP/1.1\r\nHost: localhost\r\nTransfer-Encoding: chunked\r\n\r\n5;ext=1\r\n01234",
        dir_enc
    );
    let th1 = thread::spawn(move || {
        c1.write_all(req_head.as_bytes()).unwrap();
        c1.write_all(b"\r\n5\r\n56789\r\n0\r\nX-Trailer: ok\r\n\r\n").unwrap();
        let mut resp = String::new();
        let _ = c1.read_to_string(&mut resp);
        resp
    });
    let (req1, pend1) = read_http_headers(&mut s1).unwrap();
    handle_fs_upload(&mut s1, &req1, pend1);
    let r1 = th1.join().unwrap();
    assert!(r1.contains("\"size\":10"), "r1={}", r1);
    let zip_path = dir.join("archive.zip");
    assert_eq!(fs::read(&zip_path).unwrap(), b"0123456789");

    // Download with Range: bytes=2-5 -> 206 Partial Content "2345"
    let file_enc = crate::config::percent_encode_simple(&zip_path.to_string_lossy());
    let (mut c2, mut s2) = tcp_pair();
    let dl_req = format!(
        "GET /api/fs/download?path={} HTTP/1.1\r\nHost: localhost\r\nRange: bytes=2-5\r\n\r\n",
        file_enc
    );
    let th2 = thread::spawn(move || {
        c2.write_all(dl_req.as_bytes()).unwrap();
        let mut resp = Vec::new();
        let _ = c2.read_to_end(&mut resp);
        resp
    });
    let (req2, _) = read_http_headers(&mut s2).unwrap();
    handle_fs_download(&mut s2, &req2);
    let raw2 = th2.join().unwrap();
    let text2 = String::from_utf8_lossy(&raw2);
    assert!(text2.starts_with("HTTP/1.1 206 Partial Content"), "dl={}", text2);
    assert!(text2.contains("Content-Range: bytes 2-5/10\r\n"));
    assert!(text2.ends_with("\r\n\r\n2345"), "dl={}", text2);

    // Download full 200 OK
    let (mut c3, mut s3) = tcp_pair();
    let dl_full = format!(
        "GET /api/fs/download?path={} HTTP/1.1\r\nHost: localhost\r\n\r\n",
        file_enc
    );
    let th3 = thread::spawn(move || {
        c3.write_all(dl_full.as_bytes()).unwrap();
        let mut resp = Vec::new();
        let _ = c3.read_to_end(&mut resp);
        resp
    });
    let (req3, _) = read_http_headers(&mut s3).unwrap();
    handle_fs_download(&mut s3, &req3);
    let raw3 = th3.join().unwrap();
    let text3 = String::from_utf8_lossy(&raw3);
    assert!(text3.starts_with("HTTP/1.1 200 OK"));
    assert!(text3.ends_with("\r\n\r\n0123456789"));

    // Download open-ended Range: bytes=6- -> "6789"
    let (mut c4, mut s4) = tcp_pair();
    let dl_open = format!(
        "GET /api/fs/download?path={} HTTP/1.1\r\nHost: localhost\r\nRange: bytes=6-\r\n\r\n",
        file_enc
    );
    let th4 = thread::spawn(move || {
        c4.write_all(dl_open.as_bytes()).unwrap();
        let mut resp = Vec::new();
        let _ = c4.read_to_end(&mut resp);
        resp
    });
    let (req4, _) = read_http_headers(&mut s4).unwrap();
    handle_fs_download(&mut s4, &req4);
    let text4 = String::from_utf8_lossy(&th4.join().unwrap()).into_owned();
    assert!(text4.starts_with("HTTP/1.1 206 Partial Content"));
    assert!(text4.contains("Content-Range: bytes 6-9/10\r\n"));
    assert!(text4.ends_with("\r\n\r\n6789"));

    // Out-of-bounds Range: bytes=99- -> 416 Range Not Satisfiable
    let (mut c5, mut s5) = tcp_pair();
    let dl_oob = format!(
        "GET /api/fs/download?path={} HTTP/1.1\r\nHost: localhost\r\nRange: bytes=99-\r\n\r\n",
        file_enc
    );
    let th5 = thread::spawn(move || {
        c5.write_all(dl_oob.as_bytes()).unwrap();
        let mut resp = Vec::new();
        let _ = c5.read_to_end(&mut resp);
        resp
    });
    let (req5, _) = read_http_headers(&mut s5).unwrap();
    handle_fs_download(&mut s5, &req5);
    let text5 = String::from_utf8_lossy(&th5.join().unwrap()).into_owned();
    assert!(text5.starts_with("HTTP/1.1 416 Range Not Satisfiable"));
    assert!(text5.contains("Content-Range: bytes */10\r\n"));
}

#[test]
fn test_upload_rejects_bad_names_and_cleans_part_on_disconnect() {
    let root = test_root();
    let dir = root.join("cleanup");
    fs::create_dir_all(&dir).unwrap();
    let dir_enc = crate::config::percent_encode_simple(&dir.to_string_lossy());

    for bad_name in ["../evil.txt", "CON.txt", "trail.", "sub%2Fa.txt"] {
        let (mut c, mut s) = tcp_pair();
        let req_str = format!(
            "POST /api/fs/upload?dir={}&name={} HTTP/1.1\r\nHost: localhost\r\nContent-Length: 0\r\n\r\n",
            dir_enc, bad_name
        );
        let th = thread::spawn(move || {
            c.write_all(req_str.as_bytes()).unwrap();
            let mut resp = String::new();
            let _ = c.read_to_string(&mut resp);
            resp
        });
        let (req, pend) = read_http_headers(&mut s).unwrap();
        handle_fs_upload(&mut s, &req, pend);
        let r = th.join().unwrap();
        assert!(r.starts_with("HTTP/1.1 400"), "bad_name={} resp={}", bad_name, r);
    }

    // Truncated Content-Length upload (promises 100 bytes, sends 5 then closes)
    let (mut c_abort, mut s_abort) = tcp_pair();
    let req_abort = format!(
        "POST /api/fs/upload?dir={}&name=partial.bin HTTP/1.1\r\nHost: localhost\r\nContent-Length: 100\r\n\r\n12345",
        dir_enc
    );
    let th_abort = thread::spawn(move || {
        c_abort.write_all(req_abort.as_bytes()).unwrap();
        drop(c_abort);
    });
    let (req_a, pend_a) = read_http_headers(&mut s_abort).unwrap();
    handle_fs_upload(&mut s_abort, &req_a, pend_a);
    th_abort.join().unwrap();

    // Ensure directory has ZERO files (no partial.bin and no leftover .part!)
    let leftover: Vec<_> = fs::read_dir(&dir).unwrap().flatten().collect();
    assert!(leftover.is_empty(), "Unexpected leftover files: {:?}", leftover);
}

fn call_fs_route(method: &str, path: &str, query: &[(&str, &str)], body: &[u8]) -> (u16, String) {
    let (mut c, mut s) = tcp_pair();
    let mut qm = HashMap::new();
    for (k, v) in query {
        qm.insert((*k).to_string(), (*v).to_string());
    }
    let req = HttpRequest {
        method: method.to_string(),
        path: path.to_string(),
        query: qm,
        headers: HashMap::new(),
        body: body.to_vec(),
    };
    let th = thread::spawn(move || {
        let mut resp = String::new();
        let _ = c.read_to_string(&mut resp);
        resp
    });
    route_fs(&mut s, &req);
    drop(s);
    let raw = th.join().unwrap();
    let status = raw
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    (status, raw)
}

#[test]
fn test_fs_api_hardened_security_and_revocation() {
    let _guard = TRUST_TEST_LOCK.lock().unwrap();
    let root = test_root();
    let work = root.join("sec_work");
    fs::create_dir_all(&work).unwrap();
    let cfg_file = config_dir().join("config.json");
    fs::write(&cfg_file, r#"{"pin":"123456"}"#).unwrap();

    // Protected copy / preview / list / mkdir / touch
    let copy_body = serde_json::json!({ "src": cfg_file.to_string_lossy(), "dest_dir": work.to_string_lossy() }).to_string();
    assert_eq!(call_fs_route("POST", "/api/fs/copy", &[], copy_body.as_bytes()).0, 403);
    let copy_win = serde_json::json!({ "src": r"C:\Windows\win.ini", "dest_dir": work.to_string_lossy() }).to_string();
    assert_eq!(call_fs_route("POST", "/api/fs/copy", &[], copy_win.as_bytes()).0, 403);

    assert_eq!(call_fs_route("GET", "/api/fs/preview", &[("path", r"C:\Windows\win.ini")], &[]).0, 403);
    assert_eq!(call_fs_route("GET", "/api/fs/preview", &[("path", &cfg_file.to_string_lossy())], &[]).0, 403);
    assert_eq!(call_fs_route("GET", "/api/fs/list", &[("path", r"C:\Windows.")], &[]).0, 403);
    assert_eq!(call_fs_route("GET", "/api/fs/list", &[("path", r"C:\PROGRA~1")], &[]).0, 403);
    assert_eq!(call_fs_route("GET", "/api/fs/list", &[("path", r"C:\Windows\System32")], &[]).0, 403);
    assert!(resolve_list_dir(r"C:\").is_ok());
    assert_eq!(call_fs_route("GET", "/api/fs/list", &[("path", r"C:\")], &[]).0, 200);

    let mk_win = serde_json::json!({ "parent": r"C:\Windows", "name": "probe" }).to_string();
    assert_eq!(call_fs_route("POST", "/api/fs/mkdir", &[], mk_win.as_bytes()).0, 403);
    let touch_cfg = serde_json::json!({ "parent": config_dir().to_string_lossy(), "name": "evil.txt" }).to_string();
    assert_eq!(call_fs_route("POST", "/api/fs/touch", &[], touch_cfg.as_bytes()).0, 403);

    // Download ACL-denied protected path -> 403, DOS device name -> 400
    for (qpath, want_prefix) in [(r"C:\Windows\System32\config", "HTTP/1.1 403"), (r"C:\Users\alice\CON", "HTTP/1.1 400")] {
        let (mut c, mut s) = tcp_pair();
        let req_str = format!("GET /api/fs/download?path={} HTTP/1.1\r\nHost: localhost\r\n\r\n", crate::config::percent_encode_simple(qpath));
        let th = thread::spawn(move || { c.write_all(req_str.as_bytes()).unwrap(); let mut out = String::new(); let _ = c.read_to_string(&mut out); out });
        let (req, _) = read_http_headers(&mut s).unwrap();
        handle_fs_download(&mut s, &req);
        let resp = th.join().unwrap();
        assert!(resp.starts_with(want_prefix), "qpath={} resp={}", qpath, resp);
    }

    // /api/fs/open policy gating
    let exe_path = work.join("test_open.exe");
    fs::write(&exe_path, b"MZ").unwrap();
    let open_body = serde_json::json!({ "path": exe_path.to_string_lossy() }).to_string();
    trust::set_mode("personal");
    if trust::policy_snapshot().allow_terminal { trust::toggle_flag("terminal"); }
    if trust::policy_snapshot().allow_screen { trust::toggle_flag("screen"); }
    assert_eq!(call_fs_route("POST", "/api/fs/open", &[], open_body.as_bytes()).0, 403);
    trust::toggle_flag("screen");
    assert_eq!(call_fs_route("POST", "/api/fs/open", &[], open_body.as_bytes()).0, 403);
    trust::toggle_flag("terminal");

    // Revocation blocks re-enrollment until PIN rotates
    assert!(trust::add_or_touch_peer("rev-peer-1", "Pixel"));
    assert!(trust::revoke_peer("rev-peer-1"));
    assert!(trust::is_peer_revoked("rev-peer-1"));
    assert!(!trust::add_or_touch_peer("rev-peer-1", "Pixel"));
    trust::clear_revoked_peers();
    assert!(trust::add_or_touch_peer("rev-peer-1", "Pixel"));
    trust::clear_peers();
    assert!(trust::is_peer_revoked("rev-peer-1"));
    trust::clear_revoked_peers();

    // Boot task rejects user-writable paths
    assert!(verify_boot_task_paths(&exe_path, &work).is_err());
}

#[test]
fn test_fs_roots_and_list_default_home_and_systemprofile_blocked() {
    let _ = test_root();
    let (code, raw_roots) = call_fs_route("GET", "/api/fs/roots", &[], &[]);
    assert_eq!(code, 200);
    let body = raw_roots.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or("");
    let v: serde_json::Value = serde_json::from_str(body).unwrap();
    let def_p = v.get("default_path").and_then(|x| x.as_str()).unwrap();
    let home_p = v.get("home").and_then(|x| x.as_str()).unwrap();
    assert!(!crate::config::is_systemprofile_path(std::path::Path::new(def_p)));
    assert!(!crate::config::is_systemprofile_path(std::path::Path::new(home_p)));
    assert_eq!(def_p, home_p);

    let scs = v.get("shortcuts").and_then(|x| x.as_array()).unwrap();
    assert!(!scs.is_empty());
    if crate::fs_paths::norm_upper(std::path::Path::new(home_p)).len() > 3 {
        assert_eq!(scs[0].get("name").and_then(|x| x.as_str()), Some("Home"));
        assert_eq!(scs[0].get("path").and_then(|x| x.as_str()), Some(home_p));
    }

    let (lcode, raw_list) = call_fs_route("GET", "/api/fs/list", &[], &[]);
    assert_eq!(lcode, 200);
    let lbody = raw_list.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or("");
    let lv: serde_json::Value = serde_json::from_str(lbody).unwrap();
    assert_eq!(lv.get("path").and_then(|x| x.as_str()), Some(def_p));

    assert_eq!(
        call_fs_route(
            "GET",
            "/api/fs/list",
            &[("path", r"C:\Windows\System32\config\systemprofile")],
            &[],
        )
        .0,
        403
    );
}
