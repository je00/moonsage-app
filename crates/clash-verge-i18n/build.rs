// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11（Z8j）。rust-i18n 的 i18n! 在编译时读 locales/，但不告诉 cargo：只改 yml 时这个 crate
// 不重编，程序里还是旧文案（取不到的键原样显示键名）。照 locales/ 整个目录（含子目录）重跑。
fn main() {
    println!("cargo:rerun-if-changed=locales");
}
