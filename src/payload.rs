//! Opaque files transported by claims, such as a list of tests to skip.
//!
//! A claim records only the file's digest, which its signature covers. The
//! file itself is a Git blob in the pull request's head repository, under
//! `<prefix>/<hex>`, where the prefix defaults to [`DEFAULT_REF`] and the
//! CLI and the workflow configure it, so the claim never names a location.

use crate::signature::{last_error, quotable, run};
use crate::{Error, Result, fail, git};
use regex::Regex;
use sha2::{Digest, Sha256};
use std::path::Path;
use std::process::Command;

/// The largest payload, in bytes, that claims transport.
pub const MAX_BYTES: usize = 1024 * 1024;

/// The ref prefix that holds payloads unless configured otherwise.
pub const DEFAULT_REF: &str = "refs/already-tested";

/// Validate a payload ref prefix, ignoring trailing slashes. It must start
/// with `refs/`, must not be under `refs/heads/` or `refs/tags/`, and must be
/// a valid Git ref name made of ASCII letters, digits, `.`, `_`, `-`, and `/`.
pub fn prefix(value: &str) -> Result<String> {
    let value = value.trim_end_matches('/');
    if !value.starts_with("refs/") {
        return fail("The payload ref must start with refs/.");
    }
    if ["refs/heads", "refs/tags"]
        .iter()
        .any(|reserved| value == *reserved || value.starts_with(&format!("{reserved}/")))
    {
        return fail("The payload ref cannot be under refs/heads/ or refs/tags/.");
    }
    let valid = value
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-' | b'/'))
        && value.split('/').all(|component| {
            !component.is_empty()
                && !component.starts_with('.')
                && !component.ends_with('.')
                && !component.ends_with(".lock")
                && !component.contains("..")
        });
    if !valid {
        return fail("The payload ref is not a valid Git ref name.");
    }
    Ok(value.to_owned())
}

/// The digest of `bytes`, `sha256:<hex>`.
pub fn digest(bytes: &[u8]) -> String {
    let hex: String = Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("sha256:{hex}")
}

/// Whether `value` is a supported payload digest.
pub fn valid(value: &str) -> bool {
    value.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64
            && hex
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    })
}

/// The Git ref under `prefix` that holds the payload with `digest`.
pub fn ref_name(prefix: &str, digest: &str) -> Result<String> {
    let prefix = self::prefix(prefix)?;
    match digest.strip_prefix("sha256:").filter(|_| valid(digest)) {
        Some(hex) => Ok(format!("{prefix}/{hex}")),
        None => fail("The payload digest must be sha256: followed by 64 lowercase hex digits."),
    }
}

/// Read a payload file, enforcing the size limit.
pub fn read(path: &Path) -> Result<Vec<u8>> {
    use std::io::Read as _;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(|error| Error(format!("Cannot read payload {}: {error}.", path.display())))?
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_BYTES {
        return fail("The payload exceeds the 1 MiB limit.");
    }
    Ok(bytes)
}

/// The remote that `git push` uses for the current branch: its `pushRemote`,
/// `remote.pushDefault`, its upstream remote, or `origin`.
pub fn push_remote(cwd: &Path) -> Result<String> {
    let config = |key: &str| {
        git(cwd, &["config", "--get", key], None, &[])
            .ok()
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    };
    let branch = git(
        cwd,
        &["symbolic-ref", "--quiet", "--short", "HEAD"],
        None,
        &[],
    )
    .ok()
    .and_then(|bytes| String::from_utf8(bytes).ok())
    .map(|value| value.trim().to_owned());
    let remote = branch
        .as_ref()
        .and_then(|branch| config(&format!("branch.{branch}.pushRemote")))
        .or_else(|| config("remote.pushDefault"))
        .or_else(|| {
            branch
                .as_ref()
                .and_then(|branch| config(&format!("branch.{branch}.remote")))
        })
        .filter(|remote| remote != ".")
        .unwrap_or_else(|| "origin".into());
    Ok(remote)
}

