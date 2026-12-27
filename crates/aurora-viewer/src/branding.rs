//! BorAIlis's branding, all in one place (docs/borailis-hooks.md). BorAIlis
//! is a modified version of Aurora Viewer; with the `borailis` feature
//! every product name, logo, data folder and keyring entry below is
//! BorAIlis's own, never Aurora's (TRADEMARKS.md, "Modified versions"), and
//! Aurora's copyright and licence notices stay in the About window. Without
//! the feature they are Aurora's, unchanged.
//!
//! What is not here: the login's channel and the HTTP User-Agent, which the
//! `borailis` features of `aurora-net` and `aurora-version` switch, and the
//! "Aurora Viewer" of the interface's messages, which `aurora_i18n`
//! replaces once [`init`] names the product.

/// The product's name.
#[cfg(feature = "borailis")]
pub const NAME: &str = "BorAIlis";
#[cfg(not(feature = "borailis"))]
pub const NAME: &str = "Aurora Viewer";

/// The logo: window icon, splash, login screen, About, notifications.
/// BorAIlis's is a placeholder (assets/borailis/), not the Aurora wolf.
#[cfg(feature = "borailis")]
pub const LOGO_PNG: &[u8] = include_bytes!("../../../assets/borailis/borailis-logo.png");
#[cfg(not(feature = "borailis"))]
pub const LOGO_PNG: &[u8] = include_bytes!("../../../assets/branding/aurora-logo.png");

/// The one-colour mark of the interface's brand button.
#[cfg(feature = "borailis")]
pub const MARK_SVG: &[u8] = include_bytes!("../../../assets/borailis/borailis-logo-white.svg");
#[cfg(not(feature = "borailis"))]
pub const MARK_SVG: &[u8] = include_bytes!("../../../assets/branding/aurora-logo-white.svg");

/// The window's identity on the Linux desktop (Wayland app_id, X11
/// WM_CLASS): BorAIlis's windows are not grouped with Aurora's.
#[cfg(feature = "borailis")]
pub const DESKTOP_ID: &str = "borailis";
#[cfg(not(feature = "borailis"))]
pub const DESKTOP_ID: &str = "aurora-viewer";

/// The name on the session bus where a second launch hands its link over
/// (`slurl_handoff`): BorAIlis's links never go to a running Aurora.
#[cfg(all(target_os = "linux", feature = "borailis"))]
pub const BUS_NAME: &str = "org.borailis.BorAIlis";
#[cfg(all(target_os = "linux", not(feature = "borailis")))]
pub const BUS_NAME: &str = "org.aurora_viewer.AuroraViewer";

/// Whether this build writes its menu entry at start (`desktop_entry`):
/// the entry is Aurora's, `aurora-viewer.desktop`, which BorAIlis leaves
/// alone.
#[cfg(target_os = "linux")]
pub const INSTALLS_DESKTOP_ENTRY: bool = !cfg!(feature = "borailis");

/// The system keyring's services: BorAIlis never reads Aurora's saved
/// logins, nor writes over them.
#[cfg(feature = "borailis")]
pub const KEYRING: [&str; 3] = ["BorAIlis", "BorAIlis MFA", "BorAIlis Proxy"];
#[cfg(not(feature = "borailis"))]
pub const KEYRING: [&str; 3] = ["Aurora Viewer", "Aurora Viewer MFA", "Aurora Viewer Proxy"];

/// The keyring entries of the disk cache's key and of the crash reports'
/// GitHub authorization.
#[cfg(feature = "borailis")]
pub const CACHE_KEYRING: &str = "BorAIlis cache";
#[cfg(not(feature = "borailis"))]
pub const CACHE_KEYRING: &str = "Aurora Viewer cache";
#[cfg(feature = "borailis")]
pub const GITHUB_KEYRING: &str = "BorAIlis GitHub";
#[cfg(not(feature = "borailis"))]
pub const GITHUB_KEYRING: &str = "Aurora Viewer GitHub";

/// The folder made inside a cache location the person chooses.
#[cfg(feature = "borailis")]
pub const CACHE_ROOT_NAME: &str = "BorAIlisCache";
#[cfg(not(feature = "borailis"))]
pub const CACHE_ROOT_NAME: &str = "AuroraViewerCache";

/// Windows' notification identity.
#[cfg(feature = "borailis")]
pub const AUMID: &str = "BorAIlis.Viewer";
#[cfg(not(feature = "borailis"))]
pub const AUMID: &str = "Aurora.Viewer";

