//! Signing one of a Mac's accounts in from the phone (the main repo's SignInElsewhere.tsx and
//! AccountDevices.tsx, `api::ACCOUNT_SIGN_IN`): the Mac runs the account's own sign-in out of
//! sight (its signinrun.rs) and answers with the provider's page, which opens in the phone's
//! browser, and a code to enter there or a box for the one the page gives, which goes back to the
//! Mac. The sign-in is made and kept on the Mac; nothing of it comes here. Each Mac's accounts, and
//! how each stands there, come with its usage in its feed (`Usage::signed_in_as`, `signed_in`).

use codealong_peer::api::{self, params};
use codealong_peer::client::Device;
use codealong_peer::feed::Replica;
use codealong_peer::model::{Harness, Usage};

use crate::{mac_name, older_mac, Core, CoreError};

/// How long a sign-in's answer is waited for: its page coming out, or its taking a code (the Mac
/// answers within 15 seconds, actions/device.rs `SIGN_IN_HERE`).
const SIGN_IN_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

/// One of a Mac's accounts, as the phone's list of that Mac shows it (the Mac's AccountDevices.tsx).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct MacAccount {
    /// Its name on that Mac, which a sign-in asks for it by.
    pub name: String,
    /// Its harness, as people say it: "Claude Code".
    pub harness: String,
    /// Its harness and plan, as its card on the Mac says them: "Claude Code · Max".
    pub kind: String,
    /// How it stands there, in a few words (deviceAccounts.ts `thereWords`, `signedInWords`):
    /// "Signed in as ada@example.com", "Not signed in"; none where its usage can't tell.
    pub says: Option<String>,
    /// It wants signing in there.
    pub signed_out: bool,
    /// Sign in… is offered for it: it wants signing in, and its harness signs in for another
    /// device (`Adapter::remote_sign_in`: Claude Code and Codex).
    pub signs_in: bool,
}

/// A Mac's accounts, in its own order (`Replica::usage`).
pub(crate) fn accounts_of(replica: &Replica) -> Vec<MacAccount> {
    replica.usage.iter().map(account_of).collect()
}

pub(crate) fn account_of(u: &Usage) -> MacAccount {
    let kind = [Some(u.harness.word().to_string()), u.plan.clone().filter(|p| !p.trim().is_empty())].into_iter().flatten().collect::<Vec<_>>().join(" · ");
    let who = u.signed_in_as.as_ref().and_then(|w| w.email.clone().or_else(|| w.organization_name.clone()));
    let signed = u.signed_in();
    let says = match signed {
        Some(true) => Some(who.map_or_else(|| "Signed in".to_string(), |w| format!("Signed in as {w}"))),
        Some(false) => Some(who.map_or_else(|| "Not signed in".to_string(), |w| format!("Not signed in, last as {w}"))),
        None => None,
    };
    let signed_out = signed == Some(false);
    MacAccount { name: u.account.clone(), harness: u.harness.word().to_string(), kind, says, signed_out, signs_in: signed_out && signs_in_elsewhere(u.harness) }
}

/// Whether a harness's accounts sign in for another device (the Mac's harness caps
/// `signsInElsewhere`).
pub(crate) fn signs_in_elsewhere(h: Harness) -> bool {
    matches!(h, Harness::Claude | Harness::Codex)
}

/// Why `d`'s accounts can't be signed in from here now, where they can't (the Mac's
/// AccountDevices.tsx `signInBlocked`): it's away, or it doesn't let its linked devices act. A Mac
/// from before 2026-12-04 refuses the request as one it doesn't know, which says to update it
/// (`older_mac`): its version doesn't tell, since a build of main says the last release's.
pub(crate) fn sign_in_blocked(d: &Device) -> Option<String> {
    if !d.online {
        return Some(format!("{} is away.", d.name));
    }
    if !d.remote_control {
        return Some(format!("{} doesn\u{2019}t let its linked devices act there: turn on \u{201c}Let my linked devices act on sessions here\u{201d} in its Settings \u{203a} Devices.", d.name));
    }
    None
}

