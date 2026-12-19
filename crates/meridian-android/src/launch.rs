//! The launcher's hand-off file (`docs/meridian.md`, "Hand-off"): `<home>/launch.json` says which
//! profile the game runs and which extra arguments it takes, in the `--key value` shape the
//! desktop command line takes. The same file is what a future Meridian launcher process writes
//! before it starts the game; with none, the default profile runs, which is the whole v1 story.
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// The hand-off as the launcher wrote it. Unknown fields are kept by serde and ignored here, so
/// older launchers still start newer shells and the other way round.
#[derive(Deserialize, Default)]
#[serde(default)]
struct HandOff {
    /// The profile folder under `<home>/profiles` the game plays. Empty names the default one.
    profile: String,
    /// Extra game arguments (`--fullscreen`, `--creative`, ...), after the shell's own.
    args: Vec<String>,
}

/// What [`super::android_main`] runs the engine with: the profile's game folder (the process
/// changes into it) and the argument list the engine's startup reads
/// (`sunrise_client::entry::prepare`, "MERIDIAN PORT").
pub(crate) struct Launch {
    profile: String,
    extra: Vec<String>,
}

impl Launch {
    /// Reads `<home>/launch.json` when it parses, and the defaults when it does not exist. A
    /// damaged file falls back to the defaults and says so in the log: the game still starts.
    pub(crate) fn take(home: &Path) -> Self {
        match std::fs::read_to_string(home.join("launch.json")) {
            Ok(text) => match serde_json::from_str::<HandOff>(&text) {
                Ok(hand_off) => Self {
                    profile: if hand_off.profile.is_empty() {
                        "default".to_owned()
                    } else {
                        hand_off.profile
                    },
                    extra: hand_off.args,
                },
                Err(error) => {
                    eprintln!(
                        "Meridian: launch.json is damaged ({error}); the default profile runs"
                    );
                    Self::default()
                }
            },
            Err(_) => Self::default(),
        }
    }

    /// The profile's folder: `<home>/profiles/<profile>`, the `--game-dir` a desktop start takes.
    /// One path part, so a profile name cannot climb out of the profiles folder.
    pub(crate) fn game_dir(&self, home: &Path) -> PathBuf {
        let name: String = self
            .profile
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        home.join("profiles").join(name)
    }

    /// The arguments `sunrise_client::entry::prepare` reads: the game folder first, then the
    /// launcher's extras.
    pub(crate) fn args(&self) -> Vec<String> {
        let mut args = Vec::with_capacity(self.extra.len() + 2);
        if let Ok(dir) = std::env::current_dir() {
            args.push("--game-dir".to_owned());
            args.push(dir.to_string_lossy().into_owned());
        }
        args.extend(self.extra.iter().cloned());
        args
    }

    /// Adds one `--key value` pair (the sign-in's `--session-file`; MERIDIAN PORT).
    pub(crate) fn push(&mut self, key: &str, value: &str) {
        self.extra.push(key.to_owned());
        self.extra.push(value.to_owned());
    }
}

impl Default for Launch {
    fn default() -> Self {
        Self {
            profile: "default".to_owned(),
            extra: Vec::new(),
        }
    }
}
