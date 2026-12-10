// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-12。自动更新从哪几个地址取清单（oss-ci-release-signing，moonsage 仓库 docs/oss-ci-release-方案.md
// 第五节「App 里的更新配置」）：设置里的「更新镜像地址」排最前，再是 tauri.conf.json 里的（GitHub，构建时可能叠了一个镜像）。
// 逐个地址问：出错、说没有更新都接着问下一个（镜像可能还挂着旧清单），取第一个给出更新的；插件自己的回退遇到 2xx 但不是
// JSON 的回应（比如被换成一张网页）会整次报错。选中的那个来源的安装包下不成（含地址不是 https），换后面给出同一版本的来源
// 下它的安装包。走哪条线都用同一把公钥验签，镜像只换了取清单和下载的地方。

use std::{cmp::Ordering, future::Future};

use anyhow::{Result, anyhow, ensure};
use clash_verge_logging::{Type, logging};
use tauri::Url;

/// 设置里填的镜像基地址换成它的清单地址 `<基地址>/latest.json`；空的回 None。只认 https、不带参数和账号。
pub fn mirror_endpoint(base: &str) -> Result<Option<Url>> {
    let base = base.trim();
    if base.is_empty() {
        return Ok(None);
    }
    let url = Url::parse(base)?;
    ensure!(
        url.scheme() == "https"
            && url.query().is_none()
            && url.fragment().is_none()
            && url.username().is_empty()
            && url.password().is_none(),
        "update mirror must be a plain https base URL"
    );
    Ok(Some(Url::parse(&format!(
        "{}/latest.json",
        url.as_str().trim_end_matches('/')
    ))?))
}

/// 镜像（有的话）排最前，后面是配置里的，重复的只留第一个。
pub fn endpoints(mirror: Option<Url>, configured: &[Url]) -> Vec<Url> {
    let mut out: Vec<Url> = mirror.into_iter().collect();
    for url in configured {
        if !out.contains(url) {
            out.push(url.clone());
        }
    }
    out
}

/// 一个来源给出的更新：版本和安装包地址。`tauri_plugin_updater::Update` 实现它，测试里用替身。
pub trait Offer: Clone {
    fn version(&self) -> &str;
    fn download_url(&self) -> &Url;
}

impl Offer for tauri_plugin_updater::Update {
    fn version(&self) -> &str {
        &self.version
    }

    fn download_url(&self) -> &Url {
        &self.download_url
    }
}

/// 从 `endpoints[from..]` 按顺序问，回第一个给出合 `want` 的更新的来源下标和那个更新。
/// 出错、说没有更新、给的不合 `want` 都接着问下一个。都没给：有一个来源正常答了就回 None（出错的记日志），
/// 全都出错回最后一个错。
pub async fn next_offer<T, F, Fut>(
    endpoints: &[Url],
    from: usize,
    want: impl Fn(&T) -> bool,
    check: &mut F,
) -> Result<Option<(usize, T)>>
where
    F: FnMut(Url) -> Fut,
    Fut: Future<Output = Result<Option<T>>>,
{
    let mut last = None;
    let mut answered = false;
    for (index, url) in endpoints.iter().enumerate().skip(from) {
        match check(url.clone()).await {
            Ok(Some(offer)) if want(&offer) => return Ok(Some((index, offer))),
            Ok(_) => {
                logging!(info, Type::System, "Update check via {url}: no matching update");
                answered = true;
            }
            Err(e) => {
                logging!(warn, Type::System, "Update check via {url} failed: {e:#}");
                last = Some(e);
            }
        }
    }
    match last {
        Some(e) if !answered => Err(e),
        None if !answered => Err(anyhow!("no update endpoint configured")),
        _ => Ok(None),
    }
}

/// 下 `offer`（`endpoints[index]` 给的）的安装包。地址不是 https 不下（插件对 http 只记一条警告照下）；
/// 下不成就往后问，换给出同一版本、安装包地址没试过的来源下。回实际用的那个更新和下到的内容；都不成回最后一个错。
pub async fn download_any<T, B, C, CFut, D, DFut>(
    endpoints: &[Url],
    (index, offer): (usize, T),
    mut check: C,
    mut download: D,
) -> Result<(T, B)>
where
    T: Offer,
    C: FnMut(Url) -> CFut,
    CFut: Future<Output = Result<Option<T>>>,
    D: FnMut(T) -> DFut,
    DFut: Future<Output = Result<B>>,
{
    let version = offer.version().to_owned();
    let mut tried: Vec<Url> = Vec::new();
    let (mut index, mut offer) = (index, offer);
    loop {
        let url = offer.download_url().clone();
        let got = if url.scheme() == "https" {
            download(offer.clone()).await
        } else {
            Err(anyhow!("update artifact {url} is not https"))
        };
        let err = match got {
            Ok(bytes) => return Ok((offer, bytes)),
            Err(e) => e,
        };
        logging!(warn, Type::System, "Update download from {url} failed: {err:#}");
        tried.push(url);
        let same = |o: &T| o.version() == version && !tried.contains(o.download_url());
        match next_offer(endpoints, index + 1, same, &mut check).await {
            Ok(Some((next, found))) => (index, offer) = (next, found),
            _ => return Err(err),
        }
    }
}