/// Where a sign-in on a Mac stands (`api::SignInState`).
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignInStep {
    /// Its harness hasn't given its page yet: ask again.
    Starting,
    /// The page is out: it waits for you to sign in there (and hand back its code).
    Waiting,
    /// The code went in, and its harness is signing in with it.
    SigningIn,
    Done,
    Failed,
}

impl From<api::SignInState> for SignInStep {
    fn from(s: api::SignInState) -> Self {
        match s {
            api::SignInState::Starting => SignInStep::Starting,
            api::SignInState::Waiting => SignInStep::Waiting,
            api::SignInState::SigningIn => SignInStep::SigningIn,
            api::SignInState::Done => SignInStep::Done,
            api::SignInState::Failed => SignInStep::Failed,
        }
    }
}

/// A sign-in running on a Mac for you here (`api::SignInRun`).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct SignInRun {
    pub id: String,
    pub account: String,
    pub step: SignInStep,
    /// The provider's page to sign in on; empty until its harness gives it.
    pub url: String,
    /// A code to enter on that page (Codex's device code).
    pub code: Option<String>,
    /// The page gives a code to hand back (Claude Code's).
    pub paste: bool,
    /// Why it failed, or its harness's last words (asking for the code again, say), in a sentence.
    pub said: Option<String>,
}

impl From<api::SignInRun> for SignInRun {
    fn from(r: api::SignInRun) -> Self {
        SignInRun { id: r.id, account: r.account, step: r.state.into(), url: r.url, code: r.code, paste: r.paste, said: r.said }
    }
}

impl Core {
    /// Asks `device` for a sign-in request and reads its answer, saying what a Mac that doesn't
    /// know it means.
    fn sign_in_ask(&self, device: &str, method: &str, params: serde_json::Value) -> Result<SignInRun, CoreError> {
        let said = self.client.ask(device, method, params, SIGN_IN_WAIT).map_err(|e| CoreError::Failed(older_mac(e, &self.client, device, "sign its accounts in from here")))?;
        let run: api::SignInRun = serde_json::from_value(said).map_err(|e| CoreError::Failed(format!("{}\u{2019}s answer didn't read: {e}", mac_name(&self.client, device))))?;
        Ok(run.into())
    }
}

#[uniffi::export]
impl Core {
    /// Starts signing `account` in on `device`, stopping one already running for it there, and
    /// answers once its page is out, or with `Starting` to ask again (`sign_in_state`). Whoever
    /// signs in on the page is who the account is then, so the Mac takes it only with remote
    /// control on.
    pub fn sign_in(&self, device: String, account: String) -> Result<SignInRun, CoreError> {
        let p = serde_json::to_value(params::AccountSignIn { account }).unwrap_or_default();
        self.sign_in_ask(&device, api::ACCOUNT_SIGN_IN, p)
    }

    /// Hands the sign-in `id` on `device` the code its page gave you, answering once its harness
    /// has taken it or turned it down.
    pub fn sign_in_code(&self, device: String, id: String, code: String) -> Result<SignInRun, CoreError> {
        let p = serde_json::to_value(params::SignInStep { id, code: code.trim().to_string() }).unwrap_or_default();
        self.sign_in_ask(&device, api::ACCOUNT_SIGN_IN_CODE, p)
    }

    /// Where the sign-in `id` on `device` stands.
    pub fn sign_in_state(&self, device: String, id: String) -> Result<SignInRun, CoreError> {
        let p = serde_json::to_value(params::SignInStep { id, code: String::new() }).unwrap_or_default();
        self.sign_in_ask(&device, api::ACCOUNT_SIGN_IN_STATE, p)
    }

