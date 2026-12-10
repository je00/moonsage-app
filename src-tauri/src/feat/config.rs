use crate::config::{Config, IVerge};
use anyhow::Result;
use clash_verge_draft::SharedDraft;
use serde_yaml_ng::Mapping;
use tokio::sync::MutexGuard;

pub async fn patch_clash(patch: &Mapping) -> Result<()> {
    // MoonSage（92b 复看低 N3）：Linux 上外部控制开着时不存空的、默认的密钥，换成随机的
    #[cfg(target_os = "linux")]
    let hardened = {
        let mut p = patch.clone();
        let (on, current) = crate::moonsage::controller_secret::current().await;
        if crate::moonsage::controller_secret::harden(&mut p, on, current.as_deref()).map_err(anyhow::Error::msg)? {
            clash_verge_logging::logging!(
                info,
                clash_verge_logging::Type::Config,
                "external controller secret was empty or default, replaced with a random one"
            );
        }
        p
    };
    #[cfg(target_os = "linux")]
    let patch = &hardened;
    let config_write = Config::try_lock_config_write()?;
    super::executor::apply(
        &config_write,
        super::executor::Patch::Clash(patch),
        super::effects::clash_effects(patch),
    )
    .await
}

/// Apply a patch, then reconcile TUN when its setting changes.
///
/// TUN patches do not always produce a Run State transition, so reconciliation is explicit.
pub async fn patch_verge(patch: &IVerge, not_save_file: bool) -> Result<()> {
    // MoonSage（92，moonsage 仓库 linux-desktop-方案.md E6）：Linux 上别的 mihomo（Clash Verge）的虚拟网卡开着时不开我们的，两个会抢路由
    #[cfg(target_os = "linux")]
    if patch.enable_tun_mode == Some(true) {
        crate::moonsage::tun_watch_linux::refuse_if_peer().await?;
    }
    apply_verge_patch(patch, not_save_file).await?;
    if patch.enable_tun_mode.is_some() {
        super::reconcile_tun_availability().await;
    }
    // MoonSage（92b 复看低 N3）：Linux 上刚打开外部控制、密钥还是空或默认值：换成随机的
    #[cfg(target_os = "linux")]
    if patch.enable_external_controller == Some(true) {
        let (on, current) = crate::moonsage::controller_secret::current().await;
        if let Some(secret) =
            crate::moonsage::controller_secret::needs_new(on, current.as_deref()).map_err(anyhow::Error::msg)?
        {
            patch_clash(&secret).await?;
        }
    }
    Ok(())
}

/// Apply a patch without post-update reconciliation.
pub(super) async fn apply_verge_patch(patch: &IVerge, not_save_file: bool) -> Result<()> {
    let config_write = Config::lock_config_write().await;
    apply_verge_patch_locked(&config_write, patch, not_save_file).await
}

/// Apply a patch with the shared configuration write lock already held.
/// Callers must pass the guard returned by [`Config::lock_config_write`].
pub(super) async fn apply_verge_patch_locked(
    _config_write: &MutexGuard<'_, ()>,
    patch: &IVerge,
    not_save_file: bool,
) -> Result<()> {
    super::executor::apply(
        _config_write,
        super::executor::Patch::Verge {
            patch,
            persist: !not_save_file,
        },
        super::effects::verge_effects(patch),
    )
    .await
}

pub async fn fetch_verge_config() -> Result<SharedDraft<IVerge>> {
    let draft = Config::verge().await;
    let data = draft.data_arc();
    Ok(data)
}