/// Where "Report a bug" goes: BorAIlis has no tracker yet, and its bugs
/// never go to Aurora's.
#[cfg(feature = "borailis")]
pub const NEW_ISSUE: Option<&str> = None;
#[cfg(not(feature = "borailis"))]
pub const NEW_ISSUE: Option<&str> = Some(crate::links::NEW_ISSUE);

/// Whether a crash opens the report window, which sends to Aurora's
/// tracker: BorAIlis keeps its crash reports on this computer.
pub const CRASH_REPORT_WINDOW: bool = !cfg!(feature = "borailis");

/// The application's folders (settings, cache, logs, plug-ins, Blender
/// Live): BorAIlis's own, so it never shares a file with an Aurora
/// installation. The agent bridge (borailis-bridge `settings::Paths`) uses
/// the same.
pub fn project_dirs() -> Option<directories::ProjectDirs> {
    #[cfg(feature = "borailis")]
    let (org, app) = ("BorAIlis", "BorAIlis");
    #[cfg(not(feature = "borailis"))]
    let (org, app) = ("Aurora", "AuroraViewer");
    directories::ProjectDirs::from("org", org, app)
}

/// The About window's line under Aurora's notices (GPLv3 §5(a)).
#[cfg(feature = "borailis")]
pub const MODIFIED_NOTICE: Option<&str> = Some(
    "BorAIlis is a modified version of Aurora Viewer (github.com/Aurora-Viewer/Aurora-Viewer), changed by the \
     BorAIlis contributors from December 2026 on. It is not made, endorsed or supported by the Aurora Viewer team.",
);
#[cfg(not(feature = "borailis"))]
pub const MODIFIED_NOTICE: Option<&str> = None;

/// Whether the login screen, the Help menu, Preferences and About show the
/// Aurora project's own pages: its news, Discord, website, wiki and privacy
/// policy. BorAIlis has none yet, and Aurora's don't speak for it.
pub const PROJECT_PAGES: bool = !cfg!(feature = "borailis");

/// Whether the Aurora team's avatars carry its mark: BorAIlis has no staff.
pub const TEAM_MARK: bool = !cfg!(feature = "borailis");

/// The code link's words where they are not the message's: BorAIlis links
/// to the project it is made from, by its name.
#[cfg(feature = "borailis")]
pub const SOURCE_LABEL: Option<&str> = Some("Aurora Viewer");
#[cfg(not(feature = "borailis"))]
pub const SOURCE_LABEL: Option<&str> = None;

/// Messages about Aurora itself, which keep its name (a key, or the start
/// of keys): its team and its credits, its wiki and privacy policy, the
/// ffmpeg it publishes, the inventory folder and the Blender and Maya
/// plug-ins that carry its name, the northern lights, the demo's places.
#[cfg(feature = "borailis")]
const KEEP: &[&str] = &[
    "about-credits-*",
    "nameplate-aurora-staff*",
    "director-ffmpeg-pack-*",
    "ui-weather-northern-lights-*",
    "picker-aurora-tab",
    "picker-empty-library",
    "texture-library-*",
    "livemesh-shape-connect",
    "livemesh-token-refused",
    "livemesh-summary-waiting",
    "livemesh-empty-waiting-text",
    "livemesh-step-connect-text",
    "livemesh-maya-plugin",
    "blender-live-maya-instructions",
    "blender-live-instructions",
    "app-aurora-elsewhere",
    "common-aurora-demo",
    "common-aurora-plaza",
    "demo-*",
    "ui-bars-wiki",
    "ui-options-privacy-policy-hint",
    "notecard-markdown-demo",
];

/// At startup, before any message is shown.
pub fn init() {
    #[cfg(feature = "borailis")]
    aurora_i18n::set_product_name(NAME, KEEP);
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_brand_is_borailis_own() {
        if cfg!(feature = "borailis") {
            assert_eq!(super::NAME, "BorAIlis");
            assert!(super::KEYRING.iter().all(|s| !s.contains("Aurora")));
            assert_ne!(super::LOGO_PNG, include_bytes!("../../../assets/branding/aurora-logo.png"));
            if let Some(d) = super::project_dirs() {
                let p = d.config_dir().to_string_lossy().to_lowercase();
                assert!(p.contains("borailis") && !p.contains("aurora"), "{p}");
            }
        }
    }
}