    /// Stops the sign-in `id` on `device`, which isn't done: one closed here before it's done, so
    /// it doesn't wait there for a code.
    pub fn sign_in_cancel(&self, device: String, id: String) -> Result<(), CoreError> {
        let p = serde_json::to_value(params::SignInStep { id, code: String::new() }).unwrap_or_default();
        self.client.ask(&device, api::ACCOUNT_SIGN_IN_CANCEL, p, SIGN_IN_WAIT).map(|_| ()).map_err(CoreError::Failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use codealong_peer::model::{Meter, Severity, SignedInAs};

    fn usage(account: &str, harness: Harness) -> Usage {
        Usage { account: account.into(), harness, plan: None, meters: Vec::new(), as_of: None, error: None, needs_sign_in: false, loading: false, no_limits: false, preferred: false, rate_limited: false, extra_usable: None, signed_in_as: None }
    }

    #[test]
    fn a_macs_accounts_say_how_each_stands_and_which_sign_in_from_here() {
        let who = SignedInAs { email: Some("ada@example.com".into()), ..SignedInAs::default() };
        let meter = Meter { key: "week".into(), label: "Week".into(), window: "Weekly".into(), percent: 10.0, resets_at: None, severity: Severity::Normal, model: None };
        let signed = Usage { plan: Some("Max".into()), signed_in_as: Some(who.clone()), ..usage("work", Harness::Claude) };
        assert_eq!(account_of(&signed), MacAccount { name: "work".into(), harness: "Claude Code".into(), kind: "Claude Code \u{b7} Max".into(), says: Some("Signed in as ada@example.com".into()), signed_out: false, signs_in: false });
        // Numbers come only with a sign-in.
        assert_eq!(account_of(&Usage { meters: vec![meter], ..usage("codex", Harness::Codex) }).says.as_deref(), Some("Signed in"));
        // One that wants signing in is offered it where its harness signs in for another device.
        let out = account_of(&Usage { needs_sign_in: true, signed_in_as: Some(who), ..usage("work", Harness::Claude) });
        assert_eq!((out.says.as_deref(), out.signed_out, out.signs_in), (Some("Not signed in, last as ada@example.com"), true, true));
        assert!(account_of(&Usage { needs_sign_in: true, ..usage("codex", Harness::Codex) }).signs_in);
        let cursor = account_of(&Usage { needs_sign_in: true, ..usage("cursor", Harness::Cursor) });
        assert!(cursor.signed_out && !cursor.signs_in);
        // Still reading, or a harness with no limits to read: it doesn't say.
        assert_eq!(account_of(&Usage { loading: true, ..usage("work", Harness::Claude) }).says, None);
    }

    #[test]
    fn a_mac_signs_in_from_here_only_while_it_can() {
        let mac = |online: bool, remote_control: bool, app: &str| Device { key: "k".into(), short: "k".into(), name: "Studio".into(), online, since: None, last_seen: None, remote_control, app: app.into(), loading: false, linked_back: true };
        assert_eq!(sign_in_blocked(&mac(true, true, "0.42.0")), None);
        assert_eq!(sign_in_blocked(&mac(false, true, "0.42.0")).as_deref(), Some("Studio is away."));
        assert!(sign_in_blocked(&mac(true, false, "0.42.0")).unwrap().contains("Let my linked devices act"));
    }

    #[test]
    fn a_run_reads_as_the_mac_answers_it() {
        let r: api::SignInRun = serde_json::from_value(serde_json::json!({ "id": "si-1", "account": "codex", "state": "waiting", "url": "https://auth.example.com/device", "code": "ABCD-1234", "paste": false })).unwrap();
        assert_eq!(SignInRun::from(r), SignInRun { id: "si-1".into(), account: "codex".into(), step: SignInStep::Waiting, url: "https://auth.example.com/device".into(), code: Some("ABCD-1234".into()), paste: false, said: None });
        let r: api::SignInRun = serde_json::from_value(serde_json::json!({ "id": "si-2", "account": "work", "state": "signing-in", "paste": true })).unwrap();
        assert_eq!(SignInRun::from(r).step, SignInStep::SigningIn);
    }
}
