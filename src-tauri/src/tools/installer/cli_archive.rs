use std::fs;
use std::path::{Path, PathBuf};

use super::{exe_suffix, set_executable};
use crate::error::{LauncherError, Result};

pub(super) fn binary_path(root: &Path) -> PathBuf {
    let name = format!("codex{}", exe_suffix());
    if root.join("codex-package.json").is_file() {
        root.join("bin").join(name)
    } else {
        root.join(name)
    }
}

pub(super) fn stage(extract: &Path, output: &Path, target: &str) -> Result<()> {
    let vendor = extract.join("package/vendor").join(target);
    let manifest = vendor.join("codex-package.json");
    if manifest.is_file() {
        let raw = fs::read(&manifest).map_err(|e| LauncherError::io(&manifest, e))?;
        let metadata: serde_json::Value = serde_json::from_slice(&raw)?;
        let entrypoint = format!("bin/codex{}", exe_suffix());
        if metadata["layoutVersion"] != 1
            || metadata["target"] != target
            || metadata["entrypoint"] != entrypoint
            || metadata["resourcesDir"] != "codex-resources"
            || metadata["pathDir"] != "codex-path"
        {
            return Err(LauncherError::Installation("INSTALL_PACKAGE_INVALID"));
        }
        for required in [entrypoint, format!("codex-path/rg{}", exe_suffix())] {
            require_file(&vendor.join(required))?;
        }
        if !vendor.join("codex-resources").is_dir() {
            return Err(LauncherError::Installation("INSTALL_PACKAGE_INVALID"));
        }
        // Preserve helpers, runtime libraries and future resources from the verified archive.
        copy_tree(&vendor, output)?;
        return Ok(());
    }

    let codex = vendor.join(format!("codex/codex{}", exe_suffix()));
    let rg = vendor.join(format!("path/rg{}", exe_suffix()));
    require_file(&codex)?;
    require_file(&rg)?;
    fs::create_dir_all(output.join("codex-resources")).map_err(|e| LauncherError::io(output, e))?;
    copy_tree(&vendor.join("codex"), &output.join("codex-resources"))?;
    fs::rename(
        output
            .join("codex-resources")
            .join(codex.file_name().unwrap()),
        binary_path(output),
    )
    .map_err(|e| LauncherError::io(output, e))?;
    let rg_output = output.join("codex-resources").join(rg.file_name().unwrap());
    fs::copy(&rg, &rg_output).map_err(|e| LauncherError::io(&rg, e))?;
    set_executable(&binary_path(output))?;
    set_executable(&rg_output)
}

fn require_file(path: &Path) -> Result<()> {
    if path.is_file() {
        return Ok(());
    }
    Err(LauncherError::Installation("INSTALL_PACKAGE_INVALID"))
}

pub(super) fn copy_tree(source: &Path, target: &Path) -> Result<()> {
    fs::create_dir_all(target).map_err(|e| LauncherError::io(target, e))?;
    for entry in fs::read_dir(source).map_err(|e| LauncherError::io(source, e))? {
        let entry = entry.map_err(|e| LauncherError::io(source, e))?;
        let kind = entry
            .file_type()
            .map_err(|e| LauncherError::io(entry.path(), e))?;
        let destination = target.join(entry.file_name());
        if kind.is_dir() {
            copy_tree(&entry.path(), &destination)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), &destination).map_err(|e| LauncherError::io(&destination, e))?;
            let permissions = fs::metadata(entry.path())
                .map_err(|e| LauncherError::io(entry.path(), e))?
                .permissions();
            fs::set_permissions(&destination, permissions)
                .map_err(|e| LauncherError::io(&destination, e))?;
        } else {
            return Err(LauncherError::Installation("INSTALL_PACKAGE_INVALID"));
        }
    }
    Ok(())
}
