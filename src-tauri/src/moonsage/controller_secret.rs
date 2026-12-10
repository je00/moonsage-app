// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。Linux 上「外部控制」的密钥（92b 复看低 N3，moonsage 仓库 docs/client/linux-desktop-方案.md E2）：
// Linux 上内核由特权服务以 root 跑，打开外部控制以后它在 127.0.0.1 上开 TCP 控制口，本机谁都连得上；上游默认密钥是写死的
// `set-your-secret`。外部控制开着、密钥是空或这个默认值时换成随机的、存下来（只听 127.0.0.1 照旧，App 自己走 unix 套接字不用它）。
// 三处把关：存 clash 配置那一步（前端先开开关、再把输入框里的密钥存进来）、打开开关那一步、App 起来时。macOS、Windows 不动。
#![cfg_attr(not(target_os = "linux"), allow(dead_code))] // 只有 Linux 调；纯函数，mac 上也测

use super::tray_text::Text;
use serde_yaml_ng::{Mapping, Value};

/// 上游写死的默认密钥（config/clash.rs 的模板）。
pub const DEFAULT_SECRET: &str = "set-your-secret";

/// 空、只有空白、上游默认值：算弱的。
pub fn is_weak(secret: Option<&str>) -> bool {
    matches!(secret.map(str::trim), None | Some("" | DEFAULT_SECRET))
}

/// 32 位小写十六进制（16 字节随机数）。
pub fn random_secret() -> Result<String, String> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(|e| Text::with("moonsage.err.random", "error", e.to_string()).render())?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// 存 clash 配置的那一份 patch 要不要换密钥。只管碰了 `secret` 或 `external-controller` 的 patch（别的 patch 塞进密钥会让
/// 改个模式也重起内核）。controller_on：verge 里外部控制开着；current：现在存着的密钥。换了回 true。
pub fn harden(patch: &mut Mapping, controller_on: bool, current: Option<&str>) -> Result<bool, String> {
    let touches_secret = patch.contains_key("secret");
    let controller = patch.get("external-controller").map(|v| v.as_str().unwrap_or_default());
    if !touches_secret && controller.is_none() {
        return Ok(false);
    }
    // 这一份 patch 是在关外部控制（控制口写空）：不管
    if !controller_on || controller.is_some_and(|c| c.trim().is_empty()) {
        return Ok(false);
    }
    let weak = if touches_secret {
        is_weak(patch.get("secret").and_then(Value::as_str))
    } else {
        is_weak(current)
    };
    if !weak {
        return Ok(false);
    }
    patch.insert("secret".into(), random_secret()?.into());
    Ok(true)
}

/// 打开外部控制以后、App 起来时：外部控制开着、密钥弱，就回一份只带新密钥的 patch。
pub fn needs_new(controller_on: bool, current: Option<&str>) -> Result<Option<Mapping>, String> {
    if !controller_on || !is_weak(current) {
        return Ok(None);
    }
    let mut m = Mapping::new();
    m.insert("secret".into(), random_secret()?.into());
    Ok(Some(m))
}

/// 现在 verge 里外部控制开没开、clash 配置里存的密钥。
#[cfg(target_os = "linux")]
pub async fn current() -> (bool, Option<String>) {
    use crate::config::Config;
    let on = Config::verge()
        .await
        .latest_arc()
        .enable_external_controller
        .unwrap_or(false);
    let secret = Config::clash()
        .await
        .latest_arc()
        .0
        .get("secret")
        .and_then(Value::as_str)
        .map(str::to_owned);
    (on, secret)
}