/// semver 的先后，不看 `+build`：`2.5.10-rc.1` < `2.5.10` < `2.5.11`；`rc.10` > `rc.9`。
fn compare_versions(a: &str, b: &str) -> Ordering {
    let split = |v: &str| -> (Vec<u64>, Option<String>) {
        let v = v.trim_start_matches('v').split('+').next().unwrap_or_default();
        let (core, pre) = v.split_once('-').map_or((v, None), |(c, p)| (c, Some(p.to_owned())));
        (core.split('.').map(|n| n.parse().unwrap_or(0)).collect(), pre)
    };
    let ((a_core, a_pre), (b_core, b_pre)) = (split(a), split(b));
    let len = a_core.len().max(b_core.len());
    for i in 0..len {
        let ord = a_core.get(i).unwrap_or(&0).cmp(b_core.get(i).unwrap_or(&0));
        if ord != Ordering::Equal {
            return ord;
        }
    }
    match (a_pre, b_pre) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(a), Some(b)) => {
            let ident = |s: &str| (s.parse::<u64>().ok(), s.to_owned());
            for (x, y) in a.split('.').map(ident).zip(b.split('.').map(ident)) {
                // 数字的排在字母的前面，数字按大小、别的按字典序
                let ord = match (x.0, y.0) {
                    (Some(x), Some(y)) => x.cmp(&y),
                    (Some(_), None) => Ordering::Less,
                    (None, Some(_)) => Ordering::Greater,
                    (None, None) => x.1.cmp(&y.1),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            a.split('.').count().cmp(&b.split('.').count())
        }
    }
}

