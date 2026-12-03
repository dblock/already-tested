//! Optional claim signatures, checked against the PR author's GitHub keys.
//!
//! Signing reuses Git's commit-signing configuration. A signature is a hidden
//! comment immediately after the canonical claim it signs, so verifiers that
//! predate signatures still match the claim itself.

use crate::{Error, Result, fail};
use base64::{Engine, engine::general_purpose::STANDARD};
use regex::Regex;
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

pub const SIGNATURE_PREFIX: &str = "<!-- already-tested:signature ";
const NAMESPACE: &str = "already-tested";
const MAX_SIGNATURES: usize = 8;
const MAX_SIGNATURE_BYTES: usize = 16 * 1024;
const MAX_PAGES: usize = 10;
const PAGE_SIZE: usize = 100;

/// Signature formats, named as in Git's `gpg.format`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    OpenPgp,
    Ssh,
}

impl Format {
    pub fn name(self) -> &'static str {
        match self {
            Self::OpenPgp => "openpgp",
            Self::Ssh => "ssh",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::OpenPgp => "GPG",
            Self::Ssh => "SSH",
        }
    }
}

/// A detached signature over the exact bytes of a canonical claim.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signature {
    pub format: Format,
    pub bytes: Vec<u8>,
}

impl Signature {
    /// The hidden comment that follows the signed claim.
    pub fn comment(&self) -> String {
        let value = serde_json::json!({
            "format": self.format.name(),
            "signature": STANDARD.encode(&self.bytes),
        });
        format!("{SIGNATURE_PREFIX}{value} -->")
    }

    /// The key the signature names, such as `GPG key 75BF031B7C94E183`, read
    /// from the signature itself. Only verification shows whose key it is.
    pub fn signer(&self) -> String {
        let key = match self.format {
            Format::OpenPgp => {
                use pgp::composed::{Deserializable, DetachedSignature};
                DetachedSignature::from_bytes(&self.bytes[..])
                    .ok()
                    .and_then(|signature| {
                        let config = &signature.signature;
                        config
                            .issuer_key_id()
                            .first()
                            .map(ToString::to_string)
                            .or_else(|| {
                                config.issuer_fingerprint().first().map(ToString::to_string)
                            })
                    })
                    .map(|key| key.to_ascii_uppercase())
            }
            Format::Ssh => {
                ssh_key::SshSig::from_pem(ssh_armor(&self.bytes))
                    .ok()
                    .map(|signature| {
                        signature
                            .public_key()
                            .fingerprint(ssh_key::HashAlg::Sha256)
                            .to_string()
                    })
            }
        };
        match key {
            Some(key) => format!("{} key {key}", self.format.label()),
            None => format!("{} key", self.format.label()),
        }
    }
}

/// Signatures attached directly after occurrences of `claim`. `None` marks an
/// attached signature comment that is malformed or uses an unknown format.
pub fn signatures(body: &str, claim: &str) -> Vec<Option<Signature>> {
    let mut found = Vec::new();
    for (offset, _) in body.match_indices(claim) {
        let Some(part) = body[offset + claim.len()..].strip_prefix(SIGNATURE_PREFIX) else {
            continue;
        };
        let signature = parse(part);
        if !found.contains(&signature) {
            found.push(signature);
        }
        if found.len() == MAX_SIGNATURES {
            break;
        }
    }
    found
}

fn parse(part: &str) -> Option<Signature> {
    let mut values = serde_json::Deserializer::from_str(part).into_iter::<serde_json::Value>();
    let value = values.next()?.ok()?;
    if !part[values.byte_offset()..].starts_with(" -->") {
        return None;
    }
    let format = match value["format"].as_str()? {
        "openpgp" => Format::OpenPgp,
        "ssh" => Format::Ssh,
        _ => return None,
    };
    let encoded = value["signature"].as_str()?;
    if encoded.len() > MAX_SIGNATURE_BYTES * 2 {
        return None;
    }
    let bytes = STANDARD.decode(encoded).ok().filter(|b| !b.is_empty())?;
    Some(Signature { format, bytes })
}

pub(crate) fn run(command: &mut Command, input: &[u8]) -> Result<Output> {
    let program = command.get_program().to_string_lossy().into_owned();
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| Error(format!("Could not run {program}: {error}.")))?;
    let mut stdin = child.stdin.take().unwrap();
    std::thread::scope(|scope| {
        scope.spawn(move || {
            let _ = stdin.write_all(input);
        });
        Ok(child.wait_with_output()?)
    })
}

pub(crate) fn last_error(output: &Output) -> String {
    let text = String::from_utf8_lossy(&output.stderr);
    let line = text
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with("[GNUPG:]"))
        .unwrap_or("no error output");
    line.trim_end_matches('.').to_owned()
}

