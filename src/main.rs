use already_tested::payload;
use already_tested::signature::{self, Status, Verifier};
use already_tested::{
    Ci, Options, Verification, create_claim, head_commit, trim_js, valid_commit,
    verify_committed_claim, visit_matching_claims,
};
use std::collections::HashMap;
use std::env;
use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;

mod instructions;

const HELP: &str = "Usage: already-tested claim --workflow <path> [--ci <system>] [--check <identifier>] [--files <pattern> ...] [--payload <path> [--payload-ref <prefix>]] [--sign | --no-sign]
       already-tested verify --workflow <path> [--ci <system>] [--check <identifier>] [--files <pattern> ...] [--body-file <path>] [--json]
       already-tested ci [--ci <system>] [--workflow <path>] [--check <identifier>] [--files <pattern> ...] [--body-file <path>]
       already-tested prune [--remote <name>] [--payload-ref <prefix>] [--repository <owner/name>] [--dry-run]
       already-tested agent-instructions show
       already-tested agent-instructions update [--path <path>] [--force]

Run tests against committed source, then paste the generated expandable section into the PR description.
Verify reads a claim or PR description from stdin or --body-file and checks committed HEAD.

Options:
  --ci <system>         auto (default), github-actions, or azure-pipelines
  --workflow <path>      Tracked repository-relative .yml or .yaml pipeline file
  --check <identifier>   Check name or glob (default: * claims all work covered by the workflow gate)
  --files <pattern>      Git path pattern; repeat to select files (default: all tracked files)
  --summary <text>       Disclosure label (default: <check> - passed)
  --command <text>       Command already validated; recorded, never executed
  --environment <text>   Environment actually validated; recorded, never inferred
  --payload <path>      Push a file of at most 1 MiB as a Git blob to the push remote and record its digest
  --payload-ref <prefix> Push the payload under <prefix>/<sha256> instead of refs/already-tested
  --remote <name>       Remote to prune payload refs from (default: the push remote; prune only)
  --repository <owner/name> Repository whose open PRs keep payloads (default: upstream, else the remote; prune only)
  --dry-run             List the payload refs that prune would delete without deleting them (prune only)
  --raw                 Print only the canonical hidden claim, without display metadata
  --sign                Sign the claim with Git's commit-signing key and format
  --no-sign             Do not sign, overriding already-tested.sign and commit.gpgsign
  --body-file <path>     Read UTF-8 claim text from a file instead of stdin (verification only)
  --json                Print a machine-readable verdict or error (verify only)
  --path <path>         Repository-relative managed guide destination (instruction updates only)
  --force               Replace a locally edited managed guide (instruction updates only)
  --help                Show this help
  --version             Show the package version

Verify exit codes: 0 = match, 1 = no match, 2 = invalid input or verification error.
Automatic CI selection is GitHub Actions; pass --ci azure-pipelines for Azure.
Claims are signed when already-tested.sign, or otherwise commit.gpgsign, is true in Git config.
The ci command publishes the selected CI system's skip output.
";

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn code(value: &str) -> String {
    let longest = value.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest + 1);
    format!("{fence} {value} {fence}")
}

fn format_claim(
    claim: &str,
    signature: Option<&signature::Signature>,
    values: &HashMap<String, String>,
    cwd: &Path,
) -> Result<String> {
    let value: serde_json::Value = serde_json::from_str(
        claim
            .strip_prefix(already_tested::PREFIX)
            .unwrap()
            .strip_suffix(" -->")
            .unwrap(),
    )?;
    let workflow = value["workflow"].as_str().unwrap();
    let check = value["check"].as_str().unwrap();
    let hash = value["hash"]
        .as_str()
        .unwrap()
        .strip_prefix("sha256:")
        .unwrap();
    let default = if check == "*" {
        "All workflow checks - passed".to_owned()
    } else {
        format!("{check} - passed")
    };
    let summary = values
        .get("summary")
        .unwrap_or(&default)
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let mut lines = Vec::new();
    if let Some(command) = values.get("command") {
        lines.push(format!("- **Ran:** {}", code(command)));
    }
    if let Some(environment) = values.get("environment") {
        lines.push(format!("- **Environment:** {}", code(environment)));
    }
    lines.extend([
        format!("- **Workflow:** {}", code(workflow)),
        format!("- **Check:** {}", code(check)),
        format!("- **Commit:** {}", code(&head_commit(cwd)?)),
    ]);
    if let Some(payload) = value["payload"].as_str() {
        lines.push(format!("- **Payload:** {}", code(payload)));
    }
    if let Some(signature) = signature {
        lines.push(format!("- **Signature:** {}", code(&signature.signer())));
    }
    lines.push(format!(
        "- **Content SHA-256:** {} {claim}{}",
        code(hash),
        signature
            .map(signature::Signature::comment)
            .unwrap_or_default()
    ));
    Ok(format!(
        "<details>\n<summary>{summary}</summary>\n\n{}\n\n</details>",
        lines.join("\n")
    ))
}

