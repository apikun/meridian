//! The Microsoft sign-in the engine's title screen drives (`sunrise_platform::signin`),
//! backed by `meridian-login`: the device-code flow runs on its own thread, the finished
//! account lands in the phone's store (`<home>/accounts.json`, its tokens beside it in
//! owner-only files), and the session JSON answers the title's poll, the same hand-over the
//! launch-time session file makes (docs/meridian.md, "Sign-in"). The browser and the clipboard
//! are the Java side's (`MeridianActivity.openLink`, `copyText`).
use meridian_login::{
    Endpoints, Store, client_id, device_code, finish_sign_in_with_progress, wait_for_sign_in,
};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use sunrise_platform::signin::{Provider, State};

pub(crate) static SIGN_IN: MeridianSignIn = MeridianSignIn::new();

/// The configured Azure app, asked once: a build without one cannot sign in
/// (docs/microsoft-account.md, "What a maintainer registers").
static CLIENT_ID: OnceLock<Option<String>> = OnceLock::new();

fn configured_client_id() -> Option<&'static str> {
    CLIENT_ID.get_or_init(client_id).as_deref()
}

/// The game home the shell set (`SUNRISE_HOME`), where the account store lives.
fn home() -> Option<PathBuf> {
    std::env::var("SUNRISE_HOME")
        .ok()
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
}

struct Inner {
    state: State,
    /// The finished session JSON, answerable until the next `start`.
    session: Option<String>,
    /// The stored account that plays, as its name; empty when none does.
    account: String,
}

pub(crate) struct MeridianSignIn {
    inner: Mutex<Inner>,
    /// The wait's generation: `start` and `cancel` raise it, and the worker's own copy is the
    /// `cancelled` answer, so a new sign-in stops the old wait without a channel.
    generation: AtomicU64,
}

impl MeridianSignIn {
    const fn new() -> Self {
        Self {
            inner: Mutex::new(Inner {
                state: State::Idle,
                session: None,
                account: String::new(),
            }),
            generation: AtomicU64::new(0),
        }
    }

    /// The stored account's name, into the state the page shows before any sign-in runs.
    pub(crate) fn remember_stored_account(&self) {
        let account = home()
            .map(|home| Store::new(&home).selected())
            .and_then(|selected| selected)
            .map(|(account, _)| account.name);
        if let Some(name) = account
            && let Ok(mut inner) = self.inner.lock()
        {
            inner.account = name;
        }
    }
}

/// The stored account, renewed quietly when its Minecraft token ran out: the session file the
/// engine reads once and deletes at once (`read_client_auth`'s rule, owner-only). `None` when
/// nothing can play — no stored account, no app registration, or a refresh Microsoft refused
/// (the store then marks the account for a fresh sign-in) — and the game starts offline as
/// before.
pub(crate) fn restore_session(home: &std::path::Path) -> Option<PathBuf> {
    let Some(id) = configured_client_id() else {
        eprintln!(
            "Meridian: this build has no Microsoft app registration; the game starts offline"
        );
        return None;
    };
    let store = Store::new(home);
    let session = match store.session(&Endpoints::live(), id) {
        Ok(session) => session,
        Err(error) => {
            eprintln!("Meridian: no stored account can play just now ({error})");
            return None;
        }
    };
    let path = home.join("tmp").join("session.json");
    if let Err(error) = write_private(&path, &session) {
        eprintln!("Meridian: could not write the session file: {error}");
        return None;
    }
    Some(path)
}

