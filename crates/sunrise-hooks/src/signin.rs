//! The sign-in a crate above the engine drives (docs/layers.md, "Platform registries"): the
//! engine's title screen shows the Microsoft sign-in page and reads the flow's state from the
//! registered provider, while the provider does the device-code requests and keeps the account
//! (MERIDIAN PORT; docs/microsoft-account.md). With none registered the title screen has no
//! sign-in page and stays as it is.
use crate::TooLate;
use crate::registry::Registry;

/// Where the flow stands, as the page shows it. The provider answers from its own thread's
/// progress; `Code` names the string the player types at `url` on any device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// Nothing runs yet.
    Idle,
    /// The code was asked for; the answer has not come back.
    Asking,
    /// The player approves at `url` with `code`; the provider polls until they finish.
    Code { code: String, url: String },
    /// The code was approved: the tokens are being traded for a Minecraft session.
    SigningIn,
    /// Signed in; [`Provider::session`] has the session JSON the engine reads.
    Done,
    /// Why the flow stopped. [`Provider::start`] begins again.
    Failed { message: String },
}

/// One provider. Every method is asked on the drawing thread and must answer without waiting on
/// the network; the provider keeps its worker's state behind a lock.
pub trait Provider: Sync {
    /// Whether this build can sign in at all (a build without an app registration cannot;
    /// docs/microsoft-account.md). The title screen only then shows its sign-in entry.
    fn available(&self) -> bool;
    /// The stored account that plays now, as its name, or empty when none does.
    fn account_label(&self) -> String;
    /// Begins the device-code flow (an ask that already runs stays as it is).
    fn start(&self);
    /// Stops a waiting flow (`Failed { "Sign-in cancelled." }`).
    fn cancel(&self);
    /// The flow's state now.
    fn state(&self) -> State;
    /// The session JSON (`name`, `uuid`, `access_token`, `user_type`, `xuid`) once `Done`.
    /// None before; it stays answerable until the next `start`.
    fn session(&self) -> Option<String>;
    /// The system browser on the verification page; false where no browser can open.
    fn open_browser(&self, url: &str) -> bool;
    /// Puts the user code on the system clipboard.
    fn copy_code(&self, code: &str);
}

static PROVIDER: Registry<dyn Provider> = Registry::new();

/// Registers the sign-in provider. Before the game starts, as [`crate::register`]; a second
/// provider is refused, so the page never has two owners.
pub fn register(provider: &'static dyn Provider) -> Result<(), TooLate> {
    // The bound of one is the whole rule: a second registration is refused whichever way the
    // bound says no (`registry::Beyond` is the crate's own, so both fold into `TooLate`).
    match PROVIDER.register_max(provider, 1) {
        Ok(()) => Ok(()),
        Err(_) => Err(TooLate),
    }
}

/// The engine's side. Only the engine calls it.
pub mod engine {
    /// The registered provider, if any, sealing the list on the first call.
    pub fn provider() -> Option<&'static dyn super::Provider> {
        super::PROVIDER.all().first().copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Yes;
    struct No;
    impl Provider for Yes {
        fn available(&self) -> bool {
            true
        }
        fn account_label(&self) -> String {
            "Steve".into()
        }
        fn start(&self) {}
        fn cancel(&self) {}
        fn state(&self) -> State {
            State::Idle
        }
        fn session(&self) -> Option<String> {
            None
        }
        fn open_browser(&self, _url: &str) -> bool {
            true
        }
        fn copy_code(&self, _code: &str) {}
    }
    impl Provider for No {
        fn available(&self) -> bool {
            !Yes.available()
        }
        fn account_label(&self) -> String {
            String::new()
        }
        fn start(&self) {}
        fn cancel(&self) {}
        fn state(&self) -> State {
            State::Idle
        }
        fn session(&self) -> Option<String> {
            None
        }
        fn open_browser(&self, _url: &str) -> bool {
            false
        }
        fn copy_code(&self, _code: &str) {}
    }

    #[test]
    fn one_provider_registers_and_a_second_is_refused() {
        register(&Yes).unwrap();
        assert!(engine::provider().is_some(), "the provider answers");
        assert_eq!(engine::provider().unwrap().account_label(), "Steve");
        assert!(register(&No).is_err(), "a second provider is refused");
    }
}
