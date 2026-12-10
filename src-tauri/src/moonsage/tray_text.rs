// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11（Z8k，Z8k 方案）。托盘里 MoonSage 的字：算的地方只给「键加参数」，
// 画托盘时才照 App 的语言翻（crates/clash-verge-i18n/locales/moonsage/*.yml，占位写 {name}）。
// rust-i18n 的语言是全进程一份，测试并行时比翻好的字会串；题目比键，或用下面 tests 里的 render_in 指定语言。

/// Windows 托盘提示文字最多这么多个 UTF-16 码元（NOTIFYICONDATAW.szTip 是 128 个，留一个给结尾的 0；Z9c C8）。
#[cfg_attr(not(windows), allow(dead_code))] // 只有 Windows 的托盘调
pub const TOOLTIP_MAX_UTF16: usize = 127;

/// 把提示文字截到 max 个 UTF-16 码元以内，在字符边界截（不拆代理对）；不靠 tray-icon 或系统截（tray-icon 0.25.1 拷
/// min(128) 个码元，超长时不保证有结尾的 0）。截了的话最后一个字换成「…」。
#[cfg_attr(not(windows), allow(dead_code))] // 只有 Windows 的托盘调
pub fn cap_utf16(s: &str, max: usize) -> String {
    if s.encode_utf16().count() <= max {
        return s.to_owned();
    }
    let mut out = String::new();
    let mut used = 0;
    for c in s.chars() {
        // 留一个码元给「…」
        if used + c.len_utf16() > max.saturating_sub(1) {
            break;
        }
        used += c.len_utf16();
        out.push(c);
    }
    out.push('…');
    out
}

/// 一句托盘上的字：文案键和占位的值。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Text {
    pub key: &'static str,
    pub args: Vec<(&'static str, String)>,
}

impl Text {
    pub const fn plain(key: &'static str) -> Self {
        Self { key, args: Vec::new() }
    }

    pub fn with(key: &'static str, name: &'static str, value: impl Into<String>) -> Self {
        Self {
            key,
            args: vec![(name, value.into())],
        }
    }

    /// 别人给的话（moonsaged、系统报的错）照原文，不翻。
    pub fn raw(message: impl Into<String>) -> Self {
        Self::with("moonsage.err.raw", "message", message)
    }

    /// 再填一个占位（一句里有几个占位时接在 with 后面）。
    pub fn and(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.args.push((name, value.into()));
        self
    }

    /// 照 App 当前的语言翻；取不到的键 rust-i18n 回英文（fallback），再没有就是键名。
    pub fn render(&self) -> String {
        fill(clash_verge_i18n::translate(self.key).into_owned(), &self.args)
    }
}