/// A file only its owner reads: the same rule the engine asks of session files
/// (`AuthSession::load` refuses a shared one on Unix).
fn write_private(path: &std::path::Path, text: &str) -> Result<(), String> {
    std::fs::write(path, text).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

impl sunrise_platform::signin::Provider for MeridianSignIn {
    fn available(&self) -> bool {
        configured_client_id().is_some()
    }

    fn account_label(&self) -> String {
        self.inner
            .lock()
            .map(|inner| inner.account.clone())
            .unwrap_or_default()
    }

    fn start(&self) {
        let mut inner = match self.inner.lock() {
            Ok(inner) => inner,
            Err(_) => return,
        };
        if matches!(
            inner.state,
            State::Asking | State::Code { .. } | State::SigningIn
        ) {
            return; // A wait is already on: it owns the page until it ends.
        }
        let Some(id) = configured_client_id().map(str::to_owned) else {
            inner.state = State::Failed {
                message: meridian_login::NOT_CONFIGURED.to_owned(),
            };
            return;
        };
        inner.state = State::Asking;
        inner.session = None;
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        // `SIGN_IN` is the static: the wait must stay `'static` for its own thread, and no
        // `&self` borrow of this call may escape into it.
        let cancelled = move || SIGN_IN.generation.load(Ordering::SeqCst) != generation;
        let spawned = std::thread::Builder::new()
            .name("Microsoft sign-in".into())
            .spawn(move || SIGN_IN.run(id.as_str(), cancelled));
        if spawned.is_err() {
            inner.state = State::Failed {
                message: "The sign-in worker could not start.".into(),
            };
        }
    }

    fn cancel(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
    }

    fn state(&self) -> State {
        self.inner
            .lock()
            .map(|inner| inner.state.clone())
            .unwrap_or(State::Idle)
    }

    fn session(&self) -> Option<String> {
        self.inner
            .lock()
            .ok()
            .and_then(|inner| inner.session.clone())
    }

    fn open_browser(&self, url: &str) -> bool {
        super::activity::open_link(url)
    }

    fn copy_code(&self, code: &str) {
        super::activity::copy_text(code);
    }
}

impl MeridianSignIn {
    /// The flow, on its own thread: the code, the wait, the trade for a Minecraft session, the
    /// store. Every end but `Done` is a `Failed` the page shows as it is.
    fn run(&self, id: &str, cancelled: impl Fn() -> bool) {
        let ep = Endpoints::live();
        let set = |state: State| {
            if let Ok(mut inner) = self.inner.lock() {
                inner.state = state;
            }
        };
        let code = match device_code(&ep, id) {
            Ok(code) => code,
            Err(message) => {
                set(State::Failed { message });
                return;
            }
        };
        set(State::Code {
            code: code.user_code.clone(),
            url: code.verification_uri.clone(),
        });
        let tokens = match wait_for_sign_in(&ep, id, &code, &cancelled) {
            Ok(tokens) => tokens,
            Err(message) => {
                set(State::Failed { message });
                return;
            }
        };
        set(State::SigningIn);
        let (account, secrets) = match finish_sign_in_with_progress(&ep, tokens, &|_| {}) {
            Ok(parts) => parts,
            Err(message) => {
                set(State::Failed { message });
                return;
            }
        };
        let session = match meridian_login::game_session(&account, &secrets) {
            Ok(session) => session,
            Err(message) => {
                set(State::Failed { message });
                return;
            }
        };
        let kept = home()
            .ok_or_else(|| "the phone gave no data folder".to_owned())
            .and_then(|home| Store::new(&home).add(&account, &secrets));
        if let Ok(mut inner) = self.inner.lock() {
            inner.account = account.name;
            inner.session = Some(session);
            inner.state = match kept {
                Ok(()) => State::Done,
                Err(error) => State::Failed {
                    message: format!(
                        "Signed in, but the phone could not keep the account: {error}"
                    ),
                },
            };
        }
    }
}

/// The title screen's row that opens the sign-in page (`sunrise_hooks::title`).
struct SignInButton;

impl sunrise_platform::title::Button for SignInButton {
    fn label(&self) -> &'static str {
        "sunrise.meridian.signin.button"
    }

    fn shown(&self, _title: &sunrise_platform::title::Title) -> bool {
        SIGN_IN.available()
    }

    fn opens(&self) -> sunrise_platform::title::Opens {
        sunrise_platform::title::Opens::SignIn
    }
}

/// The page's text (`en_us`; the engine loads it as part of its own lang files).
static LANG: &sunrise_platform::lang::Files =
    &[("en_us", include_str!("../assets/lang/en_us.json"))];

/// Registers the sign-in pieces with the engine, before it starts: the provider, the title
/// button that opens its page, and the page's text. Panics are fine here: nothing has started
/// yet, and Android reports them through logcat.
pub(crate) fn register() {
    SIGN_IN.remember_stored_account();
    if let Err(error) = sunrise_platform::signin::register(&SIGN_IN) {
        eprintln!("Meridian: the sign-in provider did not register: {error}");
    }
    if let Err(error) = sunrise_platform::title::register(&SignInButton) {
        eprintln!("Meridian: the sign-in title button did not register: {error}");
    }
    if let Err(error) = sunrise_platform::lang::register(LANG) {
        eprintln!("Meridian: the sign-in lang file did not register: {error}");
    }
}
