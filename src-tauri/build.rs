fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        // Tauri's resource is linked to the app binary, but not to Rust unit-test harnesses or examples.
        // Give non-app targets their own manifest so tests and examples can resolve TaskDialogIndirect.
        let out_dir = std::env::var_os("OUT_DIR").ok_or_else(|| std::io::Error::other("OUT_DIR is not set"))?;
        let manifest_path = std::path::PathBuf::from(out_dir).join("windows-test-manifest.xml");
        std::fs::write(
            &manifest_path,
            r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency>
    <dependentAssembly>
      <assemblyIdentity
        type="win32"
        name="Microsoft.Windows.Common-Controls"
        version="6.0.0.0"
        processorArchitecture="*"
        publicKeyToken="6595b64144ccf1df"
        language="*"
      />
    </dependentAssembly>
  </dependency>
</assembly>
"#,
        )?;
        let manifest_display = manifest_path.display();
        if std::env::var_os("CARGO_FEATURE_CLIPPY").is_some() {
            println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
            println!("cargo:rustc-link-arg=/MANIFESTINPUT:{manifest_display}");
        } else {
            println!("cargo:rustc-link-arg-examples=/MANIFEST:EMBED");
            println!("cargo:rustc-link-arg-examples=/MANIFESTINPUT:{manifest_display}");
        }
    }

    moonsage_bundle()?;

    #[cfg(feature = "clippy")]
    {
        println!("cargo:warning=Skipping tauri_build during Clippy");
    }

    #[cfg(not(feature = "clippy"))]
    tauri_build::build();

    Ok(())
}

/// MoonSage 新加，2026-11（Z8g 方案第一节 6）：App 带的 moonsaged。
/// - resources/moonsage/ 在：它的 SHA256SUMS 的 sha256 要等于 moonsage-bundle.json 钉的，对不上就停；把版本和这个摘要编进 App
///   （src/moonsage/bundle.rs 读，root 那段拿它核）。
/// - 不在：release 构建（给人用的包）停下，不出不带 moonsaged 的包；debug（开发、测试包）可以不带。
fn moonsage_bundle() -> Result<(), Box<dyn std::error::Error>> {
    use sha2::{Digest as _, Sha256};
    println!("cargo:rerun-if-changed=moonsage-bundle.json");
    println!("cargo:rerun-if-changed=resources/moonsage/SHA256SUMS");
    println!("cargo:rerun-if-changed=resources/moonsage/VERSION");
    let (mut version, mut sums) = (String::new(), String::new());
    // 按平台钉（Z9c）：键和 moonsage 仓库发布的 client-packages.json 的 id 同名。macOS、Linux 按 CPU 分 arm64、amd64，
    // Windows 只出 x64（Z9 方案 D13）（oss-ci-release-signing，moonsage 仓库 docs/oss-ci-release-方案.md 第四节）
    let key = match (
        std::env::var("CARGO_CFG_TARGET_OS").as_deref(),
        std::env::var("CARGO_CFG_TARGET_ARCH").as_deref(),
    ) {
        (Ok("macos"), Ok("aarch64")) => Some("darwin-arm64"),
        (Ok("macos"), Ok("x86_64")) => Some("darwin-amd64"),
        (Ok("windows"), Ok("x86_64")) => Some("windows-amd64"),
        (Ok("linux"), Ok("x86_64")) => Some("linux-amd64"),
        (Ok("linux"), Ok("aarch64")) => Some("linux-arm64"),
        _ => None,
    };
    if let Some(key) = key {
        let dir = std::path::Path::new("resources/moonsage");
        if dir.join("SHA256SUMS").is_file() {
            let pin: serde_json::Value = serde_json::from_str(&std::fs::read_to_string("moonsage-bundle.json")?)?;
            let want = pin[key]["sums_sha256"].as_str().unwrap_or_default();
            let got: String = Sha256::digest(std::fs::read(dir.join("SHA256SUMS"))?)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            if got != want {
                return Err(format!(
                    "resources/moonsage/ 和 moonsage-bundle.json 里 {key} 钉的不是同一份（SHA256SUMS 的 sha256 {got}，钉的 {want}）：用 MOONSAGE_PKG 重跑 prebuild"
                )
                .into());
            }
            version = std::fs::read_to_string(dir.join("VERSION"))?.trim().to_string();
            sums = got;
        } else if std::env::var("PROFILE").as_deref() == Ok("release") {
            return Err(format!("正式构建要带 moonsaged：用 MOONSAGE_PKG=<moonsage 仓库这个平台（{key}）的 package.sh 打的包> 跑 pnpm prebuild").into());
        }
    }
    println!("cargo:rustc-env=MOONSAGE_PKG_VERSION={version}");
    println!("cargo:rustc-env=MOONSAGE_PKG_SUMS_SHA256={sums}");
    Ok(())
}
