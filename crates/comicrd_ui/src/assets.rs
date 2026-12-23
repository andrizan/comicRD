//! What the app's asset source has to serve: icons.

use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString};

use crate::icons::AppIconAssets;

/// The app's icons, then the ones the Kit's own components draw.
///
/// The Kit's default bundle holds 107 of its 1,830 icons, and about half of
/// ours are not among them. Embedding the full catalogue for a handful would
/// be wasteful, so only the ones [`crate::AppIcon`] names are added.
#[derive(Clone, Copy, Debug, Default)]
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match AppIconAssets.load(path)? {
            Some(icon) => Ok(Some(icon)),
            None => gpui_kit::assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = AppIconAssets.list(path)?;
        for kit in gpui_kit::assets::Assets.list(path)? {
            if !paths.contains(&kit) {
                paths.push(kit);
            }
        }
        Ok(paths)
    }
}
