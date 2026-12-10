#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChannelIdentity {
    pub id: &'static str,
    pub service_slug: &'static str,
    pub windows_service_name: &'static str,
    pub service_display_name: &'static str,
    pub macos_app_bundle_id: &'static str,
    pub macos_service_id: &'static str,
}

// MoonSage：身份改成 MoonSage 自己的，和 Clash Verge 的服务一样都不共用（Z8g 方案第一节 2）。
// bundle id 和 App 的 identifier 一样（tests/moonsage/release.test.ts 核）。
const PRODUCTION: ChannelIdentity = ChannelIdentity {
    id: "production",
    service_slug: "moonsage-service",
    windows_service_name: "moonsage_service",
    service_display_name: "MoonSage Service",
    macos_app_bundle_id: "io.github.je00.moonsage",
    macos_service_id: "io.github.je00.moonsage.service",
};

const DEVELOPMENT: ChannelIdentity = ChannelIdentity {
    id: "development",
    service_slug: "moonsage-service-dev",
    windows_service_name: "moonsage_service_dev",
    service_display_name: "MoonSage Development Service",
    macos_app_bundle_id: "io.github.je00.moonsage.dev",
    macos_service_id: "io.github.je00.moonsage.dev.service",
};

#[cfg(not(feature = "development-channel"))]
pub const CHANNEL_IDENTITY: ChannelIdentity = PRODUCTION;
#[cfg(feature = "development-channel")]
pub const CHANNEL_IDENTITY: ChannelIdentity = DEVELOPMENT;

/// 另一个通道（正式版对开发版）：它的 helper 闲着不算残留。
#[cfg(not(feature = "development-channel"))]
pub const OTHER_CHANNEL_IDENTITY: ChannelIdentity = DEVELOPMENT;
#[cfg(feature = "development-channel")]
pub const OTHER_CHANNEL_IDENTITY: ChannelIdentity = PRODUCTION;

/// MoonSage：服务程序的名字（Cargo.toml 的 [[bin]]，装进 helper 包、残留检查认的都是它；第一节 3）
pub const SERVICE_BINARY: &str = "moonsage-service";
pub const SERVICE_SLUG: &str = CHANNEL_IDENTITY.service_slug;
pub const WINDOWS_SERVICE_NAME: &str = CHANNEL_IDENTITY.windows_service_name;
pub const SERVICE_DISPLAY_NAME: &str = CHANNEL_IDENTITY.service_display_name;
pub const MACOS_APP_BUNDLE_ID: &str = CHANNEL_IDENTITY.macos_app_bundle_id;
pub const MACOS_SERVICE_ID: &str = CHANNEL_IDENTITY.macos_service_id;

#[cfg(test)]
mod tests {
    use super::CHANNEL_IDENTITY;

    #[test]
    fn compiled_channel_has_a_self_consistent_identity() {
        assert!(!CHANNEL_IDENTITY.id.is_empty());
        assert!(CHANNEL_IDENTITY.service_slug.starts_with("moonsage-service"));
        assert!(CHANNEL_IDENTITY.windows_service_name.starts_with("moonsage_service"));
        assert!(
            CHANNEL_IDENTITY
                .macos_service_id
                .starts_with(CHANNEL_IDENTITY.macos_app_bundle_id)
        );
    }

    // MoonSage（Z8g 方案第一节 2、验收题 A1）：和 Clash Verge 的服务分开，一样都不共用
    #[test]
    fn moonsage_identity() {
        let (id, slug, bundle, service, windows) = if cfg!(feature = "development-channel") {
            (
                "development",
                "moonsage-service-dev",
                "io.github.je00.moonsage.dev",
                "io.github.je00.moonsage.dev.service",
                "moonsage_service_dev",
            )
        } else {
            (
                "production",
                "moonsage-service",
                "io.github.je00.moonsage",
                "io.github.je00.moonsage.service",
                "moonsage_service",
            )
        };
        assert_eq!(CHANNEL_IDENTITY.id, id);
        assert_eq!(CHANNEL_IDENTITY.service_slug, slug);
        assert_eq!(CHANNEL_IDENTITY.macos_app_bundle_id, bundle);
        assert_eq!(CHANNEL_IDENTITY.macos_service_id, service);
        assert_eq!(CHANNEL_IDENTITY.windows_service_name, windows);
        assert!(CHANNEL_IDENTITY.service_display_name.starts_with("MoonSage"));
        assert_eq!(crate::SERVICE_BINARY, "moonsage-service");
        assert_eq!(crate::OWNER_TOKEN_FILE_NAME, ".moonsage-service-owner-token");
        #[cfg(all(target_os = "macos", not(feature = "test")))]
        assert_eq!(crate::IPC_PATH, format!("/var/run/{slug}/service.sock"));
        #[cfg(all(target_os = "linux", not(feature = "test")))]
        assert_eq!(crate::IPC_PATH, format!("/run/{slug}/service.sock"));
    }
}
