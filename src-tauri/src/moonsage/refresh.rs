// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11. The device subscription can only use a profile confirmed by moonsaged.

use super::ctl::{self, AppFacts, CtlError, Request};
use super::settings;
use super::tray_text::Text;
use crate::process::AsyncHandler;
use std::path::Path;
use std::time::Duration;

const ASK_TIMEOUT: Duration = Duration::from_secs(10);

pub fn is_ours(uid: &str, ours: Option<&str>) -> bool {
    ours.is_some_and(|o| !o.is_empty() && o == uid)
}

pub fn is_managed(uid: &str) -> bool {
    is_ours(uid, settings::get().subscription_uid.as_deref())
}

fn ask(socket: &Path, timeout: Duration) -> Result<(), CtlError> {
    let reply = ctl::call_with(socket, &Request::refresh_profile(), timeout)?;
    if !reply.profile_verified {
        return Err(CtlError::Daemon(
            Text::plain("moonsage.autocfg.err.profileNotVerified").render(),
        ));
    }
    Ok(())
}

pub async fn verified_facts() -> anyhow::Result<AppFacts> {
    AsyncHandler::spawn_blocking(|| {
        let socket = Path::new(ctl::SOCKET);
        ask(socket, ASK_TIMEOUT)?;
        ctl::app(socket)
    })
    .await?
    .map_err(|e| anyhow::anyhow!(e.message()))
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::os::unix::net::UnixListener;
    use std::path::PathBuf;
    use std::time::Instant;

    fn sample(name: &str) -> String {
        std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("src/moonsage/testdata")
                .join(name),
        )
        .unwrap()
    }

    struct Dir(PathBuf);
    impl Dir {
        fn new(tag: &str) -> Self {
            let d = PathBuf::from(format!("/tmp/msr-{}-{tag}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            Self(d)
        }
        fn sock(&self) -> PathBuf {
            self.0.join("s")
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    // 假控制口：收一行，回 reply（None 不回话、挂着）
    fn serve(sock: &Path, reply: Option<&'static str>) -> std::thread::JoinHandle<String> {
        let l = UnixListener::bind(sock).unwrap();
        std::thread::spawn(move || {
            let (mut c, _) = l.accept().unwrap();
            let mut line = String::new();
            BufReader::new(c.try_clone().unwrap()).read_line(&mut line).unwrap();
            match reply {
                Some(r) => c.write_all(r.as_bytes()).unwrap(),
                None => std::thread::sleep(Duration::from_millis(1500)),
            }
            line
        })
    }

    #[test]
    fn only_our_subscription() {
        assert!(is_ours("R1", Some("R1")));
        assert!(!is_ours("R2", Some("R1")));
        assert!(!is_ours("R1", None));
        assert!(!is_ours("", Some("")));
    }

    #[test]
    fn asks_before_update() {
        let d = Dir::new("ok");
        let h = serve(&d.sock(), Some(include_str!("testdata/refresh-profile-verified.json")));
        assert!(ask(&d.sock(), ASK_TIMEOUT).is_ok());
        assert_eq!(h.join().unwrap(), sample("request-refresh-profile.json"));
    }

    #[test]
    fn unverified_does_not_authorize_download() {
        for (tag, reply) in [
            ("old", Some("{\"msg\":\"refreshed\"}\n")),
            ("bad-mac", Some("{\"err\":\"invalid profile MAC\"}\n")),
            ("hang", None),
        ] {
            let d = Dir::new(tag);
            let h = serve(&d.sock(), reply);
            let now = Instant::now();
            assert!(ask(&d.sock(), Duration::from_millis(300)).is_err());
            assert!(now.elapsed() < Duration::from_secs(1));
            h.join().unwrap();
        }
        let d = Dir::new("missing");
        assert!(ask(&d.sock(), ASK_TIMEOUT).is_err());
    }
}