fn config(cwd: &Path, args: &[&str]) -> Result<Option<String>> {
    let output = run(
        Command::new("git")
            .arg("config")
            .args(args)
            .current_dir(cwd),
        &[],
    )?;
    match output.status.code() {
        Some(0) => Ok(Some(
            String::from_utf8_lossy(&output.stdout)
                .trim_end_matches(['\r', '\n'])
                .to_owned(),
        )),
        Some(1) => Ok(None),
        _ => fail(format!("Git command failed: {}.", last_error(&output))),
    }
}

/// Whether to sign: `flag` (`--sign`/`--no-sign`), then Git's
/// `already-tested.sign`, then `commit.gpgsign`, otherwise no.
pub fn signing_requested(cwd: &Path, flag: Option<bool>) -> Result<bool> {
    if let Some(flag) = flag {
        return Ok(flag);
    }
    for key in ["already-tested.sign", "commit.gpgsign"] {
        if let Some(value) = config(cwd, &["--type=bool", "--get", key])? {
            return Ok(value == "true");
        }
    }
    Ok(false)
}

/// Sign `claim` with the same key and format Git uses to sign commits.
pub fn sign(cwd: &Path, claim: &str) -> Result<Signature> {
    let key = config(cwd, &["--get", "user.signingkey"])?.filter(|key| !key.is_empty());
    match config(cwd, &["--get", "gpg.format"])?.as_deref() {
        None | Some("openpgp") => sign_openpgp(cwd, claim, key),
        Some("ssh") => sign_ssh(cwd, claim, key),
        Some(other) => fail(format!(
            "Claims cannot be signed with gpg.format {other}; use openpgp or ssh."
        )),
    }
}

fn sign_openpgp(cwd: &Path, claim: &str, key: Option<String>) -> Result<Signature> {
    let program = match config(cwd, &["--get", "gpg.openpgp.program"])? {
        Some(program) => program,
        None => config(cwd, &["--get", "gpg.program"])?.unwrap_or_else(|| "gpg".into()),
    };
    let user = match key {
        Some(key) => key,
        None => {
            // Like Git, fall back to the committer identity without its date.
            let output = run(
                Command::new("git")
                    .args(["var", "GIT_COMMITTER_IDENT"])
                    .current_dir(cwd),
                &[],
            )?;
            let ident = String::from_utf8_lossy(&output.stdout);
            match ident.trim_end().rsplitn(3, ' ').nth(2) {
                Some(user) if output.status.success() => user.to_owned(),
                _ => return fail("Set user.signingkey to sign claims."),
            }
        }
    };
    let output = run(
        Command::new(program)
            .args(["--status-fd=2", "--detach-sign", "--local-user", &user])
            .current_dir(cwd),
        claim.as_bytes(),
    )?;
    if !output.status.success()
        || output.stdout.is_empty()
        || !String::from_utf8_lossy(&output.stderr).contains("[GNUPG:] SIG_CREATED ")
    {
        return fail(format!(
            "Could not sign the claim with GPG: {}.",
            last_error(&output)
        ));
    }
    Ok(Signature {
        format: Format::OpenPgp,
        bytes: output.stdout,
    })
}

fn home_path(value: &str) -> PathBuf {
    if let Some(rest) = value.strip_prefix("~/")
        && let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))
    {
        return Path::new(&home).join(rest);
    }
    PathBuf::from(value)
}

fn sign_ssh(cwd: &Path, claim: &str, key: Option<String>) -> Result<Signature> {
    let key = key.ok_or_else(|| {
        Error("Set user.signingkey to an SSH key to sign claims with gpg.format ssh.".into())
    })?;
    let program =
        config(cwd, &["--get", "gpg.ssh.program"])?.unwrap_or_else(|| "ssh-keygen".into());
    let directory = tempfile::tempdir()?;
    let literal = key.strip_prefix("key::").map(str::to_owned).or_else(|| {
        ["ssh-", "ecdsa-", "sk-"]
            .iter()
            .any(|prefix| key.starts_with(prefix))
            .then(|| key.clone())
    });
    let mut command = Command::new(program);
    command
        .args(["-Y", "sign", "-n", NAMESPACE, "-f"])
        .current_dir(cwd);
    if let Some(literal) = literal {
        // As Git does, a literal public key signs through ssh-agent.
        let path = directory.path().join("key.pub");
        std::fs::write(&path, format!("{literal}\n"))?;
        command.arg(path).arg("-U");
    } else {
        command.arg(home_path(&key));
    }
    let message = directory.path().join("claim");
    std::fs::write(&message, claim)?;
    let output = run(command.arg(&message), &[])?;
    let bytes = std::fs::read_to_string(directory.path().join("claim.sig"))
        .ok()
        .filter(|_| output.status.success())
        .and_then(|armored| ssh_dearmor(&armored));
    let Some(bytes) = bytes else {
        return fail(format!(
            "Could not sign the claim with SSH: {}.",
            last_error(&output)
        ));
    };
    Ok(Signature {
        format: Format::Ssh,
        bytes,
    })
}

