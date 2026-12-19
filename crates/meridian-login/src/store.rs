//! The phone's account store, beside the sign-in flow (`crate`): `accounts.json` holds the
//! public profiles (docs/microsoft-account.md), the tokens live in one private file per
//! account. The app's private folder is the keychain Android gives a Rust shell: the folder is
//! the app's alone, and the secret files keep the owner-only mode the engine asks of session
//! files (`sunrise-client-render`'s `auth::AuthSession`). Secrets are never logged; their
//! `Debug` stays hidden.
//!
//! The desktop launcher's store reaches a real OS keychain where one exists and keeps
//! `owns` beside the tokens so no plain file can claim ownership; this store keeps both rules.
use crate::{Account, Secrets};
use std::path::{Path, PathBuf};

/// The account store under the game home (`SUNRISE_HOME` on the phone, `--home` on a computer).
pub struct Store {
    root: PathBuf,
}

/// The store's public file: which profiles are saved and which one plays.
#[derive(serde::Serialize, serde::Deserialize, Default)]
struct AccountsFile {
    #[serde(default)]
    selected: Option<String>,
    #[serde(default)]
    accounts: Vec<Account>,
}

impl Store {
    pub fn new(home: &Path) -> Self {
        Self {
            root: home.join("accounts"),
        }
    }

    /// The public file, `<home>/accounts.json`.
    fn file(&self) -> PathBuf {
        self.root
            .parent()
            .unwrap_or(&self.root)
            .join("accounts.json")
    }

    /// One account's secret file, `<home>/accounts/<uuid>.json`, owner-only.
    fn secrets_path(&self, uuid: &str) -> PathBuf {
        // One path part, so a crafted name cannot climb out of the accounts folder.
        let safe: String = uuid
            .chars()
            .map(|c| if c.is_ascii_hexdigit() { c } else { '_' })
            .collect();
        self.root.join(format!("{safe}.json"))
    }

    fn read_public(&self) -> AccountsFile {
        std::fs::read_to_string(self.file())
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    fn write_public(&self, file: &AccountsFile) -> Result<(), String> {
        write_private_enough(
            &self.file(),
            &serde_json::to_string_pretty(file).map_err(|e| e.to_string())?,
        )
    }

    /// The saved profiles, oldest first.
    pub fn load(&self) -> Vec<Account> {
        self.read_public().accounts
    }

    /// The account that plays and its tokens. A profile whose secret file is gone is listed
    /// still: signing in again restores it (`note_sign_in_required` marks it meanwhile).
    pub fn selected(&self) -> Option<(Account, Secrets)> {
        let file = self.read_public();
        let uuid = file.selected.clone()?;
        let account = file.accounts.iter().find(|a| a.uuid == uuid)?.clone();
        let secrets = self.read_secrets(&uuid)?;
        Some((account, secrets))
    }

    fn read_secrets(&self, uuid: &str) -> Option<Secrets> {
        let text = std::fs::read_to_string(self.secrets_path(uuid)).ok()?;
        serde_json::from_str(&text).ok()
    }

    /// Plays `uuid` from now on (the next start and [`Self::selected`]).
    pub fn select(&self, uuid: &str) -> Result<(), String> {
        let mut file = self.read_public();
        if !file.accounts.iter().any(|a| a.uuid == uuid) {
            return Err(format!("{uuid} is not stored"));
        }
        file.selected = Some(uuid.to_owned());
        self.write_public(&file)
    }

    /// Saves a signed-in account (an upsert) and plays it.
    pub fn add(&self, account: &Account, secrets: &Secrets) -> Result<(), String> {
        self.write_secrets(&account.uuid, secrets)?;
        let mut file = self.read_public();
        file.accounts.retain(|a| a.uuid != account.uuid);
        file.accounts.push(account.clone());
        file.selected = Some(account.uuid.clone());
        self.write_public(&file)
    }

    /// Writes one account's tokens; the caller keeps renewals' rotated refresh token fresh.
    pub fn write_secrets(&self, uuid: &str, secrets: &Secrets) -> Result<(), String> {
        let text = serde_json::to_string(&secrets).map_err(|e| e.to_string())?;
        let path = self.secrets_path(uuid);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(&path, text).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Marks a stored account whose refresh token Microsoft refused: the next start asks for a
    /// fresh sign-in instead of failing the same way again.
    pub fn note_sign_in_required(&self, uuid: &str) {
        let Some(mut secrets) = self.read_secrets(uuid) else {
            return;
        };
        secrets.sign_in_required = true;
        let _ = self.write_secrets(uuid, &secrets);
    }

    /// Removes an account (the player's sign-out): the profile and its tokens.
    pub fn forget(&self, uuid: &str) -> Result<(), String> {
        let mut file = self.read_public();
        file.accounts.retain(|a| a.uuid != uuid);
        if file.selected.as_deref() == Some(uuid) {
            file.selected = file.accounts.first().map(|a| a.uuid.clone());
        }
        self.write_public(&file)?;
        match std::fs::remove_file(self.secrets_path(uuid)) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }

    /// The selected account's session JSON for the engine (`crate::game_session`), renewed when
    /// its Minecraft token ran out; a renewal's rotated tokens go straight back into the store.
    /// A refused refresh marks the account and fails with the sign-in-again message.
    pub fn session(&self, ep: &crate::Endpoints, client_id: &str) -> Result<String, String> {
        let (account, secrets) = self.selected().ok_or_else(|| {
            String::from("No account is signed in. Add one from the title screen's Sign in.")
        })?;
        match crate::renew(ep, client_id, &account, &secrets) {
            Ok((session, renewed)) => {
                if renewed.minecraft_expires_at != secrets.minecraft_expires_at {
                    let _ = self.write_secrets(&account.uuid, &renewed);
                }
                Ok(session)
            }
            Err(error) => {
                self.note_sign_in_required(&account.uuid);
                Err(error)
            }
        }
    }
}

/// A file only its owner reads: the store's rule for secrets and for the public file's folder.
fn write_private_enough(path: &Path, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, text).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Store").field("root", &self.root).finish()
    }
}

