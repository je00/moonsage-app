// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。假的 moonsaged 控制口：在 z8-mac 里看「内网」页、托盘几种状态用（Z8c 方案 验收题 B）。
// 回的是 moonsage 仓库 Go golden 测试出的样本（src/moonsage/testdata/），样本里的时刻整体平移到现在。
// 用法：sudo ./fake-moonsaged <套接字> <模式文件>
//   模式文件里写 udp、tcp、down、switching、pinned-tcp、link-down、first、err，
//   或待登记的 enroll-waiting、enroll-expired（Z8e）之一，每问一次读一遍，改了马上生效。
//   「设备」页签（Z8f）：udp 回很多设备、tcp 回走 TCP 的、down 回断线的；另有 few、limited、empty、unreachable、
//   devices-err，这几种 status 照 udp 回。置顶回 devices-star。
//   打洞直连（Z8j）：direct 回 status-direct.json（名单里四台各在一步），设备照 few 回（地址对得上）。
//   断网保护（Z8h）：ks-never、ks-on-core、ks-on-nocore、ks-paused、ks-load-error、ks-other-anchor 回 status-udp.json，
//   把 Z8b 金样本 killswitch-<同名>.json 里那一块拼进去；ks-blackhole 回 status-blackhole-taken.json（断网保护关着），
//   ks-blackhole-on 同它、断网保护换成开着。别的模式 status 里没有这一块（旧版 moonsaged 的样子）。
//   套接字建好后改成 0666，App 用普通用户连得上；要验「没权限」就自己 chmod 600。
#[cfg(unix)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::os::unix::fs::PermissionsExt as _;
    use std::os::unix::net::UnixListener;

    let mut args = std::env::args().skip(1);
    let (Some(sock), Some(mode_file)) = (args.next(), args.next()) else {
        eprintln!("用法：fake-moonsaged <套接字> <模式文件>");
        std::process::exit(2);
    };
    if let Some(dir) = std::path::Path::new(&sock).parent() {
        std::fs::create_dir_all(dir)?;
    }
    let _ = std::fs::remove_file(&sock);
    let listener = UnixListener::bind(&sock)?;
    std::fs::set_permissions(&sock, std::fs::Permissions::from_mode(0o666))?;
    eprintln!("fake-moonsaged 听在 {sock}，模式看 {mode_file}");
    let by = shift_by();

    for conn in listener.incoming() {
        let mut c = conn?;
        let mut line = String::new();
        if BufReader::new(c.try_clone()?).read_line(&mut line)? == 0 {
            continue;
        }
        let req: serde_json::Value = serde_json::from_str(&line).unwrap_or_default();
        let mode = std::fs::read_to_string(&mode_file).unwrap_or_else(|_| "udp".into());
        let reply = match req["cmd"].as_str().unwrap_or("") {
            "status" => {
                if let Some(s) = ks_status(mode.trim()) {
                    let _ = writeln!(c, "{}", shift_to_now(&s, by));
                    continue;
                }
                sample(mode.trim())
            }
            "logs" => include_str!("../src/moonsage/testdata/logs.json"),
            "devices" if req["star"].is_string() => include_str!("../src/moonsage/testdata/devices-star.json"),
            "devices" => devices_sample(mode.trim()),
            // 登记模式（Z8e）：登记码是 Go 样本里的测试值，截图里留着它不要紧
            "enroll" if mode.trim() == "enroll-waiting" => include_str!("../src/moonsage/testdata/enroll-waiting.json"),
            "enroll" if mode.trim() == "enroll-expired" => include_str!("../src/moonsage/testdata/enroll-expired.json"),
            "enroll" | "app" if mode.trim().starts_with("enroll") => {
                include_str!("../src/moonsage/testdata/enroll-err.json")
            }
            other => {
                let _ = writeln!(c, "{{\"err\":\"假控制口不认识的命令 {other}\"}}");
                continue;
            }
        };
        let _ = writeln!(c, "{}", shift_to_now(reply, by));
    }
    Ok(())
}