struct ActionReport {
    options: Options,
    verification: Verification,
    signature: Option<Status>,
    /// Why a matching claim cannot skip CI when signatures are required.
    rejected: Option<String>,
    /// The PR head repository, which holds payloads.
    head: Option<String>,
    /// The fetched payload's path and ref, or why it could not be fetched.
    payload: Option<std::result::Result<(std::path::PathBuf, String), String>>,
}

impl ActionReport {
    /// The accepted matching claim's payload digest, if any.
    fn digest(&self) -> Option<&str> {
        match &self.verification {
            Verification::Matched {
                payload: Some(payload),
                ..
            } if self.rejected.is_none() => Some(payload),
            _ => None,
        }
    }

    fn skip(&self) -> bool {
        matches!(
            self.verification,
            Verification::Matched { payload: None, .. }
        ) && self.rejected.is_none()
    }
}

fn require_signature() -> Result<bool> {
    match env::var("INPUT_REQUIRE_SIGNATURE")
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "" | "false" => Ok(false),
        "true" => Ok(true),
        _ => Err("require-signature must be true or false.".into()),
    }
}

/// Rejects claim-generation options, which no CI adapter accepts.
fn reject_claim_options(values: &HashMap<String, String>) -> Result<()> {
    for name in [
        "raw",
        "summary",
        "command",
        "environment",
        "json",
        "sign",
        "no-sign",
        "payload",
        "payload-ref",
    ] {
        if values.contains_key(name) {
            return Err(format!("--{name} is not valid for ci.").into());
        }
    }
    Ok(())
}

/// Selects the check and files from `--check` and `--files`, or else the `INPUT_CHECK` and newline-separated `INPUT_FILES` inputs.
fn ci_scope(values: &HashMap<String, String>, files: Vec<String>) -> (String, Vec<String>) {
    let check = values.get("check").cloned().unwrap_or_else(|| {
        let check = env::var("INPUT_CHECK").unwrap_or_default();
        if check.is_empty() { "*".into() } else { check }
    });
    let files = if files.is_empty() {
        env::var("INPUT_FILES")
            .unwrap_or_default()
            .split('\n')
            .map(trim_js)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect()
    } else {
        files
    };
    (check, files)
}

fn action_verdict(
    values: &HashMap<String, String>,
    files: Vec<String>,
) -> Result<Option<ActionReport>> {
    reject_claim_options(values)?;
    if env::var("GITHUB_EVENT_NAME").as_deref() != Ok("pull_request") {
        return Ok(None);
    }
    let event: serde_json::Value = serde_json::from_slice(&fs::read(
        env::var_os("GITHUB_EVENT_PATH").ok_or("GITHUB_EVENT_PATH is missing.")?,
    )?)?;
    let source = env::var("GITHUB_SHA")
        .ok()
        .filter(|s| valid_commit(s))
        .ok_or("The queued source commit ID is missing or invalid.")?;
    let workflow_ref = env::var("GITHUB_WORKFLOW_SHA")
        .ok()
        .filter(|s| valid_commit(s))
        .ok_or("The executing workflow commit ID is missing or invalid.")?;
    let workflow = env::var("GITHUB_WORKFLOW_REF").unwrap_or_default();
    let captures = regex::Regex::new(r"^[^/]+/[^/]+/(.+?)@refs/").unwrap();
    let workflow = captures
        .captures(&workflow)
        .and_then(|c| c.get(1))
        .ok_or("workflow must be a file under .github/workflows/ ending in .yml or .yaml.")?;
    if let Some(expected) = values.get("workflow")
        && expected != workflow.as_str()
    {
        return Err("--workflow does not match the executing GitHub Actions workflow.".into());
    }
    let (check, files) = ci_scope(values, files);
    let mut options = Options::new(
        env::var_os("GITHUB_WORKSPACE")
            .map(std::path::PathBuf::from)
            .unwrap_or(env::current_dir()?),
        workflow.as_str(),
        check,
    );
    options.ci = Ci::GitHubActions;
    options.r#ref = source;
    options.workflow_ref = Some(workflow_ref);
    options.files = files;
    let body = if values.contains_key("body-file") {
        Some(claim_text(values)?)
    } else {
        event
            .pointer("/pull_request/body")
            .and_then(|b| b.as_str())
            .map(str::to_owned)
    };
    signed_report(options, &body.unwrap_or_default(), &event).map(Some)
}

