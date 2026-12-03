//! Opaque files transported by claims, such as a list of tests to skip.
//!
//! A claim records only the file's digest, which its signature covers. The
//! file itself is a Git blob in the pull request's head repository, under
//! `refs/already-tested/<hex>`, so the claim never names a location.

use crate::signature::{last_error, quotable, run};
use crate::{Error, Result, fail, git};
use regex::Regex;
use sha2::{Digest, Sha256};
use std::path::Path;
use std::process::Command;

/// The largest payload, in bytes, that claims transport.
pub const MAX_BYTES: usize = 1024 * 1024;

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

/// The Git ref that holds the payload with `digest`.
pub fn ref_name(digest: &str) -> Result<String> {
    match digest.strip_prefix("sha256:").filter(|_| valid(digest)) {
        Some(hex) => Ok(format!("refs/already-tested/{hex}")),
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

/// Store `bytes` as a blob and push it to `refs/already-tested/<hex>` on
/// `remote`, returning its digest. Pushing an existing payload succeeds.
pub fn publish(cwd: &Path, bytes: &[u8], remote: &str) -> Result<String> {
    if bytes.len() > MAX_BYTES {
        return fail("The payload exceeds the 1 MiB limit.");
    }
    let digest = digest(bytes);
    let oid = String::from_utf8(git(cwd, &["hash-object", "-w", "--stdin"], None, bytes)?)
        .map_err(|_| Error("Git returned an invalid object ID.".into()))?;
    let refspec = format!("{}:{}", oid.trim(), ref_name(&digest)?);
    git(cwd, &["push", "--quiet", "--", remote, &refspec], None, &[])
        .map_err(|error| Error(format!("Could not push the payload to {remote}: {error}")))?;
    Ok(digest)
}

/// Fetch the payload with `digest` from `refs/already-tested/<hex>` in the
/// GitHub `repository` (`owner/name`), checking its size and digest.
pub fn fetch(api: &str, token: Option<&str>, repository: &str, digest: &str) -> Result<Vec<u8>> {
    let api = api.trim_end_matches('/');
    let reference = ref_name(digest)?;
    if !Regex::new(r"^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$")
        .unwrap()
        .is_match(repository)
    {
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