#[cfg(unix)]
fn sample(mode: &str) -> &'static str {
    match mode {
        "tcp" => include_str!("../src/moonsage/testdata/status-tcp.json"),
        "down" => include_str!("../src/moonsage/testdata/status-down.json"),
        "switching" => include_str!("../src/moonsage/testdata/status-switching.json"),
        "pinned-tcp" => include_str!("../src/moonsage/testdata/status-pinned-tcp.json"),
        "first" => include_str!("../src/moonsage/testdata/status-first.json"),
        "link-down" => include_str!("../src/moonsage/testdata/status-link-down.json"),
        "direct" => include_str!("../src/moonsage/testdata/status-direct.json"),
        "err" => include_str!("../src/moonsage/testdata/status-err.json"),
        "enroll-waiting" => include_str!("../src/moonsage/testdata/status-enroll-waiting.json"),
        "enroll-expired" => include_str!("../src/moonsage/testdata/status-enroll-expired.json"),
        _ => include_str!("../src/moonsage/testdata/status-udp.json"),
    }
}

/// 断网保护的几种（Z8h）：status 拼上 killswitch 那一块；不是这几种模式回 None。
#[cfg(unix)]
fn ks_status(mode: &str) -> Option<String> {
    let udp = include_str!("../src/moonsage/testdata/status-udp.json");
    let taken = include_str!("../src/moonsage/testdata/status-blackhole-taken.json");
    let on = include_str!("../src/moonsage/testdata/killswitch-on-core.json");
    let (base, block) = match mode {
        "ks-never" => (udp, include_str!("../src/moonsage/testdata/killswitch-never.json")),
        "ks-on-core" => (udp, on),
        "ks-on-nocore" => (udp, include_str!("../src/moonsage/testdata/killswitch-on-nocore.json")),
        "ks-paused" => (udp, include_str!("../src/moonsage/testdata/killswitch-paused.json")),
        "ks-load-error" => (udp, include_str!("../src/moonsage/testdata/killswitch-load-error.json")),
        "ks-other-anchor" => (
            udp,
            include_str!("../src/moonsage/testdata/killswitch-other-anchor.json"),
        ),
        "ks-blackhole" => return Some(taken.into()),
        "ks-blackhole-on" => (taken, on),
        _ => return None,
    };
    let mut st: serde_json::Value = serde_json::from_str(base).ok()?;
    let ks: serde_json::Value = serde_json::from_str(block).ok()?;
    st["status"]["killswitch"] = ks["killswitch"].clone();
    Some(st.to_string())
}

#[cfg(unix)]
fn devices_sample(mode: &str) -> &'static str {
    match mode {
        "tcp" => include_str!("../src/moonsage/testdata/devices-tcp.json"),
        "down" | "switching" => include_str!("../src/moonsage/testdata/devices-down.json"),
        "link-down" => include_str!("../src/moonsage/testdata/devices-link-down.json"),
        "few" | "direct" => include_str!("../src/moonsage/testdata/devices-few.json"),
        "limited" => include_str!("../src/moonsage/testdata/devices-limited.json"),
        "empty" => include_str!("../src/moonsage/testdata/devices-empty.json"),
        "unreachable" => include_str!("../src/moonsage/testdata/devices-unreachable.json"),
        "devices-err" => include_str!("../src/moonsage/testdata/devices-err.json"),
        _ => include_str!("../src/moonsage/testdata/devices-many.json"),
    }
}

/// 样本里的「现在」是 2026-11-17T09:31:00Z（Go golden_test.go 的 t0）。平移量启动时只算一次：
/// 每次回话都按当下平移，last_switch 就跟着每秒变，App 一直当「正在切换线路」。
#[cfg(unix)]
fn shift_by() -> chrono::TimeDelta {
    let t0 = chrono::DateTime::parse_from_rfc3339("2026-11-17T09:31:00Z").unwrap_or_default();
    chrono::Utc::now().fixed_offset() - t0
}

/// 所有非零时刻整体平移 by，让「41 秒前」在启动那一刻是 41 秒前。
#[cfg(unix)]
fn shift_to_now(raw: &str, by: chrono::TimeDelta) -> String {
    fn walk(v: &mut serde_json::Value, by: chrono::TimeDelta) {
        match v {
            serde_json::Value::String(s) if !s.starts_with("0001-01-01") => {
                if let Ok(t) = chrono::DateTime::parse_from_rfc3339(s) {
                    *s = (t + by).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
                }
            }
            serde_json::Value::Array(a) => a.iter_mut().for_each(|x| walk(x, by)),
            serde_json::Value::Object(o) => o.values_mut().for_each(|x| walk(x, by)),
            _ => {}
        }
    }
    let mut v: serde_json::Value = serde_json::from_str(raw).unwrap_or_default();
    walk(&mut v, by);
    v.to_string()
}

#[cfg(not(unix))]
fn main() {
    eprintln!("fake-moonsaged 只在 macOS、Linux 上用");
}