fn ssh_dearmor(text: &str) -> Option<Vec<u8>> {
    let body = text
        .trim()
        .strip_prefix("-----BEGIN SSH SIGNATURE-----")?
        .strip_suffix("-----END SSH SIGNATURE-----")?;
    STANDARD
        .decode(body.split_whitespace().collect::<String>())
        .ok()
}

fn ssh_armor(bytes: &[u8]) -> String {
    let encoded = STANDARD.encode(bytes);
    let mut armored = String::from("-----BEGIN SSH SIGNATURE-----\n");
    for line in encoded.as_bytes().chunks(70) {
        armored.push_str(std::str::from_utf8(line).unwrap());
        armored.push('\n');
    }
    armored.push_str("-----END SSH SIGNATURE-----\n");
    armored
}

/// The outcome for a signed claim. Unsigned claims have no status.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Verified {
        login: String,
        format: Format,
        key: String,
    },
    Unverified {
        reason: String,
    },
}

impl Status {
    pub fn is_verified(&self) -> bool {
        matches!(self, Self::Verified { .. })
    }

    /// A one-line description for logs and annotations.
    pub fn describe(&self) -> String {
        let label = if self.is_verified() {
            "Verified"
        } else {
            "Unverified"
        };
        format!("{label}: {}", self.detail())
    }

    /// The signer for a Verified claim, or why it is Unverified.
    pub fn detail(&self) -> String {
        match self {
            Self::Verified { login, format, key } => {
                format!("Signed by @{login} with {} key {key}.", format.label())
            }
            Self::Unverified { reason } => reason.clone(),
        }
    }
}

struct GpgKey {
    key_id: String,
    raw_key: String,
    signing_ids: Vec<String>,
}

#[derive(Default)]
struct Keys {
    gpg: Vec<GpgKey>,
    ssh: Vec<String>,
}

/// Verifies signatures against one GitHub account's current signing keys,
/// fetching them at most once.
pub struct Verifier {
    api: String,
    token: Option<String>,
    login: String,
    keys: Option<std::result::Result<Keys, String>>,
}

pub(crate) fn quotable(value: &str) -> bool {
    !value.is_empty()
        && !value
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '"' | '\\'))
}

impl Verifier {
    /// `api` is the REST base URL, such as `https://api.github.com`.
    pub fn new(api: &str, token: Option<&str>, login: &str) -> Self {
        Self {
            api: api.trim_end_matches('/').to_owned(),
            token: token.filter(|t| !t.is_empty()).map(str::to_owned),
            login: login.to_owned(),
            keys: None,
        }
    }

    fn get(&self, path: &str) -> Result<Vec<serde_json::Value>> {
        let mut items = Vec::new();
        for page in 1..=MAX_PAGES {
            let mut config = format!(
                "url = \"{}/users/{}/{path}?per_page={PAGE_SIZE}&page={page}\"\n",
                self.api, self.login
            );
            config.push_str("header = \"Accept: application/vnd.github+json\"\n");
            config.push_str("header = \"X-GitHub-Api-Version: 2022-11-28\"\n");
            config.push_str("header = \"User-Agent: already-tested\"\n");
            if let Some(token) = &self.token {
                writeln!(config, "header = \"Authorization: Bearer {token}\"").unwrap();
            }
            let output = run(
                Command::new("curl").args([
                    "--silent",
                    "--show-error",
                    "--fail",
                    "--max-time",
                    "30",
                    "--config",
                    "-",
                ]),
                config.as_bytes(),
            )?;
            if !output.status.success() {
                return fail(format!(
                    "Could not fetch {path} for @{}: {}.",
                    self.login,
                    last_error(&output)
                ));
            }
            let values: Vec<serde_json::Value> =
                serde_json::from_slice(&output.stdout).map_err(|_| {
                    Error(format!(
                        "GitHub returned invalid {path} for @{}.",
                        self.login
                    ))
                })?;
            let count = values.len();
            items.extend(values);
            if count < PAGE_SIZE {
                return Ok(items);
            }
        }
        fail(format!("@{} has too many {path}.", self.login))
    }

