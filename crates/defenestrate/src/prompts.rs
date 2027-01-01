//! Which windows only ask you something, and go straight to your hands. Most dialogs
//! say which window they belong to, and hang on that. These come from programs that show
//! nothing else, and often cannot say.

/// What they call themselves (their app ID). Each was seen to on a virtual computer,
/// except for two that showed nothing there: their names are from their source.
///
/// Those of LXQt, its portal too, leave it empty, so there is no telling.
const PROMPTS: &[&str] = &[
    // For your password, to change something about the system (polkit).
    "gay.vaskel.soteria",
    // From its source.
    "hyprpolkitagent",
    "io.elementary.desktop.agent-polkit",
    "lxpolkit",
    // From its source.
    "org.kde.polkit-kde-authentication-agent-1",
    "polkit-gnome-authentication-agent-1",
    "polkit-mate-authentication-agent-1",
    // For that of the keyring, or of a key.
    "gcr-prompter",
    "org.gnupg.pinentry-qt",
    // For a file, or leave to do something (portals).
    "org.freedesktop.impl.portal.desktop.kde",
    "xdg-desktop-portal-gtk",
];

/// Whether an app of this name shows nothing but prompts.
pub fn is_prompt(app_id: &str) -> bool {
    PROMPTS.contains(&app_id)
}