/// The store keeps no secrets in its public file; this only guards the shape for tests.
#[cfg(test)]
impl Store {
    fn public_json(&self) -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(self.file()).unwrap()).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MsTokens, now};
    use serde_json::json;

    fn store() -> (Store, PathBuf) {
        static UNIQUE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "meridian-login-test-{}-{}",
            std::process::id(),
            UNIQUE.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        (Store::new(&dir), dir)
    }

    fn account(uuid: &str) -> Account {
        Account {
            uuid: uuid.into(),
            name: "Steve".into(),
            skin: None,
            cape: None,
        }
    }

    fn secrets(token: &str, in_hours: u64) -> Secrets {
        serde_json::from_value(json!({
            "refresh_token": "r",
            "minecraft_token": token,
            "minecraft_expires_at": now() + in_hours * 3600,
            "xuid": "2535426889829490",
        }))
        .unwrap()
    }

    #[test]
    fn secrets_are_kept_in_owner_only_files() {
        let (store, dir) = store();
        store.add(&account("a"), &secrets("t", 1)).unwrap();
        let path = dir.join("accounts/a.json");
        assert!(path.exists(), "the secret file sits in the accounts folder");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o077, 0, "group and others read nothing");
        }
        let public = store.public_json();
        assert_eq!(public["selected"], "a");
        assert!(
            serde_json::to_string(&public)
                .unwrap()
                .find("minecraft_token")
                .is_none(),
            "the public file keeps no tokens"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn select_forget_and_a_lost_secret_file_behave() {
        let (store, dir) = store();
        store.add(&account("a"), &secrets("t", 1)).unwrap();
        store.add(&account("b"), &secrets("t2", 1)).unwrap();
        store.select("a").unwrap();
        let (selected, _) = store.selected().unwrap();
        assert_eq!(selected.uuid, "a");
        store.forget("a").unwrap();
        assert!(!dir.join("accounts/a.json").exists());
        assert_eq!(
            store.selected().unwrap().0.uuid,
            "b",
            "the first left plays"
        );
        // A profile whose secret file is gone stays listed but cannot play.
        store.forget("b").unwrap();
        store.add(&account("c"), &secrets("t3", 1)).unwrap();
        std::fs::remove_file(dir.join("accounts/c.json")).unwrap();
        assert!(store.selected().is_none());
        assert_eq!(store.load().len(), 1, "the profile is still listed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_refused_refresh_marks_the_account_signed_out() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let ep = crate::Endpoints {
            microsoft: format!("http://{}", listener.local_addr().unwrap()),
            ..crate::Endpoints::live()
        };
        let (store, dir) = store();
        store.add(&account("a"), &secrets("t", 0)).unwrap();
        let fixture = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                .unwrap();
            let mut reader = std::io::BufReader::new(&stream);
            let (_, length) = crate::tests::read_request(&mut reader);
            std::io::Read::read_exact(&mut reader, &mut vec![0; length]).unwrap();
            let body = r#"{"error":"invalid_grant"}"#;
            crate::tests::respond(&mut stream, body);
        });
        assert!(store.session(&ep, "fixture-id").is_err());
        fixture.join().unwrap();
        let secrets = store.selected().unwrap().1;
        assert!(
            secrets.sign_in_required,
            "the next start asks for a sign-in"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ms_tokens_debug_stays_hidden() {
        let tokens = MsTokens {
            access: "a".into(),
            refresh: "r".into(),
        };
        assert_eq!(format!("{tokens:?}"), "MsTokens(<hidden>)");
    }
}