/// Match claims in `body`, labeling signed ones and applying `require-signature`.
fn signed_report(options: Options, body: &str, event: &serde_json::Value) -> Result<ActionReport> {
    let required = require_signature()?;
    let mut report = ActionReport {
        options,
        verification: Verification::NoMatch,
        signature: None,
        rejected: None,
        head: event
            .pointer("/pull_request/head/repo/full_name")
            .and_then(|name| name.as_str())
            .map(str::to_owned),
        payload: None,
    };
    if !body.contains(already_tested::PREFIX) {
        return Ok(report);
    }
    let author = event
        .pointer("/pull_request/user/login")
        .and_then(|login| login.as_str())
        .unwrap_or_default();
    let api = env::var("GITHUB_API_URL")
        .ok()
        .filter(|url| !url.is_empty())
        .unwrap_or_else(|| "https://api.github.com".into());
    let token = env::var("INPUT_TOKEN")
        .ok()
        .filter(|token| !token.is_empty())
        .or_else(|| env::var("GITHUB_TOKEN").ok());
    let mut verifier = Verifier::new(&api, token.as_deref(), author);
    let mut first = None;
    visit_matching_claims(body, &report.options, |check, payload, claim| {
        let signatures = signature::signatures(body, claim);
        let status = (!signatures.is_empty()).then(|| verifier.verify(claim, &signatures));
        let verified = status.as_ref().is_some_and(Status::is_verified);
        if verified || first.is_none() {
            first = Some((check.to_owned(), payload.map(str::to_owned), status));
        }
        // Without a requirement, the first match decides; otherwise keep
        // looking for a verified claim among the remaining matches.
        Ok(verified || !required)
    })?;
    let Some((check, payload, status)) = first else {
        return Ok(report);
    };
    if required {
        let association = event
            .pointer("/pull_request/author_association")
            .and_then(|value| value.as_str())
            .unwrap_or_default();
        report.rejected = match &status {
            None => Some("The matching claim is not signed.".to_owned()),
            Some(Status::Unverified { .. }) => {
                Some("The matching claim's signature is unverified.".to_owned())
            }
            Some(Status::Verified { .. })
                if !matches!(association, "OWNER" | "MEMBER" | "COLLABORATOR") =>
            {
                Some(format!(
                    "@{author} does not have write access to this repository."
                ))
            }
            Some(Status::Verified { .. }) => None,
        };
    }
    report.verification = Verification::Matched { check, payload };
    report.signature = status;
    if let Some(digest) = report.digest() {
        report.payload = Some(
            write_payload(&api, token.as_deref(), report.head.as_deref(), digest)
                .map_err(|error| error.to_string()),
        );
    }
    Ok(report)
}

/// Fetch the payload from the PR head repository into `RUNNER_TEMP`,
/// returning its path and the ref it came from.
fn write_payload(
    api: &str,
    token: Option<&str>,
    head: Option<&str>,
    digest: &str,
) -> Result<(std::path::PathBuf, String)> {
    let prefix = env::var("INPUT_PAYLOAD_REF")
        .ok()
        .filter(|value| !value.is_empty())
        .map_or_else(
            || Ok(payload::DEFAULT_REF.to_owned()),
            |value| payload::prefix(&value),
        )?;
    let reference = payload::ref_name(&prefix, digest)?;
    let head = head.ok_or("The PR head repository is missing.")?;
    let bytes = payload::fetch(api, token, head, &prefix, digest)?;
    let directory = env::var_os("RUNNER_TEMP")
        .filter(|value| !value.is_empty())
        .map_or_else(env::temp_dir, std::path::PathBuf::from);
    let path = directory.join(format!(
        "already-tested-payload-{}",
        digest.trim_start_matches("sha256:")
    ));
    fs::write(&path, bytes)?;
    Ok((path, reference))
}