/// App 起来时（内核起来以前）：外部控制开着、密钥弱，直接改 clash 配置存盘（不走 patch 的效果，内核还没起）。
#[cfg(target_os = "linux")]
pub async fn ensure_on_startup() {
    use clash_verge_logging::{Type, logging};
    let (on, secret) = current().await;
    match needs_new(on, secret.as_deref()) {
        Ok(Some(patch)) => {
            let clash = crate::config::Config::clash().await;
            clash.edit_draft(|d| d.patch_config(&patch));
            clash.apply();
            match clash.latest_arc().save_config().await {
                Ok(()) => logging!(
                    info,
                    Type::Config,
                    "External controller is on with the default secret: replaced it with a random one"
                ),
                Err(e) => logging!(
                    warn,
                    Type::Config,
                    "Replaced the external controller secret but could not save it: {e:#}"
                ),
            }
        }
        Ok(None) => {}
        Err(e) => logging!(
            warn,
            Type::Config,
            "Did not replace the external controller secret: {e}"
        ),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn m(s: &str) -> Mapping {
        serde_yaml_ng::from_str(s).unwrap()
    }

    fn secret(p: &Mapping) -> &str {
        p.get("secret").and_then(Value::as_str).unwrap()
    }

    #[test]
    fn weak_secrets() {
        for s in [
            None,
            Some(""),
            Some("  "),
            Some("set-your-secret"),
            Some(" set-your-secret "),
        ] {
            assert!(is_weak(s), "{s:?}");
        }
        assert!(!is_weak(Some("abc123")));
        let r = random_secret().unwrap();
        assert_eq!(r.len(), 32);
        assert!(r.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
        assert_ne!(r, random_secret().unwrap());
    }

    // 前端「外部控制」对话框：先开开关，再存 {external-controller, secret}；密钥是输入框里的默认值
    #[test]
    fn dialog_save_with_default_secret_gets_random() {
        let mut p = m("external-controller: 127.0.0.1:9087\nsecret: set-your-secret");
        assert!(harden(&mut p, true, Some("set-your-secret")).unwrap());
        assert!(!is_weak(Some(secret(&p))));
        assert_eq!(
            p.get("external-controller").and_then(Value::as_str),
            Some("127.0.0.1:9087")
        );
        // 空的也换
        let mut p = m("external-controller: 127.0.0.1:9087\nsecret: ''");
        assert!(harden(&mut p, true, None).unwrap());
        // 用户自己填了：照留
        let mut p = m("external-controller: 127.0.0.1:9087\nsecret: my-own-secret");
        assert!(!harden(&mut p, true, Some("set-your-secret")).unwrap());
        assert_eq!(secret(&p), "my-own-secret");
        // 只改控制口、没带密钥，存着的是默认值：补一个随机的
        let mut p = m("external-controller: 127.0.0.1:9087");
        assert!(harden(&mut p, true, Some("set-your-secret")).unwrap());
        assert!(!is_weak(Some(secret(&p))));
        // 只改控制口、存着的密钥是好的：不动
        let mut p = m("external-controller: 127.0.0.1:9087");
        assert!(!harden(&mut p, true, Some("good")).unwrap());
        assert!(!p.contains_key("secret"));
    }

    #[test]
    fn harden_leaves_other_patches_alone() {
        // 外部控制关着、或这一份是在关它（控制口写空）：不管
        let mut p = m("external-controller: 127.0.0.1:9087\nsecret: set-your-secret");
        assert!(!harden(&mut p, false, None).unwrap());
        assert_eq!(secret(&p), "set-your-secret");
        let mut p = m("external-controller: ''");
        assert!(!harden(&mut p, true, Some("set-your-secret")).unwrap());
        assert!(!p.contains_key("secret"));
        // 别的 patch（改模式）：不塞密钥，不然改个模式也重起内核
        let mut p = m("mode: rule");
        assert!(!harden(&mut p, true, Some("set-your-secret")).unwrap());
        assert!(!p.contains_key("secret"));
    }

    #[test]
    fn startup_and_turning_on() {
        assert!(needs_new(true, Some("set-your-secret")).unwrap().is_some());
        assert!(needs_new(true, None).unwrap().is_some());
        assert!(needs_new(true, Some("good")).unwrap().is_none());
        assert!(needs_new(false, Some("set-your-secret")).unwrap().is_none());
        let p = needs_new(true, Some("")).unwrap().unwrap();
        assert_eq!(p.len(), 1);
        assert!(!is_weak(Some(secret(&p))));
    }
}
