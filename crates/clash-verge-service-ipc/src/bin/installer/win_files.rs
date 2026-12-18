// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加
use super::{remove_ordinary_file_if_exists, sha256};
use anyhow::{Context, Result, ensure};
use std::{fs, path::Path};

// Only .old and .next are excluded from approved core lookup. Never change
// the live path registered with WFP, even when the old image is still mapped.
pub(super) fn replace(live: &Path, next: &Path, original: Option<[u8; 32]>, restore: bool) -> Result<()> {
    let name = live
        .file_name()
        .and_then(|v| v.to_str())
        .context("invalid binary name")?;
    let backup = live.with_file_name(format!(".old-{name}.old"));
    if !restore {
        remove_ordinary_file_if_exists(&backup)?;
        if let Some(hash) = original {
            ensure!(sha256(live)? == hash, "live binary changed during preflight");
            fs::rename(live, &backup)?;
        } else {
            ensure!(!live.try_exists()?);
        }
        fs::rename(next, live)?;
    } else {
        if let Some(hash) = original {
            if live.try_exists()? && sha256(live)? == hash {
                return Ok(());
            }
            ensure!(sha256(&backup)? == hash, "invalid previous image");
        }
        if live.try_exists()? {
            remove_ordinary_file_if_exists(next)?;
            fs::rename(live, next)?;
        }
        if original.is_some() {
            fs::rename(backup, live)?;
        }
        let _ = fs::remove_file(next);
    }
    Ok(())
}