/// Store `bytes` as a blob and push it to `<prefix>/<hex>` on `remote`,
/// returning its digest. Pushing an existing payload succeeds.
pub fn publish(cwd: &Path, bytes: &[u8], remote: &str, prefix: &str) -> Result<String> {
    if bytes.len() > MAX_BYTES {
        return fail("The payload exceeds the 1 MiB limit.");
    }
    let digest = digest(bytes);
    let oid = String::from_utf8(git(cwd, &["hash-object", "-w", "--stdin"], None, bytes)?)
        .map_err(|_| Error("Git returned an invalid object ID.".into()))?;
    let refspec = format!("{}:{}", oid.trim(), ref_name(prefix, &digest)?);
    git(cwd, &["push", "--quiet", "--", remote, &refspec], None, &[])
        .map_err(|error| Error(format!("Could not push the payload to {remote}: {error}")))?;
    Ok(digest)
}

/// Fetch the payload with `digest` from `<prefix>/<hex>` in the GitHub
/// `repository` (`owner/name`), checking its size and digest.
pub fn fetch(
    api: &str,
    token: Option<&str>,
    repository: &str,
    prefix: &str,
    digest: &str,
) -> Result<Vec<u8>> {
    let api = api.trim_end_matches('/');
    let reference = ref_name(prefix, digest)?;
    if !valid_repository(repository) {
        return fail("The PR head repository is missing or invalid.");
    }
    if !quotable(api) || token.is_some_and(|token| !quotable(token)) {
        return fail("The GitHub API URL or token is invalid.");
    }
    let get = |path: &str, accept: &str| -> Result<Vec<u8>> {
        let mut config = format!("url = \"{api}/repos/{repository}/{path}\"\n");
        config.push_str(&format!("header = \"Accept: {accept}\"\n"));
        config.push_str("header = \"X-GitHub-Api-Version: 2022-11-28\"\n");
        config.push_str("header = \"User-Agent: already-tested\"\n");
        if let Some(token) = token.filter(|token| !token.is_empty()) {
            config.push_str(&format!("header = \"Authorization: Bearer {token}\"\n"));
        }
        let output = run(
            Command::new("curl").args([
                "--silent",
                "--show-error",
                "--fail",
                "--max-time",
                "30",
                "--max-filesize",
                &(MAX_BYTES * 2).to_string(),
                "--config",
                "-",
            ]),
            config.as_bytes(),
        )?;
        if !output.status.success() {
            return fail(format!(
                "Could not fetch {reference} from {repository}: {}.",
                last_error(&output)
            ));
        }
        Ok(output.stdout)
    };
    let value: serde_json::Value = serde_json::from_slice(&get(
        &format!("git/ref/{}", reference.trim_start_matches("refs/")),
        "application/vnd.github+json",
    )?)
    .map_err(|_| Error(format!("GitHub returned an invalid {reference}.")))?;
    let oid = value
        .pointer("/object/sha")
        .and_then(|sha| sha.as_str())
        .filter(|sha| {
            crate::valid_commit(sha) && value.pointer("/object/type") == Some(&"blob".into())
        })
        .ok_or_else(|| Error(format!("{reference} in {repository} is not a blob.")))?;
    let bytes = get(
        &format!("git/blobs/{oid}"),
        "application/vnd.github.raw+json",
    )?;
    if bytes.len() > MAX_BYTES {
        return fail("The payload exceeds the 1 MiB limit.");
    }
    if self::digest(&bytes) != digest {
        return fail("The payload does not match the claim's digest.");
    }
    Ok(bytes)
}

/// Payload refs on a remote, split into those open pull requests still claim
/// and those `prune` deletes.
#[derive(Debug, Default)]
pub struct Pruned {
    /// Kept refs with the open pull requests whose claims carry them.
    pub kept: Vec<(String, Vec<u64>)>,
    /// Refs deleted, or that a dry run would delete.
    pub deleted: Vec<String>,
}

/// The GitHub `owner/name` of `remote`'s URL, if it is on GitHub.
pub fn github_repository(cwd: &Path, remote: &str) -> Option<String> {
    let url =
        String::from_utf8(git(cwd, &["remote", "get-url", "--", remote], None, &[]).ok()?).ok()?;
    Regex::new(r"github\.com[:/]([A-Za-z0-9_.-]+)/([A-Za-z0-9_.-]+?)(?:\.git)?/?$")
        .unwrap()
        .captures(url.trim())
        .map(|captures| format!("{}/{}", &captures[1], &captures[2]))
}