fn fill(mut s: String, args: &[(&'static str, String)]) -> String {
    for (name, value) in args {
        s = s.replace(&format!("{{{name}}}"), value);
    }
    s
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
pub mod tests {
    use super::*;
    use serde_yaml_ng::Value;

    fn locale(lang: &str) -> Value {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../crates/clash-verge-i18n/locales/moonsage")
            .join(format!("{lang}.yml"));
        serde_yaml_ng::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap()
    }

    fn lookup(v: &Value, key: &str) -> Option<String> {
        key.split('.')
            .try_fold(v, |v, k| v.get(k))
            .and_then(Value::as_str)
            .map(str::to_owned)
    }

    /// 测试用：指定语言翻（直接读 yml，不碰全进程的语言）。键没有就失败。
    pub fn render_in(lang: &str, t: &Text) -> String {
        let s = lookup(&locale(lang), t.key).unwrap_or_else(|| panic!("{lang} 缺 {}", t.key));
        fill(s, &t.args)
    }

    fn leaves(v: &Value, prefix: &str, out: &mut Vec<(String, String)>) {
        if let Some(m) = v.as_mapping() {
            for (k, v) in m {
                let k = k.as_str().unwrap();
                let p = if prefix.is_empty() {
                    k.to_owned()
                } else {
                    format!("{prefix}.{k}")
                };
                leaves(v, &p, out);
            }
        } else if let Some(s) = v.as_str() {
            out.push((prefix.to_owned(), s.to_owned()));
        }
    }

    fn holes(s: &str) -> Vec<String> {
        let mut out: Vec<String> = s
            .split('{')
            .skip(1)
            .filter_map(|p| p.split_once('}').map(|(n, _)| n.to_owned()))
            .collect();
        out.sort();
        out
    }

    // 中英两份的键一样多、每个键的占位一样（托盘的字走 i18n，派活第 4 条）
    #[test]
    fn zh_and_en_match() {
        let (mut zh, mut en) = (Vec::new(), Vec::new());
        leaves(&locale("zh"), "", &mut zh);
        leaves(&locale("en"), "", &mut en);
        let keys = |v: &Vec<(String, String)>| v.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>();
        assert_eq!(keys(&zh), keys(&en));
        for ((k, a), (_, b)) in zh.iter().zip(&en) {
            assert_eq!(holes(a), holes(b), "{k}");
            assert!(!a.is_empty() && !b.is_empty(), "{k}");
        }
    }

    // 代码里写的键在文案库里都有：rust-i18n 找不到键时把键名原样给用户看，只在 Linux/Windows 编的分支本机跑不到
    #[test]
    fn keys_in_source_exist() {
        let en = locale("en");
        let mut missing = Vec::new();
        let mut stack = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
        while let Some(p) = stack.pop() {
            if p.is_dir() {
                stack.extend(std::fs::read_dir(&p).unwrap().map(|e| e.unwrap().path()));
                continue;
            }
            if p.extension().is_none_or(|e| e != "rs") {
                continue;
            }
            let src = std::fs::read_to_string(&p).unwrap();
            for chunk in src.split("\"moonsage.").skip(1) {
                let Some((rest, _)) = chunk.split_once('"') else {
                    continue;
                };
                let lit = format!("moonsage.{rest}");
                // moonsage.exe、moonsage.json 这类文件名不是键：只核第二段是文案库分组的
                let section = rest.split('.').next().unwrap_or_default();
                if en["moonsage"].get(section).is_some() && lookup(&en, &lit).is_none() {
                    missing.push(format!("{}: {lit}", p.display()));
                }
            }
        }
        assert!(missing.is_empty(), "{missing:#?}");
    }

    #[test]
    fn fills_named_holes() {
        let t = Text::with("moonsage.tray.ks.resumeAt", "time", "15:35");
        assert_eq!(render_in("zh", &t), "临时直连中，15:35 自动恢复 · 点此现在恢复");
        assert_eq!(
            render_in("en", &t),
            "Going direct, back on at 15:35 · click to resume now"
        );
    }
}

/// Z9c WU1：托盘提示截断（不分平台）。
#[cfg(test)]
mod cap_tests {
    use super::*;

    #[test]
    fn caps_on_char_boundary() {
        let short = "MoonSage 2.5.10\n系统代理: 开";
        assert_eq!(cap_utf16(short, TOOLTIP_MAX_UTF16), short);
        let exact = "a".repeat(127);
        assert_eq!(cap_utf16(&exact, 127), exact);
        let long = "中".repeat(200);
        let c = cap_utf16(&long, 127);
        assert_eq!(c.encode_utf16().count(), 127);
        assert!(c.ends_with('…'));
        // emoji 是代理对（2 个码元）：不拆开
        let emoji = format!("{}{}", "a".repeat(125), "🌙🌙");
        let c = cap_utf16(&emoji, 127);
        assert!(c.encode_utf16().count() <= 127, "{}", c.encode_utf16().count());
        assert!(c.chars().all(|ch| ch != char::REPLACEMENT_CHARACTER));
        assert_eq!(c, format!("{}…", "a".repeat(125)));
        let mixed = format!("{}\n{}", "临时直连 4:59", "x".repeat(200));
        let c = cap_utf16(&mixed, 127);
        assert!(c.starts_with("临时直连 4:59\n") && c.encode_utf16().count() == 127);
    }
}