fn summary_code(value: &str) -> String {
    let mut characters = value.chars();
    let mut output: String = characters
        .by_ref()
        .take(512)
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect();
    if characters.next().is_some() {
        output.push_str("...");
    }
    code(&output)
}

/// A link into this repository on GitHub, or `None` when the runner does not
/// name a plausible server and repository.
fn github_link(path: &str) -> Option<String> {
    let server = env::var("GITHUB_SERVER_URL").unwrap_or_else(|_| "https://github.com".into());
    let repository = env::var("GITHUB_REPOSITORY").ok()?;
    let valid = regex::Regex::new(r"^https://[A-Za-z0-9.-]+(:[0-9]+)?$")
        .unwrap()
        .is_match(&server)
        && regex::Regex::new(r"^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$")
            .unwrap()
            .is_match(&repository)
        && !path.contains(['(', ')', '<', '>', '`', '|']);
    valid.then(|| format!("{server}/{repository}/{path}"))
}

fn action_summary(verdict: &Result<Option<ActionReport>>) -> String {
    let mut summary = String::from("\n### Already Tested\n\n");
    match verdict {
        Ok(Some(report)) => {
            match &report.verification {
                Verification::Matched { .. } if report.skip() => summary.push_str(
                    "**Matching local claim; gated work may be skipped.**\n\n",
                ),
                Verification::Matched { .. } if report.digest().is_some() => summary.push_str(
                    "**Run CI with the claim's payload.**\n\nA matching claim transports a file for the gated work; it does not skip it.\n\n",
                ),
                Verification::Matched { .. } => writeln!(
                    summary,
                    "**Run CI normally.**\n\nSigned claims are required. {}\n",
                    report.rejected.as_deref().unwrap_or_default()
                )
                .unwrap(),
                Verification::NoMatch => summary.push_str(
                    "**Run CI normally.**\n\nNo matching claim was found for this gate and committed content.\n\n",
                ),
            }
            summary.push_str("| Field | Value |\n| --- | --- |\n");
            let options = &report.options;
            let workflow_link = options.workflow_ref.as_ref().and_then(|commit| {
                github_link(&format!(
                    "blob/{commit}/{}",
                    options.workflow.replace(' ', "%20")
                ))
            });
            for (name, value, link) in [
                ("Workflow", options.workflow.as_str(), workflow_link),
                ("Gate", options.check.as_str(), None),
                (
                    "Source commit",
                    options.r#ref.as_str(),
                    github_link(&format!("commit/{}", options.r#ref)),
                ),
            ] {
                let value = summary_code(value).replace('|', "\\|");
                match link {
                    Some(link) => writeln!(summary, "| {name} | [{value}]({link}) |"),
                    None => writeln!(summary, "| {name} | {value} |"),
                }
                .unwrap();
            }
            if let Verification::Matched { check, .. } = &report.verification {
                writeln!(
                    summary,
                    "| Matched claim | {} |",
                    summary_code(check).replace('|', "\\|")
                )
                .unwrap();
            }
            if let (Some(digest), Some(payload)) = (report.digest(), &report.payload) {
                let detail = match payload {
                    Ok((_, reference)) => format!(
                        "✅ {} from {}",
                        summary_code(digest),
                        summary_code(reference)
                    ),
                    Err(error) => format!("❌ {}", summary_code(error)),
                };
                writeln!(summary, "| Payload | {} |", detail.replace('|', "\\|")).unwrap();
            }
            if let Some(status) = &report.signature {
                writeln!(
                    summary,
                    "| Signature | {} {} |",
                    if status.is_verified() { "✅" } else { "❌" },
                    summary_code(&status.detail()).replace('|', "\\|")
                )
                .unwrap();
            }
        }
        Ok(None) => {
            summary.push_str("**Run CI normally.**\n\nOnly pull-request events can skip CI.\n")
        }
        Err(error) => {
            writeln!(
                summary,
                "**Run CI normally.**\n\nVerification failed: {}\n",
                summary_code(&error.to_string())
            )
            .unwrap();
        }
    }
    summary.push_str("\nClaims are trusted statements, not proof that tests ran.\n");
    summary
}

fn action(values: &HashMap<String, String>, files: Vec<String>) -> Result<()> {
    let verdict = action_verdict(values, files);
    let skip = match &verdict {
        Ok(Some(report)) => report.skip(),
        Ok(None) => false,
        Err(error) => {
            println!(
                "already-tested: {} Running CI normally.",
                error.to_string().replace(['\r', '\n'], " ")
            );
            false
        }
    };
    let status = match &verdict {
        Ok(Some(report)) => report.signature.as_ref(),
        _ => None,
    };
    let signature = match status {
        None => "none",
        Some(status) if status.is_verified() => "verified",
        Some(_) => "unverified",
    };
    let payload = match &verdict {
        Ok(Some(report)) => report.payload.as_ref(),
        _ => None,
    };
    let path = match payload {
        Some(Ok((path, _))) => Some(
            path.to_str()
                .ok_or("The payload path is not valid UTF-8.")?,
        ),
        _ => None,
    };
    if path.is_some_and(|path| path.contains(['\r', '\n'])) {
        return Err("The payload path cannot be written as an output.".into());
    }
    let output = env::var_os("GITHUB_OUTPUT").ok_or("GITHUB_OUTPUT is missing.")?;
    write!(
        OpenOptions::new().create(true).append(true).open(output)?,
        "skip={skip}\nsignature={signature}\npayload={}\n",
        path.unwrap_or_default()
    )?;
    println!(
        "already-tested: {}",
        if skip {
            "Matching claim; duplicate tests may be skipped."
        } else if path.is_some() {
            "Matching claim with a payload; run CI with it."
        } else {
            "No verified claim; run CI normally."
        }
    );
    if let Some(Err(error)) = payload {
        annotation(
            "warning",
            &format!("Could not fetch the claim's payload; running CI normally. {error}"),
        );
    }
    if let Some(status) = status {
        let level = if status.is_verified() {
            "notice"
        } else {
            "warning"
        };
        annotation(level, &status.describe());
    }
    if let Ok(Some(ActionReport {
        rejected: Some(reason),
        ..
    })) = &verdict
    {
        annotation(
            "warning",
            &format!("Signed claims are required; running CI normally. {reason}"),
        );
    }
    if let Some(path) = env::var_os("GITHUB_STEP_SUMMARY")
        && let Err(error) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .and_then(|mut file| file.write_all(action_summary(&verdict).as_bytes()))
    {
        eprintln!(
            "already-tested: Could not write job summary: {}",
            error.to_string().replace(['\r', '\n'], " ")
        );
    }
    Ok(())
}

/// Print a GitHub Actions annotation, escaping its message so it stays one
/// workflow command.
fn annotation(level: &str, message: &str) {
    let message = message
        .replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A");
    println!("::{level} title=Already Tested::{message}");
}

fn read_claim_text(input: impl Read) -> Result<String> {
    let mut bytes = Vec::new();
    input.take(1024 * 1024 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > 1024 * 1024 {
        return Err("Claim text exceeds the 1 MiB limit.".into());
    }
    Ok(String::from_utf8(bytes)?)
}

fn claim_text(values: &HashMap<String, String>) -> Result<String> {
    if let Some(path) = values.get("body-file") {
        read_claim_text(fs::File::open(path)?)
    } else {
        read_claim_text(std::io::stdin().lock())
    }
}

fn selected_ci(values: &HashMap<String, String>) -> Result<Ci> {
    Ok(values.get("ci").map_or("auto", String::as_str).parse()?)
}

fn ci(values: &HashMap<String, String>, files: Vec<String>) -> Result<u8> {
    if selected_ci(values)?.resolve()? == Ci::AzurePipelines {
        azure_pipelines(values, files)
    } else {
        action(values, files)?;
        Ok(0)
    }
}

fn azure_pipelines(values: &HashMap<String, String>, files: Vec<String>) -> Result<u8> {
    let verdict = (|| -> Result<(bool, &str)> {
        reject_claim_options(values)?;
        if env::var("BUILD_REASON").as_deref() != Ok("PullRequest")
            || env::var("BUILD_REPOSITORY_PROVIDER").as_deref() != Ok("TfsGit")
        {
            return Ok((false, "Not an Azure Repos PR build; run CI normally."));
        }
        if require_signature()? {
            return Err("Azure Pipelines signature verification is not supported.".into());
        }
        let workflow = values.get("workflow").ok_or("--workflow is required.")?;
        let (check, files) = ci_scope(values, files);
        let mut options = Options::new(env::current_dir()?, workflow, check);
        options.ci = Ci::AzurePipelines;
        // PR validation tests the queued merge, not the PR head or a newer API revision.
        options.r#ref = env::var("BUILD_SOURCEVERSION")
            .ok()
            .filter(|value| valid_commit(value))
            .ok_or("BUILD_SOURCEVERSION is missing or is not a full commit ID.")?;
        options.files = files;
        Ok(
            match verify_committed_claim(&claim_text(values)?, &options)? {
                Verification::Matched { payload: None, .. } => {
                    (true, "Matching claim; duplicate tests may be skipped.")
                }
                Verification::Matched { .. } => (
                    false,
                    "Matching claim with a payload, which Azure Pipelines doesn't support; run CI normally.",
                ),
                Verification::NoMatch => (false, "No verified claim; run CI normally."),
            },
        )
    })();
    let (skip, message) = match verdict {
        Ok((skip, message)) => (skip, message.to_owned()),
        Err(error) => (false, format!("{error} Running CI normally.")),
    };
    // The agent hides logging commands, so print the decision for the log first.
    // Escape it so no message can become a logging command.
    writeln!(
        std::io::stdout().lock(),
        "already-tested: {}\n##vso[task.setvariable variable=skip;isOutput=true]{skip}",
        message.replace(['\r', '\n'], " ").replace("##", "# #")
    )?;
    Ok(0)
}

fn verify(values: &HashMap<String, String>, files: Vec<String>) -> Result<u8> {
    for name in [
        "raw",
        "summary",
        "command",
        "environment",
        "sign",
        "no-sign",
        "payload",
        "payload-ref",
    ] {
        if values.contains_key(name) {
            return Err(format!("--{name} is only valid for claim.").into());
        }
    }
    let workflow = values
        .get("workflow")
        .filter(|value| !value.is_empty())
        .ok_or("--workflow is required.")?;
    let mut options = Options::new(
        env::current_dir()?,
        workflow,
        values.get("check").map_or("*", String::as_str),
    );
    options.ci = selected_ci(values)?;
    options.files = files;
    let body = claim_text(values)?;
    let verification = verify_committed_claim(&body, &options)?;
    let mut payload = None;
    let (matched_check, reason, message) = match &verification {
        Verification::Matched {
            check,
            payload: Some(digest),
        } => {
            payload = Some(digest);
            (
                Some(check),
                "matched_payload",
                "A canonical claim covers this gate and committed content and transports a payload; run CI with it.",
            )
        }
        Verification::Matched {
            check,
            payload: None,
        } => (
            Some(check),
            "matched",
            "A canonical claim covers this gate and committed content.",
        ),
        Verification::NoMatch if !body.contains(already_tested::PREFIX) => (
            None,
            "missing_claim",
            "No supported claim was found in the supplied text. Run CI normally.",
        ),
        Verification::NoMatch => (
            None,
            "no_matching_claim",
            "No canonical claim covers this gate with matching committed files, file selection, and workflow. Run CI normally.",
        ),
    };
    let matched = matched_check.is_some();
    let skip = matched && payload.is_none();
    if values.contains_key("json") {
        println!(
            "{}",
            serde_json::json!({
                "skip": skip,
                "reason": reason,
                "message": message,
                "workflow": options.workflow,
                "check": options.check,
                "matched_check": matched_check,
                "payload": payload,
            })
        );
    } else {
        println!("already-tested: {message}");
        if let Some(check) = matched_check {
            println!("Matched scope: {check}");
        }
        if let Some(digest) = payload {
            println!("Payload: {digest}");
        }
    }
    Ok(u8::from(!matched))
}

fn run(args: &[String]) -> Result<u8> {
    if args.first().is_some_and(|arg| arg == "agent-instructions") {
        match &args[1..] {
            [show] if show == "show" => std::io::stdout()
                .lock()
                .write_all(instructions::bundled().as_bytes())?,
            [update, options @ ..] if update == "update" => {
                let mut options = options.iter().map(String::as_str);
                let mut path = None;
                let mut force = false;
                while let Some(option) = options.next() {
                    match option {
                        "--force" if !force => force = true,
                        "--path" if path.is_none() => {
                            path = Some(
                                options
                                    .next()
                                    .filter(|value| !value.starts_with('-'))
                                    .ok_or("--path requires a value.")?,
                            );
                        }
                        _ if path.is_none() && option.starts_with("--path=") => {
                            path = option.strip_prefix("--path=");
                        }
                        _ => {
                            return Err(
                                format!("Invalid instruction update option: {option}").into()
                            );
                        }
                    }
                }
                let (guide, policy) = instructions::update(path.map(Path::new), force)?;
                println!("Updated {}\nUpdated {}", guide.display(), policy.display());
            }
            _ => {
                return Err(
                    "Usage: already-tested agent-instructions <show|update [--path <path>] [--force]>".into(),
                );
            }
        }
        return Ok(0);
    }
    if args.first().is_some_and(|arg| arg == "prune") {
        return prune(&args[1..]);
    }
    if args == ["action"] {
        action(&HashMap::new(), Vec::new())?;
        return Ok(0);
    }
    let mut values = HashMap::new();
    let mut files = Vec::new();
    let mut positionals = Vec::new();
    let mut index = 0;
    let mut positional_only = false;
    while index < args.len() {
        let argument = &args[index];
        if argument == "--" && !positional_only {
            positional_only = true;
        } else if argument.starts_with('-') && argument != "-" && !positional_only {
            let option = argument.strip_prefix("--").ok_or("Unknown option.")?;
            let (name, inline) = option
                .split_once('=')
                .map_or((option, None), |(n, v)| (n, Some(v)));
            match name {
                "raw" | "help" | "version" | "json" | "sign" | "no-sign" => {
                    if inline.is_some() {
                        return Err(format!("--{name} does not take a value.").into());
                    }
                    values.insert(name.to_owned(), String::new());
                }
                "ci" | "workflow" | "check" | "files" | "summary" | "command" | "environment"
                | "body-file" | "payload" | "payload-ref" => {
                    let value = if let Some(value) = inline {
                        value.to_owned()
                    } else {
                        index += 1;
                        let value = args
                            .get(index)
                            .filter(|v| !v.starts_with('-'))
                            .ok_or_else(|| format!("--{name} requires a value."))?;
                        value.clone()
                    };
                    if name == "files" {
                        files.push(value);
                    } else {
                        values.insert(name.to_owned(), value);
                    }
                }
                _ => return Err(format!("Unknown option: {argument}").into()),
            }
        } else {
            positionals.push(argument.as_str());
        }
        index += 1;
    }
    if values.contains_key("version") {
        if args.len() != 1 {
            return Err("--version cannot be combined with other arguments.".into());
        }
        println!("{}", env!("CARGO_PKG_VERSION"));
    } else if args.is_empty() || values.contains_key("help") {
        print!("{HELP}");
    } else if positionals == ["verify"] && args.first().is_some_and(|arg| arg == "verify") {
        return verify(&values, files);
    } else if positionals == ["ci"] && args.first().is_some_and(|arg| arg == "ci") {
        return ci(&values, files);
    } else {
        if positionals != ["claim"] {
            return Err(HELP.trim_end().into());
        }
        return claim(&values, files);
    }
    Ok(0)
}

fn claim(values: &HashMap<String, String>, files: Vec<String>) -> Result<u8> {
    for name in ["body-file", "json"] {
        if values.contains_key(name) {
            return Err(format!("--{name} is only valid for verify.").into());
        }
    }
    for name in ["summary", "command", "environment"] {
        if let Some(value) = values.get(name) {
            if values.contains_key("raw") {
                return Err("--raw cannot be combined with display metadata.".into());
            }
            if trim_js(value).is_empty() || value.contains(['\0', '\r', '\n']) {
                return Err(format!(
                    "--{name} must be a nonempty single-line value without NUL characters."
                )
                .into());
            }
        }
    }
    let flag = match (values.contains_key("sign"), values.contains_key("no-sign")) {
        (true, true) => return Err("--sign cannot be combined with --no-sign.".into()),
        (true, false) => Some(true),
        (false, true) => Some(false),
        (false, false) => None,
    };
    let cwd = env::current_dir()?;
    let mut options = Options::new(
        &cwd,
        values.get("workflow").cloned().unwrap_or_default(),
        values.get("check").cloned().unwrap_or_else(|| "*".into()),
    );
    options.ci = selected_ci(values)?;
    options.files = files;
    let prefix = match (values.get("payload"), values.get("payload-ref")) {
        (None, Some(_)) => return Err("--payload-ref requires --payload.".into()),
        (_, prefix) => payload::prefix(prefix.map_or(payload::DEFAULT_REF, String::as_str))?,
    };
    let bytes = match values.get("payload") {
        Some(path) => {
            let bytes = payload::read(Path::new(path))?;
            options.payload = Some(payload::digest(&bytes));
            Some(bytes)
        }
        None => None,
    };
    let claim = create_claim(&options)?;
    let signature = if signature::signing_requested(&cwd, flag)? {
        Some(signature::sign(&cwd, &claim)?)
    } else {
        None
    };
    let output = if values.contains_key("raw") {
        let comment = signature.as_ref().map(signature::Signature::comment);
        format!("{claim}{}", comment.unwrap_or_default())
    } else {
        format_claim(&claim, signature.as_ref(), values, &cwd)?
    };
    // Push last, so failures before it leave nothing on the remote.
    if let Some(bytes) = bytes {
        payload::publish(&cwd, &bytes, &payload::push_remote(&cwd)?, &prefix)?;
    }
    println!("{output}");
    Ok(0)
}

/// Parse `prune` options and delete payload refs no open PR claims.
fn prune(args: &[String]) -> Result<u8> {
    let mut values: HashMap<&str, String> = HashMap::new();
    let mut dry_run = false;
    let mut options = args.iter().map(String::as_str);
    while let Some(option) = options.next() {
        let (name, inline) = option
            .split_once('=')
            .map_or((option, None), |(name, value)| (name, Some(value)));
        match name {
            "--dry-run" if inline.is_none() && !dry_run => dry_run = true,
            "--remote" | "--payload-ref" | "--repository" if !values.contains_key(&name[2..]) => {
                let value = match inline {
                    Some(value) => value,
                    None => options
                        .next()
                        .filter(|value| !value.starts_with('-'))
                        .ok_or_else(|| format!("{name} requires a value."))?,
                };
                values.insert(&name[2..], value.to_owned());
            }
            _ => return Err(format!("Invalid prune option: {option}").into()),
        }
    }
    let cwd = env::current_dir()?;
    let remote = match values.remove("remote") {
        Some(remote) => remote,
        None => payload::push_remote(&cwd)?,
    };
    let prefix = payload::prefix(
        values
            .get("payload-ref")
            .map_or(payload::DEFAULT_REF, String::as_str),
    )?;
    let repository = match values.remove("repository") {
        Some(repository) => repository,
        None => payload::github_repository(&cwd, "upstream")
            .or_else(|| payload::github_repository(&cwd, &remote))
            .ok_or_else(|| {
                format!("Cannot infer the GitHub repository from {remote}; pass --repository.")
            })?,
    };
    let pruned = payload::prune(&cwd, &remote, &prefix, &repository, dry_run)?;
    for (name, numbers) in &pruned.kept {
        let numbers: Vec<String> = numbers.iter().map(|number| format!("#{number}")).collect();
        println!("Kept {name} ({}).", numbers.join(", "));
    }
    for name in &pruned.deleted {
        println!(
            "{} {name}.",
            if dry_run { "Would delete" } else { "Deleted" }
        );
    }
    let count = |n: usize| format!("{n} payload ref{}", if n == 1 { "" } else { "s" });
    if pruned.kept.is_empty() && pruned.deleted.is_empty() {
        println!("No payload refs under {prefix} on {remote}.");
    } else {
        println!(
            "{} {} from {remote}; kept {}.",
            if dry_run { "Would delete" } else { "Deleted" },
            count(pruned.deleted.len()),
            pruned.kept.len()
        );
    }
    Ok(0)
}

fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    let verifying = args.first().is_some_and(|arg| arg == "verify");
    let json = verifying
        && args
            .iter()
            .take_while(|arg| arg.as_str() != "--")
            .any(|arg| arg == "--json");
    let status = match run(&args) {
        Ok(status) => status,
        Err(error) => {
            if json {
                println!(
                    "{}",
                    serde_json::json!({
                        "skip": false,
                        "reason": "error",
                        "message": error.to_string(),
                        "matched_check": null,
                        "payload": null,
                    })
                );
            } else {
                eprintln!("already-tested: {error}");
            }
            if verifying { 2 } else { 1 }
        }
    };
    std::process::exit(i32::from(status));
}