/// 启动时缓存的安装包该不该删：缓存的版本比当前的新才留（当前 `2.5.10-rc.1` 时 `2.5.10` 的正式版要留）；
/// 上游的「自编版换同一个正式版」（当前带 `+build`）也留。
pub fn cache_is_stale(current: &str, cached: &str) -> bool {
    !crate::core::updater::is_build_to_stable(current, cached) && compare_versions(cached, current) != Ordering::Greater
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn mirror_is_https_base_with_latest_json() {
        assert_eq!(mirror_endpoint("  ").unwrap(), None);
        assert_eq!(
            mirror_endpoint("https://mirror.example/moonsage-app/").unwrap(),
            Some(url("https://mirror.example/moonsage-app/latest.json"))
        );
        for bad in [
            "http://mirror.example",
            "https://mirror.example/?x=1",
            "https://u:p@mirror.example",
            "file:///tmp",
            "mirror.example",
        ] {
            assert!(mirror_endpoint(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn mirror_goes_first_without_duplicates() {
        let github = url("https://github.com/je00/moonsage-app/releases/latest/download/latest.json");
        let built = url("https://built.example/latest.json");
        assert_eq!(
            endpoints(Some(built.clone()), &[github.clone(), built.clone()]),
            vec![built, github.clone()]
        );
        assert_eq!(endpoints(None, std::slice::from_ref(&github)), vec![github]);
    }

    #[derive(Clone, Debug, PartialEq)]
    struct Fake {
        version: String,
        url: Url,
    }

    impl Offer for Fake {
        fn version(&self) -> &str {
            &self.version
        }

        fn download_url(&self) -> &Url {
            &self.url
        }
    }

    fn fake(version: &str, artifact: &str) -> Fake {
        Fake {
            version: version.to_owned(),
            url: url(artifact),
        }
    }

    fn host(u: &Url) -> String {
        u.host_str().unwrap_or_default().to_owned()
    }

    #[tokio::test]
    async fn any_error_falls_through_to_next_endpoint() {
        let list = [
            url("https://a.example/latest.json"),
            url("https://b.example/latest.json"),
            url("https://c.example/latest.json"),
        ];
        let mut tried = Vec::new();
        let got = next_offer(&list, 0, |_| true, &mut |u: Url| {
            tried.push(host(&u));
            async move {
                match u.host_str() {
                    Some("a.example") => Err(anyhow!("expected JSON, got HTML")),
                    _ => Ok(Some(u)),
                }
            }
        })
        .await
        .unwrap();
        assert_eq!(got, Some((1, list[1].clone())));
        assert_eq!(tried, ["a.example", "b.example"]);

        let err = next_offer(&list, 0, |_: &()| true, &mut |u| async move {
            Err::<Option<()>, _>(anyhow!("down {u}"))
        })
        .await
        .unwrap_err();
        assert!(err.to_string().contains("c.example"));
        assert!(
            next_offer(&[], 0, |_: &()| true, &mut |_| async { Ok(Some(())) })
                .await
                .is_err()
        );
    }

    // 审查 4：镜像还挂着旧清单（插件回「没有更新」）时接着问 GitHub
    #[tokio::test]
    async fn no_update_from_a_stale_mirror_falls_through() {
        let list = [
            url("https://mirror.example.invalid/latest.json"),
            url("https://github.com/je00/moonsage-app/releases/latest/download/latest.json"),
        ];
        let newer = fake("2.5.11", "https://github.com/a.deb");
        let mut tried = Vec::new();
        let got = next_offer(&list, 0, |_| true, &mut |u: Url| {
            tried.push(host(&u));
            let offer = (host(&u) == "github.com").then(|| newer.clone());
            async move { Ok(offer) }
        })
        .await
        .unwrap();
        assert_eq!(got, Some((1, newer)));
        assert_eq!(tried, ["mirror.example.invalid", "github.com"]);

        // 都说没有：没有更新；一个说没有、一个出错：也是没有更新（出错的只记日志）
        let none = next_offer(&list, 0, |_| true, &mut |_| async { Ok(None::<Fake>) }).await;
        assert_eq!(none.unwrap(), None);
        let mixed = next_offer(&list, 0, |_| true, &mut |u: Url| async move {
            match u.host_str() {
                Some("github.com") => Err(anyhow!("blocked")),
                _ => Ok(None::<Fake>),
            }
        })
        .await;
        assert_eq!(mixed.unwrap(), None);
    }

    // 审查 4：选中的镜像安装包 404，换后面给出同一版本的来源（版本不同的跳过）
    #[tokio::test]
    async fn failed_artifact_moves_to_next_source_with_same_version() {
        let list = [
            url("https://mirror.example.invalid/latest.json"),
            url("https://other.example/latest.json"),
            url("https://github.com/latest.json"),
        ];
        let from_mirror = fake("2.5.11", "https://mirror.example.invalid/MoonSage_2.5.11_amd64.deb");
        let from_github = fake("2.5.11", "https://github.com/MoonSage_2.5.11_amd64.deb");
        let check = |u: Url| {
            let offer = match u.host_str() {
                Some("other.example") => Some(fake("2.5.12", "https://other.example/x.deb")),
                Some("github.com") => Some(from_github.clone()),
                _ => Some(from_mirror.clone()),
            };
            async move { Ok(offer) }
        };
        let mut downloads = Vec::new();
        let got = download_any(&list, (0, from_mirror.clone()), check, |o: Fake| {
            downloads.push(host(&o.url));
            async move {
                match o.url.host_str() {
                    Some("github.com") => Ok(b"deb".to_vec()),
                    _ => Err(anyhow!("HTTP 404 from mirror artifact")),
                }
            }
        })
        .await
        .unwrap();
        assert_eq!(got, (from_github.clone(), b"deb".to_vec()));
        assert_eq!(downloads, ["mirror.example.invalid", "github.com"]);

        // 后面没有给出同一版本的：报安装包那个错
        let err = download_any(&list[..2], (0, from_mirror.clone()), check, |_: Fake| async {
            Err::<Vec<u8>, _>(anyhow!("HTTP 404 from mirror artifact"))
        })
        .await
        .unwrap_err();
        assert!(err.to_string().contains("404"), "{err:#}");
    }

    // 审查 3：清单里的安装包地址是 http 的，不交给插件下（它只记警告就连），换下一个来源
    #[tokio::test]
    async fn http_artifact_is_refused_before_download() {
        let list = [
            url("https://mirror.example.invalid/latest.json"),
            url("https://github.com/latest.json"),
        ];
        let plain = fake("2.5.11", "http://127.0.0.1:9/MoonSage_2.5.11_amd64.deb");
        let mut downloads = Vec::new();
        let err = download_any(
            &list[..1],
            (0, plain.clone()),
            |_| async { Ok(None::<Fake>) },
            |o: Fake| {
                downloads.push(o.url.to_string());
                async { Ok(()) }
            },
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("not https"), "{err:#}");
        assert!(downloads.is_empty(), "{downloads:?}");

        let github = fake("2.5.11", "https://github.com/MoonSage_2.5.11_amd64.deb");
        let got = download_any(
            &list,
            (0, plain),
            |_| {
                let g = github.clone();
                async move { Ok(Some(g)) }
            },
            |o: Fake| {
                downloads.push(host(&o.url));
                async { Ok(()) }
            },
        )
        .await
        .unwrap();
        assert_eq!(got.0, github);
        assert_eq!(downloads, ["github.com"]);
    }

    // 审查 5：RC 不能当自己和同号正式版一样新，把正式版的缓存删掉
    #[test]
    fn cache_kept_only_when_newer() {
        for (current, cached, stale) in [
            ("2.5.10-rc.1", "2.5.10", false),
            ("2.5.10", "2.5.10-rc.1", true),
            ("2.5.10", "2.5.10", true),
            ("2.5.10", "2.5.11", false),
            ("2.5.10", "2.5.9", true),
            ("2.5.10-rc.1", "2.5.10-rc.2", false),
            ("2.5.10-rc.9", "2.5.10-rc.10", false),
            ("2.5.10-rc.10", "2.5.10-rc.9", true),
            ("2.5.10+autobuild", "2.5.10", false),
            ("v2.5.9", "2.5.10", false),
        ] {
            assert_eq!(
                cache_is_stale(current, cached),
                stale,
                "current {current}, cached {cached}"
            );
        }
    }
}