/// Validate a GitHub `owner/name`.
pub fn valid_repository(value: &str) -> bool {
    Regex::new(r"^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$")
        .unwrap()
        .is_match(value)
}

/// The payload digests carried by claims in `body`.
pub fn claimed(body: &str) -> Vec<String> {
    let pattern = format!(r"{}(\{{[^\n]*?\}}) -->", regex::escape(crate::PREFIX));
    Regex::new(&pattern)
        .unwrap()
        .captures_iter(body)
        .filter_map(|captures| serde_json::from_str::<serde_json::Value>(&captures[1]).ok())
        .filter_map(|claim| claim["payload"].as_str().map(str::to_owned))
        .filter(|digest| valid(digest))
        .collect()
}

/// Delete payload refs under `prefix` on `remote` that no claim in an open
/// pull request of `repository` carries, reading pull requests with `gh`.
/// When anything fails before deleting, nothing is deleted.
pub fn prune(
    cwd: &Path,
    remote: &str,
    prefix: &str,
    repository: &str,
    dry_run: bool,
) -> Result<Pruned> {
    let prefix = self::prefix(prefix)?;
    if !valid_repository(repository) {
        return fail("The repository must be owner/name.");
    }
    let listing = git(
        cwd,
        &["ls-remote", "--refs", "--", remote, &format!("{prefix}/*")],
        None,
        &[],
    )
    .map_err(|error| Error(format!("Could not list payload refs on {remote}: {error}")))?;
    let refs: Vec<String> = String::from_utf8_lossy(&listing)
        .lines()
        .filter_map(|line| line.split_once('\t').map(|(_, name)| name.to_owned()))
        .filter(|name| {
            name.strip_prefix(&format!("{prefix}/"))
                .is_some_and(|hex| valid(&format!("sha256:{hex}")))
        })
        .collect();
    let mut pruned = Pruned::default();
    if refs.is_empty() {
        return Ok(pruned);
    }
    let output = run(
        Command::new("gh").args([
            "api",
            "--paginate",
            &format!("repos/{repository}/pulls?state=open&per_page=100"),
            "--jq",
            r#".[] | [.number, (.body // "")] | @json"#,
        ]),
        &[],
    )
    .map_err(|error| {
        Error(format!(
            "{error} Install the GitHub CLI; nothing was deleted."
        ))
    })?;
    if !output.status.success() {
        return fail(format!(
            "Could not list open pull requests in {repository}: {}. Nothing was deleted.",
            last_error(&output)
        ));
    }
    let mut claims: Vec<(u64, String)> = Vec::new();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let (number, body): (u64, String) = serde_json::from_str(line).map_err(|_| {
            Error(format!(
                "gh returned an invalid pull request from {repository}. Nothing was deleted."
            ))
        })?;
        claims.extend(claimed(&body).into_iter().map(|digest| (number, digest)));
    }
    for name in refs {
        let digest = format!("sha256:{}", &name[prefix.len() + 1..]);
        let mut numbers: Vec<u64> = claims
            .iter()
            .filter(|(_, claimed)| *claimed == digest)
            .map(|(number, _)| *number)
            .collect();
        numbers.sort_unstable();
        numbers.dedup();
        if numbers.is_empty() {
            pruned.deleted.push(name);
        } else {
            pruned.kept.push((name, numbers));
        }
    }
    if !dry_run {
        for chunk in pruned.deleted.chunks(100) {
            let mut args = vec![
                "push".to_owned(),
                "--quiet".into(),
                "--".into(),
                remote.into(),
            ];
            args.extend(chunk.iter().map(|name| format!(":{name}")));
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            git(cwd, &args, None, &[]).map_err(|error| {
                Error(format!(
                    "Could not delete payload refs on {remote}: {error}"
                ))
            })?;
        }
    }
    Ok(pruned)
}
