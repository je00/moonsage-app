// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。解析 `sudo moonsage doctor` 的报告，给「诊断」用勾和叉列出来（设计「电脑界面」）。
// 格式由 moonsage 仓库 client/internal/doctor/golden_test.go 守住：报告头、【节】、两个空格开头的内容行、最后的合计。
// 样本 testdata/doctor-report.txt 由那边的 -update 出。

use serde::Serialize;

/// 一行的记号。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    /// ✓
    Ok,
    /// ✗
    Bad,
    /// !
    Warn,
    /// ·
    Info,
    /// 不带记号，照原文（例如日志）
    Plain,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
pub struct Item {
    pub mark: Mark,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
pub struct Section {
    pub title: String,
    pub items: Vec<Item>,
}

/// 一份诊断。`raw` 是原文，「复制报告」用。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
pub struct Report {
    pub head: String,
    pub sections: Vec<Section>,
    pub bad: u32,
    pub warn: u32,
    pub raw: String,
}

/// 解析报告；格式不对（不是 moonsage doctor 的输出）返回 None。
pub fn parse(raw: &str) -> Option<Report> {
    let mut lines = raw.lines();
    let head = lines.next()?;
    if !head.starts_with("MoonSage 诊断报告 ") {
        return None;
    }
    let mut sections: Vec<Section> = Vec::new();
    let mut counts = None;
    for l in lines {
        if let Some(title) = l.strip_prefix('【').and_then(|t| t.strip_suffix('】')) {
            sections.push(Section {
                title: title.to_owned(),
                items: Vec::new(),
            });
        } else if let Some(body) = l.strip_prefix("  ") {
            sections.last_mut()?.items.push(item(body)); // 节之前就有内容行：不是 moonsage doctor 的输出
        } else if let Some(c) = summary(l) {
            counts = Some(c);
        }
    }
    let (bad, warn) = counts?; // 没有合计：输出被截断了，或者不是 moonsage doctor
    Some(Report {
        head: head.to_owned(),
        sections,
        bad,
        warn,
        raw: raw.to_owned(),
    })
}

fn item(body: &str) -> Item {
    for (sign, mark) in [
        ("✓ ", Mark::Ok),
        ("✗ ", Mark::Bad),
        ("! ", Mark::Warn),
        ("· ", Mark::Info),
    ] {
        if let Some(text) = body.strip_prefix(sign) {
            return Item {
                mark,
                text: text.to_owned(),
            };
        }
    }
    Item {
        mark: Mark::Plain,
        text: body.to_owned(),
    }
}

/// 「共 N 处 ✗、M 处 !」
fn summary(l: &str) -> Option<(u32, u32)> {
    let rest = l.strip_prefix("共 ")?;
    let (bad, rest) = rest.split_once(" 处 ✗、")?;
    let warn = rest.strip_suffix(" 处 !")?;
    Some((bad.parse().ok()?, warn.parse().ok()?))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const SAMPLE: &str = include_str!("testdata/doctor-report.txt");

    // A12：对着 Go 出的样本逐项对
    #[test]
    fn parses_go_sample() {
        let r = parse(SAMPLE).expect("样本解析得了");
        assert!(r.head.starts_with("MoonSage 诊断报告 "));
        assert_eq!((r.bad, r.warn), (0, 2));
        assert_eq!(r.raw, SAMPLE);
        assert_eq!(r.sections[0].title, "本机");
        assert_eq!(r.sections[0].items[0].mark, Mark::Info);
        let warns: usize = r
            .sections
            .iter()
            .flat_map(|s| &s.items)
            .filter(|i| i.mark == Mark::Warn)
            .count();
        assert_eq!(warns, 2);
        // 每一节都有内容，记号去掉了
        for s in &r.sections {
            assert!(!s.items.is_empty(), "{} 是空的", s.title);
            for i in &s.items {
                assert!(!i.text.starts_with(['✓', '✗', '!', '·', ' ']), "{:?}", i.text);
            }
        }
        // 日志那一节是原文
        let last = r.sections.last().unwrap();
        assert!(
            last.items
                .iter()
                .any(|i| i.mark == Mark::Plain && i.text == "钥匙 <已抹>")
        );
    }

    #[test]
    fn counts_and_marks() {
        let raw =
            "MoonSage 诊断报告 x\n\n【前门】\n  ✓ 证书验过\n  ✗ UDP 443 不通\n  ! 时钟差 3 秒\n\n共 1 处 ✗、1 处 !\n";
        let r = parse(raw).unwrap();
        assert_eq!((r.bad, r.warn), (1, 1));
        assert_eq!(
            r.sections,
            vec![Section {
                title: "前门".into(),
                items: vec![
                    Item {
                        mark: Mark::Ok,
                        text: "证书验过".into()
                    },
                    Item {
                        mark: Mark::Bad,
                        text: "UDP 443 不通".into()
                    },
                    Item {
                        mark: Mark::Warn,
                        text: "时钟差 3 秒".into()
                    },
                ],
            }]
        );
    }

    #[test]
    fn not_a_report() {
        assert_eq!(parse(""), None);
        assert_eq!(parse("sudo: a password is required\n"), None);
        assert_eq!(parse("MoonSage 诊断报告 x\n【前门】\n  ✓ 好\n"), None); // 没有合计：输出被截断了
    }
}
