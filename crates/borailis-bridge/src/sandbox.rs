//! The agent's sandbox (docs/agent-bridge-plan.md §5.1): the only folders
//! the bridge writes to. The person names them (`shots_dirs` in
//! agent-bridge.json); the bridge never can. A picture goes directly into
//! one of them, under a plain file name: no relative path, no subfolder, no
//! `..`, no link. It is written beside its name and renamed over it, so a
//! link put at that name is replaced, never followed.

use std::path::{Component, Path, PathBuf};

/// Where a picture asked for at `requested` may go: the path itself, once
/// its folder is one of `allowed` and its name is plain.
pub fn picture_target(requested: &Path, allowed: &[PathBuf]) -> Result<PathBuf, String> {
    if !requested.is_absolute() {
        return Err("the picture's path must be absolute".into());
    }
    if requested
        .components()
        .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return Err("the picture's path may not hold . or ..".into());
    }
    let name = requested
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("the picture needs a file name")?;
    if name.starts_with('.') || name.chars().any(|c| c.is_control() || matches!(c, ':' | '\\' | '/')) {
        return Err("the picture's file name must be a plain name".into());
    }
    let parent = requested.parent().ok_or("the picture needs a folder")?;
    let parent = parent
        .canonicalize()
        .map_err(|_| format!("the folder {} doesn't exist", parent.display()))?;
    let inside = allowed.iter().any(|dir| dir.canonicalize().is_ok_and(|d| d == parent));
    if !inside {
        return Err(format!(
            "pictures go only into the folders named in agent-bridge.json (shots_dirs), not {}",
            parent.display()
        ));
    }
    if std::fs::symlink_metadata(parent.join(name)).is_ok_and(|m| !m.is_file()) {
        return Err("something other than a file has the picture's name".into());
    }
    Ok(parent.join(name))
}

/// Write `bytes` at `target` (checked by [`picture_target`]): into a new
/// file beside it (created, never opened if it exists, so never through a
/// link), then renamed over the name.
pub fn write_beside(target: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let dir = target.parent().ok_or_else(|| std::io::Error::other("no folder"))?;
    let tmp = dir.join(format!(".borailis-{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| {
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        std::fs::rename(&tmp, target)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> PathBuf {
        let d = std::env::temp_dir().join(format!("borailis-sandbox-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(d.join("shots/sub")).expect("dirs");
        d
    }

    #[test]
    fn only_a_plain_name_directly_in_an_allowed_folder() {
        let d = temp();
        let shots = d.join("shots");
        let ok = picture_target(&shots.join("20261205-1.bmp"), std::slice::from_ref(&shots)).expect("allowed");
        assert_eq!(ok.file_name().and_then(|n| n.to_str()), Some("20261205-1.bmp"));
        for bad in [
            PathBuf::from("rel.bmp"),
            shots.join("sub/x.bmp"),
            shots.join("../x.bmp"),
            shots.join(".hidden"),
            d.join("x.bmp"),
            PathBuf::from("/etc/passwd"),
        ] {
            assert!(picture_target(&bad, std::slice::from_ref(&shots)).is_err(), "{}", bad.display());
        }
        assert!(picture_target(&shots.join("x.bmp"), &[]).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_in_place_is_replaced_never_followed() {
        let d = temp();
        let shots = d.join("shots");
        let outside = d.join("outside.txt");
        std::fs::write(&outside, b"keep").expect("write");
        // a link to a folder is refused outright
        std::os::unix::fs::symlink(&d, shots.join("dirlink")).expect("link");
        assert!(picture_target(&shots.join("dirlink"), std::slice::from_ref(&shots)).is_err());
        // a link to a file: the write replaces the link, the file stays
        let name = shots.join("shot.bmp");
        std::os::unix::fs::symlink(&outside, &name).expect("link");
        let target = picture_target(&name, std::slice::from_ref(&shots)).unwrap_or(name.clone());
        write_beside(&target, b"picture").expect("written");
        assert_eq!(std::fs::read(&outside).expect("read"), b"keep");
        assert_eq!(std::fs::read(&name).expect("read"), b"picture");
        assert!(!std::fs::symlink_metadata(&name).expect("meta").file_type().is_symlink());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_reached_through_a_link_counts_as_its_real_place() {
        let d = temp();
        let shots = d.join("shots");
        std::os::unix::fs::symlink(&d, d.join("way")).expect("link");
        // d/way/shots is d/shots
        assert!(picture_target(&d.join("way/shots/a.bmp"), std::slice::from_ref(&shots)).is_ok());
        // d/way is d, not allowed
        assert!(picture_target(&d.join("way/a.bmp"), std::slice::from_ref(&shots)).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
}