    fn fetch(&self) -> Result<Keys> {
        let login = Regex::new(r"^[A-Za-z0-9](?:[A-Za-z0-9-]{0,38})$").unwrap();
        if !login.is_match(&self.login) {
            return fail(format!("@{} cannot have GitHub signing keys.", self.login));
        }
        if !quotable(&self.api) || self.token.as_deref().is_some_and(|t| !quotable(t)) {
            return fail("The GitHub API URL or token is invalid.");
        }
        let id = Regex::new(r"^[0-9A-F]{16}$").unwrap();
        let ssh = Regex::new(r"^[a-z0-9@.-]{1,64} [A-Za-z0-9+/]{1,16384}={0,3}$").unwrap();
        let mut keys = Keys::default();
        for value in self.get("gpg_keys")? {
            let (Some(key_id), Some(raw_key)) =
                (value["key_id"].as_str(), value["raw_key"].as_str())
            else {
                continue;
            };
            if value["revoked"] == true || expired(&value) || !id.is_match(key_id) {
                continue;
            }
            let mut signing_ids = Vec::new();
            if value["can_sign"] == true {
                signing_ids.push(key_id.to_owned());
            }
            for subkey in value["subkeys"].as_array().into_iter().flatten() {
                if let Some(sub) = subkey["key_id"].as_str()
                    && subkey["can_sign"] == true
                    && subkey["revoked"] != true
                    && !expired(subkey)
                    && id.is_match(sub)
                {
                    signing_ids.push(sub.to_owned());
                }
            }
            keys.gpg.push(GpgKey {
                key_id: key_id.to_owned(),
                raw_key: raw_key.to_owned(),
                signing_ids,
            });
        }
        for value in self.get("ssh_signing_keys")? {
            if let Some(key) = value["key"].as_str().map(str::trim)
                && ssh.is_match(key)
            {
                keys.ssh.push(key.to_owned());
            }
        }
        Ok(keys)
    }

    /// Verify the signatures attached to `claim`, accepting the first that
    /// matches one of the account's keys.
    pub fn verify(&mut self, claim: &str, signatures: &[Option<Signature>]) -> Status {
        let mut reason = "The signature is malformed.".to_owned();
        for signature in signatures.iter().flatten() {
            if self.keys.is_none() {
                self.keys = Some(self.fetch().map_err(|error| error.to_string()));
            }
            let keys = match self.keys.as_ref().unwrap() {
                Ok(keys) => keys,
                Err(error) => {
                    return Status::Unverified {
                        reason: error.clone(),
                    };
                }
            };
            let result = match signature.format {
                Format::OpenPgp => verify_openpgp(claim, &signature.bytes, &keys.gpg),
                Format::Ssh => verify_ssh(claim, &signature.bytes, &keys.ssh),
            };
            match result {
                Ok(Some(key)) => {
                    return Status::Verified {
                        login: self.login.clone(),
                        format: signature.format,
                        key,
                    };
                }
                Ok(None) => {
                    reason = format!(
                        "The signature does not match this claim or any {} signing key of @{}.",
                        signature.format.label(),
                        self.login
                    );
                }
                Err(error) => reason = error.to_string(),
            }
        }
        Status::Unverified { reason }
    }
}

/// Whether GitHub reports a key's expiration time as past. Invalid
/// times count as expired.
fn expired(key: &serde_json::Value) -> bool {
    match key["expires_at"].as_str() {
        None => false,
        Some(time) => chrono::DateTime::parse_from_rfc3339(time)
            .map_or(true, |time| time <= chrono::Utc::now()),
    }
}

fn verify_ssh(claim: &str, signature: &[u8], keys: &[String]) -> Result<Option<String>> {
    let Ok(signature) = ssh_key::SshSig::from_pem(ssh_armor(signature)) else {
        return Ok(None);
    };
    Ok(keys.iter().find_map(|key| {
        let key = ssh_key::PublicKey::from_openssh(key).ok()?;
        key.verify(NAMESPACE, claim.as_bytes(), &signature).ok()?;
        Some(key.fingerprint(ssh_key::HashAlg::Sha256).to_string())
    }))
}

fn verify_openpgp(claim: &str, signature: &[u8], keys: &[GpgKey]) -> Result<Option<String>> {
    use pgp::composed::{Deserializable, DetachedSignature, SignedPublicKey};
    use pgp::types::KeyDetails;
    let Ok(signature) = DetachedSignature::from_bytes(signature) else {
        return Ok(None);
    };
    let id = |key: &dyn KeyDetails| key.legacy_key_id().to_string().to_ascii_uppercase();
    for key in keys {
        let Ok((public, _)) = SignedPublicKey::from_string(&key.raw_key) else {
            continue;
        };
        let primary = id(&public.primary_key);
        if primary != key.key_id {
            continue;
        }
        if key.signing_ids.contains(&primary)
            && signature
                .verify(&public.primary_key, claim.as_bytes())
                .is_ok()
        {
            return Ok(Some(primary));
        }
        for subkey in &public.public_subkeys {
            let sub = id(&subkey.key);
            if key.signing_ids.contains(&sub)
                && subkey.verify_bindings(&public.primary_key).is_ok()
                && signature.verify(&subkey.key, claim.as_bytes()).is_ok()
            {
                return Ok(Some(sub));
            }
        }
    }
    Ok(None)
}
