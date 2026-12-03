use already_tested::{Ci, Options, Verification, create_claim, verify_claim, verify_claim_details};
use serde::Deserialize;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

const WORKFLOW: &str = ".github/workflows/test.yml";

struct Repo {
    directory: tempfile::TempDir,
}

impl Repo {
    fn empty(format: &str) -> Self {
        let repo = Self {
            directory: tempfile::tempdir().unwrap(),
        };
        repo.git(&[
            "init",
            "-q",
            "-b",
            "master",
            &format!("--object-format={format}"),
        ]);
        for (key, value) in [
            ("user.name", "Test"),
            ("user.email", "test@example.invalid"),
            ("commit.gpgsign", "false"),
            ("core.autocrlf", "false"),
            ("core.filemode", "false"),
        ] {
            repo.git(&["config", key, value]);
        }
        repo.git(&[
            "config",
            "core.hooksPath",
            repo.path().join(".git/no-hooks").to_str().unwrap(),
        ]);
        repo
    }

    fn new() -> Self {
        let repo = Self::empty("sha1");
        repo.write(WORKFLOW, "name: Test\non: push\njobs: {}\n");
        repo.write(".github/workflows/other.yml", "name: Other\n");
        repo.write("src/add.rs", "pub fn add(a: u8, b: u8) -> u8 { a + b }\n");
        repo.write("README.md", "# Fixture\n");
        repo.commit();
        repo
    }

    fn path(&self) -> &Path {
        self.directory.path()
    }

    fn git_bytes(&self, args: &[&str], input: &[u8]) -> Vec<u8> {
        let mut child = Command::new("git")
            .args(args)
            .current_dir(self.path())
            .env("GIT_NO_REPLACE_OBJECTS", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        std::thread::scope(|scope| {
            scope.spawn(move || {
                stdin.write_all(input).unwrap();
            });
            let output = child.wait_with_output().unwrap();
            assert!(
                output.status.success(),
                "git {args:?}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            output.stdout
        })
    }

    fn git(&self, args: &[&str]) -> String {
        String::from_utf8(self.git_bytes(args, &[]))
            .unwrap()
            .trim_end()
            .into()
    }

    fn write(&self, path: &str, bytes: impl AsRef<[u8]>) {
        let path = self.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn commit(&self) -> String {
        self.git(&["add", "--all"]);
        self.git(&["commit", "-qm", "Fixture"]);
        self.git(&["rev-parse", "HEAD"])
    }

    fn options(&self) -> Options {
        Options::new(self.path(), WORKFLOW, "unit")
    }

    fn claim(&self) -> String {
        create_claim(&self.options()).unwrap()
    }

    fn cli(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_already-tested"))
            .args(args)
            .current_dir(self.path())
            .output()
            .unwrap()
    }

    fn cli_input(&self, args: &[&str], input: &[u8]) -> Output {
        let mut child = Command::new(env!("CARGO_BIN_EXE_already-tested"))
            .args(args)
            .current_dir(self.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        std::thread::scope(|scope| {
            scope.spawn(move || {
                let _ = stdin.write_all(input);
            });
            child.wait_with_output().unwrap()
        })
    }

    fn azure(&self, input: &[u8], extra: &[(&str, Option<&str>)], args: &[&str]) -> Output {
        let head = self.git(&["rev-parse", "HEAD"]);
        let mut command = Command::new(env!("CARGO_BIN_EXE_already-tested"));
        command
            .args([
                "ci",
                "--ci",
                "azure-pipelines",
                "--workflow",
                "azure-pipelines.yml",
            ])
            .args(args)
            .current_dir(self.path())
            .env("BUILD_REASON", "PullRequest")
            .env("BUILD_REPOSITORY_PROVIDER", "TfsGit")
            .env_remove("GITHUB_OUTPUT")
            .env_remove("GITHUB_STEP_SUMMARY")
            .env("BUILD_SOURCEVERSION", &head)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (name, value) in extra {
            if let Some(value) = value {
                command.env(name, value);
            } else {
                command.env_remove(name);
            }
        }
        let mut child = command.spawn().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        std::thread::scope(|scope| {
            scope.spawn(move || {
                let _ = stdin.write_all(input);
            });
            child.wait_with_output().unwrap()
        })
    }

    fn index_file(&self, path: &str, mode: &str, bytes: &[u8]) {
        let oid =
            String::from_utf8(self.git_bytes(&["hash-object", "-w", "--stdin"], bytes)).unwrap();
        self.git_bytes(
            &["update-index", "-z", "--index-info"],
            format!("{mode} {}\t{path}\0", oid.trim()).as_bytes(),
        );
    }

    fn commit_index(&self) -> String {
        let tree = self.git(&["write-tree"]);
        let commit =
            String::from_utf8(self.git_bytes(&["commit-tree", &tree, "-m", "Fixture"], &[]))
                .unwrap();
        self.git(&["update-ref", "HEAD", commit.trim()]);
        commit.trim().into()
    }

    fn action(
        &self,
        body: serde_json::Value,
        source: &str,
        extra: &[(&str, Option<&str>)],
    ) -> (Output, String) {
        self.github(&["action"], body, source, extra)
    }

    fn github(
        &self,
        args: &[&str],
        body: serde_json::Value,
        source: &str,
        extra: &[(&str, Option<&str>)],
    ) -> (Output, String) {
        self.github_event(
            args,
            serde_json::json!({ "body": body, "head": { "sha": source } }),
            source,
            extra,
        )
    }

    fn github_event(
        &self,
        args: &[&str],
        pull_request: serde_json::Value,
        source: &str,
        extra: &[(&str, Option<&str>)],
    ) -> (Output, String) {
        self.write(
            ".git/event.json",
            serde_json::to_vec(&serde_json::json!({ "pull_request": pull_request })).unwrap(),
        );
        self.write(".git/output", "");
        let mut command = Command::new(env!("CARGO_BIN_EXE_already-tested"));
        command
            .args(args)
            .current_dir(self.path())
            .env("GITHUB_EVENT_NAME", "pull_request")
            .env("GITHUB_EVENT_PATH", self.path().join(".git/event.json"))
            .env("GITHUB_OUTPUT", self.path().join(".git/output"))
            .env_remove("GITHUB_STEP_SUMMARY")
            .env("GITHUB_WORKSPACE", self.path())
            .env("GITHUB_SERVER_URL", "https://github.com")
            .env("GITHUB_REPOSITORY", "owner/project")
            .env("GITHUB_SHA", source)
            .env(
                "GITHUB_WORKFLOW_REF",
                format!("owner/project/{WORKFLOW}@refs/pull/1/merge"),
            )
            .env("GITHUB_WORKFLOW_SHA", self.git(&["rev-parse", "HEAD"]))
            .env("INPUT_CHECK", "unit")
            .env("INPUT_FILES", "");
        for (name, value) in extra {
            if let Some(value) = value {
                command.env(name, value);
            } else {
                command.env_remove(name);
            }
        }
        let result = command.output().unwrap();
        (
            result,
            fs::read_to_string(self.path().join(".git/output")).unwrap(),
        )
    }
}

#[derive(Deserialize)]
struct GoldenFile {
    path: String,
    mode: String,
    bytes: Vec<u8>,
}

#[derive(Deserialize)]
struct GoldenCase {
    name: String,
    patterns: Vec<String>,
    replacement: Option<GoldenFile>,
    claim: String,
}

#[derive(Deserialize)]
struct Golden {
    workflow: String,
    check: String,
    files: Vec<GoldenFile>,
    cases: Vec<GoldenCase>,
}

#[test]
fn legacy_v1_golden_bytes_unicode_order_binary_escapes_policy_and_workflow_override() {
    check_golden(include_str!("fixtures/v1.json"));
    #[cfg(unix)]
    check_golden(include_str!("fixtures/v1-unix.json"));
}

fn check_golden(json: &str) {
    let golden: Golden = serde_json::from_str(json).unwrap();
    for format in ["sha1", "sha256"] {
        for case in &golden.cases {
            let repo = Repo::empty(format);
            for file in &golden.files {
                repo.index_file(&file.path, &file.mode, &file.bytes);
            }
            let source = repo.commit_index();
            let mut options = Options::new(repo.path(), &golden.workflow, &golden.check);
            options.files = case.patterns.clone();
            options.r#ref = source;
            if let Some(file) = &case.replacement {
                repo.index_file(&file.path, &file.mode, &file.bytes);
                options.workflow_ref = Some(repo.commit_index());
            }
            assert!(
                verify_claim(Some(&case.claim), &options).unwrap(),
                "{format}: {}",
                case.name
            );
            let stale = case.claim.replace("sha256:", "sha256:0");
            assert!(!verify_claim(Some(&stale), &options).unwrap());
        }
    }
}

#[test]
fn deterministic_claims_ignore_commit_identity_but_bind_content_and_identity() {
    let repo = Repo::new();
    let claim = repo.claim();
    assert_eq!(claim, repo.claim());
    repo.git(&["commit", "--allow-empty", "-qm", "Same source, new commit"]);
    assert_eq!(claim, repo.claim());
    let mut options = repo.options();
    assert!(verify_claim(Some(&format!("Description\n{claim}\n{claim}")), &options).unwrap());
    options.check = "lint".into();
    assert!(!verify_claim(Some(&claim), &options).unwrap());
    options.workflow = ".github/workflows/other.yml".into();
    assert!(!verify_claim(Some(&claim), &options).unwrap());
}

#[test]
#[cfg_attr(
    dylint_lib = "general",
    allow(
        non_thread_safe_call_in_test,
        reason = "File mutations affect only this test's unique temporary repository."
    )
)]
fn committed_content_paths_additions_deletions_workflow_and_mode_are_hashed() {
    for change in [
        "contents", "addition", "deletion", "rename", "workflow", "mode", "framing",
    ] {
        let repo = Repo::new();
        repo.write("src/a", "bc");
        repo.write("src/b", "d");
        repo.commit();
        let claim = repo.claim();
        match change {
            "contents" => repo.write("src/add.rs", "changed"),
            "addition" => repo.write("src/new", "new"),
            "deletion" => fs::remove_file(repo.path().join("src/add.rs")).unwrap(),
            "rename" => {
                repo.git(&["mv", "src/add.rs", "src/renamed.rs"]);
            }
            "workflow" => repo.write(WORKFLOW, "name: Changed\n"),
            "mode" => {
                repo.git(&["update-index", "--chmod=+x", "src/add.rs"]);
            }
            "framing" => {
                repo.write("src/a", "b");
                repo.write("src/b", "cd");
            }
            _ => unreachable!(),
        }
        if change == "mode" {
            repo.git(&["commit", "-qm", "Executable"]);
        } else {
            repo.commit();
        }
        assert!(
            !verify_claim(Some(&claim), &repo.options()).unwrap(),
            "{change}"
        );
    }
}

#[test]
fn filters_bind_policy_always_include_workflow_and_ignore_unselected_committed_changes() {
    let repo = Repo::new();
    let mut options = repo.options();
    options.files = vec!["src/**".into(), " README.md ".into(), "src/**".into()];
    let wide = create_claim(&options).unwrap();
    options.files = vec!["README.md".into(), "src/**".into()];
    assert_eq!(wide, create_claim(&options).unwrap());
    options.files = vec!["src/**".into()];
    let narrow = create_claim(&options).unwrap();
    assert!(!verify_claim(Some(&wide), &options).unwrap());
    repo.write("README.md", "unselected\n");
    repo.commit();
    assert!(verify_claim(Some(&narrow), &options).unwrap());
    repo.write(WORKFLOW, "name: Changed\n");
    repo.commit();
    assert!(!verify_claim(Some(&narrow), &options).unwrap());
}

#[test]
fn local_claims_reject_all_tracked_dirtiness_but_verification_never_mutates_index() {
    let repo = Repo::new();
    let mut options = repo.options();
    options.files = vec!["src/**".into()];
    let claim = create_claim(&options).unwrap();
    let source = repo.git(&["rev-parse", "HEAD"]);
    repo.write("README.md", "dirty outside selection");
    assert!(
        create_claim(&options)
            .unwrap_err()
            .to_string()
            .contains("Commit tracked changes")
    );
    repo.git(&["add", "README.md"]);
    assert!(create_claim(&options).is_err());
    let index = fs::read(repo.path().join(".git/index")).unwrap();
    options.r#ref = source;
    assert!(verify_claim(Some(&claim), &options).unwrap());
    assert_eq!(index, fs::read(repo.path().join(".git/index")).unwrap());
    repo.write("src/untracked", "ignored");
    assert!(verify_claim(Some(&claim), &options).unwrap());
    repo.git(&["reset", "--hard", "-q", "HEAD"]);
    assert_eq!(claim, create_claim(&options).unwrap());
    repo.git(&["config", "core.autocrlf", "true"]);
    assert!(verify_claim(Some(&claim), &options).unwrap());
}

#[test]
fn missing_malformed_unknown_version_and_noncanonical_claims_never_match() {
    let repo = Repo::new();
    let claim = repo.claim();
    for body in [
        None,
        Some(""),
        Some("Tests passed"),
        Some("<!-- already-tested:v1 nope -->"),
        Some(&claim.replace(":v1 ", ":v2 ")),
        Some(&claim.replace("sha256:", "sha512:")),
        Some(&claim.replace("\"workflow\":", "\"workflow\": ")),
    ] {
        assert!(!verify_claim(body, &repo.options()).unwrap());
    }
    let options = Options::new("nonexistent", "", "");
    assert!(!verify_claim(None, &options).unwrap());
}

#[test]
fn invalid_policy_and_refs_fail_before_generating_a_claim() {
    let repo = Repo::new();
    for workflow in [
        "",
        "../test.yml",
        "/test.yml",
        "pipelines/../test.yml",
        "./test.yml",
        "pipelines//test.yml",
        "C:/test.yml",
        "test.txt",
        "test\n.yml",
        ".github/workflows/a/b.yml",
        ".github/workflows/a\\b.yml",
    ] {
        let mut options = repo.options();
        options.workflow = workflow.into();
        assert!(
            create_claim(&options)
                .unwrap_err()
                .to_string()
                .contains("workflow must")
        );
    }
    for check in [
        "",
        "two words",
        "$(touch bad)",
        &"a".repeat(129),
        "test-[",
        "test-{a,b",
        "test-\\",
        "[*]",
    ] {
        let mut options = repo.options();
        options.check = check.into();
        assert!(
            create_claim(&options)
                .unwrap_err()
                .to_string()
                .contains("check must")
        );
    }
    for pattern in [
        "",
        "\u{feff} \u{feff}",
        "a\0b",
        " :(attr:generated)**",
        ":(attr)src/**",
        "no-such-path",
        ":(nonsense)**",
    ] {
        let mut options = repo.options();
        options.files = vec![pattern.into()];
        assert!(create_claim(&options).is_err(), "{pattern:?}");
    }
    let mut options = repo.options();
    options.workflow = ".github/workflows/missing.yml".into();
    assert!(
        create_claim(&options)
            .unwrap_err()
            .to_string()
            .contains("not tracked")
    );
    let claim = repo.claim();
    for value in ["--help", "main", &"A".repeat(40), &"0".repeat(40)] {
        options = repo.options();
        options.r#ref = value.into();
        assert!(verify_claim(Some(&claim), &options).is_err());
        options = repo.options();
        options.workflow_ref = Some(value.into());
        assert!(verify_claim(Some(&claim), &options).is_err());
    }
}

#[test]
fn repository_relative_pipeline_claims_bind_the_path_and_pipeline_bytes() {
    let repo = Repo::new();
    for workflow in ["azure-pipelines.yml", "pipelines/tests.yaml"] {
        repo.write(workflow, "steps:\n- script: ./script/ci\n");
    }
    repo.commit();
    for workflow in ["azure-pipelines.yml", "pipelines/tests.yaml"] {
        let mut options = Options::new(repo.path(), workflow, "unit");
        options.ci = Ci::AzurePipelines;
        options.files = vec!["src/**".into()];
        let claim = create_claim(&options).unwrap();
        assert!(verify_claim(Some(&claim), &options).unwrap());
        options.workflow = WORKFLOW.into();
        assert!(!verify_claim(Some(&claim), &options).unwrap());
        options.workflow = workflow.into();
        repo.write(workflow, "steps:\n- script: ./script/different\n");
        repo.commit();
        assert!(!verify_claim(Some(&claim), &options).unwrap());
    }
}

#[test]
fn unsupported_index_modes_are_rejected_unless_excluded() {
    for mode in ["120000", "160000"] {
        let repo = Repo::new();
        let mut options = repo.options();
        options.files = vec!["src/**".into()];
        let claim = create_claim(&options).unwrap();
        let oid = if mode == "160000" {
            repo.git(&["rev-parse", "HEAD"])
        } else {
            String::from_utf8(repo.git_bytes(&["hash-object", "-w", "--stdin"], b"README.md"))
                .unwrap()
                .trim()
                .into()
        };
        repo.git(&[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("{mode},{oid},unsupported"),
        ]);
        repo.git(&["commit", "-qm", "Unsupported mode"]);
        assert!(verify_claim(Some(&claim), &options).unwrap());
        options.files.clear();
        assert!(
            verify_claim(Some(&claim), &options)
                .unwrap_err()
                .to_string()
                .contains("Unsupported file mode")
        );
    }
}

#[test]
#[cfg_attr(
    dylint_lib = "general",
    allow(
        non_thread_safe_call_in_test,
        reason = "Object deletion affects only this test's unique temporary repository."
    )
)]
fn missing_blobs_and_replace_objects_cannot_forge_matches() {
    let repo = Repo::new();
    let claim = repo.claim();
    let original = repo.git(&["rev-parse", "HEAD:src/add.rs"]);
    let replacement =
        String::from_utf8(repo.git_bytes(&["hash-object", "-w", "--stdin"], b"replacement"))
            .unwrap();
    repo.git(&["replace", &original, replacement.trim()]);
    assert!(verify_claim(Some(&claim), &repo.options()).unwrap());
    let path = repo
        .path()
        .join(".git/objects")
        .join(&original[..2])
        .join(&original[2..]);
    #[cfg(windows)]
    {
        let mut permissions = fs::metadata(&path).unwrap().permissions();
        permissions.set_readonly(false);
        fs::set_permissions(&path, permissions).unwrap();
    }
    fs::remove_file(path).unwrap();
    assert!(
        verify_claim(Some(&claim), &repo.options())
            .unwrap_err()
            .to_string()
            .contains("Cannot read committed file")
    );
}

#[test]
#[cfg_attr(
    dylint_lib = "general",
    allow(
        non_thread_safe_call_in_test,
        reason = "Hook permissions affect only this test's unique temporary repository."
    )
)]
fn verification_uses_raw_committed_bytes_without_filters_or_index_hooks() {
    let repo = Repo::new();
    repo.write(".gitattributes", "src/** filter=trap\n");
    repo.commit();
    let claim = repo.claim();
    repo.git(&["config", "filter.trap.clean", "git --version"]);
    repo.git(&["config", "filter.trap.smudge", "git --version"]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        repo.write(
            ".git/hooked/post-index-change",
            "#!/bin/sh\nprintf triggered > hook-marker\n",
        );
        fs::set_permissions(
            repo.path().join(".git/hooked/post-index-change"),
            fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        repo.git(&[
            "config",
            "core.hooksPath",
            repo.path().join(".git/hooked").to_str().unwrap(),
        ]);
    }
    assert!(verify_claim(Some(&claim), &repo.options()).unwrap());
    assert!(!repo.path().join("hook-marker").exists());
}

#[cfg(unix)]
#[test]
fn invalid_utf8_paths_and_real_symlinks_are_rejected() {
    use std::os::unix::fs::symlink;
    let repo = Repo::new();
    let claim = repo.claim();
    let oid = repo.git(&["rev-parse", "HEAD:src/add.rs"]);
    let mut entry = format!("100644 {oid}\t").into_bytes();
    entry.extend([255, 0]);
    repo.git_bytes(&["update-index", "-z", "--index-info"], &entry);
    repo.commit_index();
    assert!(
        verify_claim(Some(&claim), &repo.options())
            .unwrap_err()
            .to_string()
            .contains("valid UTF-8")
    );
    let repo = Repo::new();
    symlink("README.md", repo.path().join("link")).unwrap();
    repo.commit();
    assert!(
        create_claim(&repo.options())
            .unwrap_err()
            .to_string()
            .contains("Unsupported file mode")
    );
}

#[test]
fn cli_help_version_errors_and_nested_directory_behavior() {
    let repo = Repo::new();
    for args in [
        vec![],
        vec!["--help"],
        vec!["claim", "--help"],
        vec!["verify", "--help"],
    ] {
        let output = repo.cli(&args);
        assert!(output.status.success());
        assert!(
            String::from_utf8(output.stdout)
                .unwrap()
                .starts_with("Usage:")
        );
        assert!(output.stderr.is_empty());
    }
    let version = repo.cli(&["--version"]);
    assert!(version.status.success());
    assert_eq!(
        String::from_utf8(version.stdout).unwrap(),
        format!("{}\n", env!("CARGO_PKG_VERSION"))
    );
    for args in [
        vec!["claim"],
        vec!["unknown"],
        vec!["--typo"],
        vec!["----help"],
        vec!["--workflow"],
        vec!["--version", "--help"],
        vec!["claim", "--version"],
    ] {
        let output = repo.cli(&args);
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert!(output.stdout.is_empty());
        assert!(
            String::from_utf8(output.stderr)
                .unwrap()
                .starts_with("already-tested:")
        );
    }
    let args = [
        "claim",
        "--workflow",
        WORKFLOW,
        "--check",
        "unit",
        "--files",
        "src/**",
        "--files",
        "README.md",
    ];
    let output = repo.cli(&args);
    assert!(output.status.success());
    let nested = Command::new(env!("CARGO_BIN_EXE_already-tested"))
        .args(args)
        .current_dir(repo.path().join("src"))
        .output()
        .unwrap();
    assert_eq!(output.stdout, nested.stdout);
    repo.write("README.md", "dirty");
    let dirty = repo.cli(&args);
    assert_eq!(dirty.status.code(), Some(1));
    assert!(dirty.stdout.is_empty());
}

#[test]
fn verify_cli_reads_claim_text_and_reports_matches_with_distinct_exit_codes() {
    let repo = Repo::new();
    let exact = repo.claim();
    let glob = create_claim(&Options::new(repo.path(), WORKFLOW, "u*")).unwrap();
    let blanket = create_claim(&Options::new(repo.path(), WORKFLOW, "*")).unwrap();
    let stale = exact.replace("sha256:", "sha256:0");
    for (body, scope, reason) in [
        (exact.as_str(), Some("unit"), "matched"),
        (glob.as_str(), Some("u*"), "matched"),
        (blanket.as_str(), Some("*"), "matched"),
        (stale.as_str(), None, "no_matching_claim"),
        ("<!-- already-tested:v1 nope -->", None, "no_matching_claim"),
        ("No claim.", None, "missing_claim"),
    ] {
        let args = [
            "verify",
            "--workflow",
            WORKFLOW,
            "--check",
            "unit",
            "--json",
        ];
        let result = repo.cli_input(&args, body.as_bytes());
        assert_eq!(result.status.code(), Some(i32::from(scope.is_none())));
        assert!(result.stderr.is_empty());
        let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(report["skip"], scope.is_some());
        assert_eq!(report["reason"], reason);
        assert_eq!(report["workflow"], WORKFLOW);
        assert_eq!(report["check"], "unit");
        assert_eq!(report["matched_check"], serde_json::json!(scope));
        repo.write(".git/claim.md", body);
        let mut from_file = args.to_vec();
        from_file.extend(["--body-file", ".git/claim.md"]);
        let result = repo.cli(&from_file);
        assert_eq!(result.status.code(), Some(i32::from(scope.is_none())));
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&result.stdout).unwrap(),
            report
        );
    }
    let args = ["verify", "--workflow", WORKFLOW, "--check", "unit"];
    let result = repo.cli_input(&args, exact.as_bytes());
    assert!(result.status.success());
    assert!(result.stderr.is_empty());
    assert!(
        String::from_utf8(result.stdout)
            .unwrap()
            .contains("Matched scope: unit")
    );
    let result = repo.cli_input(&args, stale.as_bytes());
    assert_eq!(result.status.code(), Some(1));
    assert!(result.stderr.is_empty());
    assert!(
        String::from_utf8(result.stdout)
            .unwrap()
            .contains("Run CI normally.")
    );
    let result = repo.cli_input(
        &["verify", "--workflow", WORKFLOW, "--json"],
        blanket.as_bytes(),
    );
    assert!(result.status.success());
    let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["check"], "*");
    assert_eq!(report["matched_check"], "*");
}

#[test]
fn github_ci_policy_is_shared_by_the_library_and_cli_without_changing_v1_bytes() {
    let repo = Repo::new();
    let claim = repo.claim();
    let mut options = repo.options();
    options.ci = Ci::GitHubActions;
    assert_eq!(create_claim(&options).unwrap(), claim);
    assert!(verify_claim(Some(&claim), &options).unwrap());
    for ci in ["auto", "github-actions"] {
        let result = repo.cli(&[
            "claim",
            "--ci",
            ci,
            "--workflow",
            WORKFLOW,
            "--check",
            "unit",
            "--raw",
        ]);
        assert!(result.status.success());
        assert_eq!(String::from_utf8(result.stdout).unwrap().trim_end(), claim);
        let result = repo.cli_input(
            &[
                "verify",
                "--ci",
                ci,
                "--workflow",
                WORKFLOW,
                "--check",
                "unit",
            ],
            claim.as_bytes(),
        );
        assert!(result.status.success());
    }
}

#[test]
fn ci_defaults_to_github_and_preserves_the_action_compatibility_entry_point() {
    let repo = Repo::new();
    let head = repo.git(&["rev-parse", "HEAD"]);
    for args in [
        vec!["ci"],
        vec!["ci", "--ci", "auto"],
        vec!["ci", "--ci", "github-actions"],
        vec!["action"],
    ] {
        let (result, output) = repo.github(&args, serde_json::json!(repo.claim()), &head, &[]);
        assert!(result.status.success(), "{args:?}");
        assert_eq!(output, "skip=true\nsignature=none\npayload=\n", "{args:?}");
    }
}

#[test]
fn ci_policy_is_shared_by_the_library_and_cli_without_changing_v1_bytes() {
    let repo = Repo::new();
    repo.write("azure-pipelines.yml", "steps: []\n");
    repo.commit();
    let mut options = Options::new(repo.path(), "azure-pipelines.yml", "unit");
    assert!(
        create_claim(&options)
            .unwrap_err()
            .to_string()
            .contains(".github/workflows/")
    );
    options.ci = Ci::AzurePipelines;
    let claim = create_claim(&options).unwrap();
    assert!(verify_claim(Some(&claim), &options).unwrap());
    let args = [
        "claim",
        "--workflow",
        "azure-pipelines.yml",
        "--check",
        "unit",
        "--raw",
    ];
    assert!(!repo.cli(&args).status.success());
    let mut explicit = args.to_vec();
    explicit.extend(["--ci", "azure-pipelines"]);
    let result = repo.cli(&explicit);
    assert!(result.status.success());
    assert_eq!(String::from_utf8(result.stdout).unwrap().trim_end(), claim);
    let result = repo.cli_input(
        &[
            "verify",
            "--ci",
            "azure-pipelines",
            "--workflow",
            "azure-pipelines.yml",
            "--check",
            "unit",
        ],
        claim.as_bytes(),
    );
    assert!(result.status.success());
    options.workflow = WORKFLOW.into();
    assert_eq!(create_claim(&options).unwrap(), repo.claim());
    options.ci = Ci::GitHubActions;
    assert_eq!(create_claim(&options).unwrap(), repo.claim());
}

#[test]
fn github_ci_accepts_shared_options_without_overriding_the_executing_workflow() {
    let repo = Repo::new();
    let head = repo.git(&["rev-parse", "HEAD"]);
    let mut options = repo.options();
    options.check = "lint".into();
    options.files = vec!["src/**".into()];
    let claim = create_claim(&options).unwrap();
    repo.write(".git/ci-body.md", claim);
    let (result, output) = repo.github(
        &[
            "ci",
            "--check",
            "lint",
            "--files",
            "src/**",
            "--workflow",
            WORKFLOW,
            "--body-file",
            ".git/ci-body.md",
        ],
        serde_json::Value::Null,
        &head,
        &[("INPUT_FILES", Some("missing"))],
    );
    assert!(result.status.success());
    assert_eq!(output, "skip=true\nsignature=none\npayload=\n");
    for extra in [
        vec!["--workflow", ".github/workflows/other.yml"],
        vec!["--check", ""],
        vec!["--json"],
    ] {
        let mut args = vec!["ci"];
        args.extend(extra);
        let (result, output) = repo.github(&args, serde_json::json!(repo.claim()), &head, &[]);
        assert!(result.status.success());
        assert_eq!(output, "skip=false\nsignature=none\npayload=\n");
    }
}

/// Split the Azure adapter's output into its skip decision and log message.
fn azure_decision(result: &Output) -> (bool, String) {
    let output = String::from_utf8(result.stdout.clone()).unwrap();
    let (message, skip) = output
        .strip_prefix("already-tested: ")
        .and_then(|rest| rest.split_once("\n##vso[task.setvariable variable=skip;isOutput=true]"))
        .unwrap_or_else(|| panic!("unexpected output: {output}"));
    assert!(!message.contains("##"), "{message}");
    let skip = match skip {
        "true\n" => true,
        "false\n" => false,
        _ => panic!("unexpected output: {output}"),
    };
    (skip, message.to_owned())
}

#[test]
fn azure_verifies_the_queued_merge_not_pr_head_or_checkout() {
    let repo = Repo::new();
    repo.write("azure-pipelines.yml", "steps:\n- script: ./script/ci\n");
    let base = repo.commit();
    repo.write("src/add.rs", "tested source\n");
    let source = repo.commit();
    let mut options = Options::new(repo.path(), "azure-pipelines.yml", "unit");
    options.ci = Ci::AzurePipelines;
    let full_claim = create_claim(&options).unwrap();
    options.files = vec!["src/**".into()];
    let claim = create_claim(&options).unwrap();
    repo.git(&["checkout", "-qb", "target", &base]);
    repo.write("README.md", "target-only changes\n");
    repo.commit();
    repo.git(&["merge", "--no-ff", "-qm", "Merge source", &source]);
    let merge = repo.git(&["rev-parse", "HEAD"]);
    repo.write("README.md", "dirty checkout\n");
    let status = repo.git(&["status", "--porcelain"]);
    let index = fs::read(repo.path().join(".git/index")).unwrap();
    let result = repo.azure(
        claim.as_bytes(),
        &[],
        &["--check", "unit", "--files", "src/**"],
    );
    assert!(result.status.success());
    assert!(result.stderr.is_empty());
    assert!(azure_decision(&result).0);
    assert_eq!(repo.git(&["status", "--porcelain"]), status);
    assert_eq!(fs::read(repo.path().join(".git/index")).unwrap(), index);
    let result = repo.azure(full_claim.as_bytes(), &[], &["--check", "unit"]);
    assert!(result.status.success());
    assert!(!azure_decision(&result).0);
    repo.write("src/target.rs", "untested target change\n");
    repo.commit();
    let result = repo.azure(
        claim.as_bytes(),
        &[],
        &["--check", "unit", "--files", "src/**"],
    );
    assert!(result.status.success());
    assert!(!azure_decision(&result).0);
    let merge_claim = create_claim(&options).unwrap();
    repo.write(
        "azure-pipelines.yml",
        "steps:\n- script: ./script/changed\n",
    );
    repo.commit();
    let result = repo.azure(
        merge_claim.as_bytes(),
        &[],
        &["--check", "unit", "--files", "src/**"],
    );
    assert!(result.status.success());
    assert!(!azure_decision(&result).0);
    repo.git(&["checkout", "-qb", "new-source", &source]);
    repo.write("src/add.rs", "newer PR source\n");
    repo.commit();
    let newer_claim = create_claim(&options).unwrap();
    let result = repo.azure(
        newer_claim.as_bytes(),
        &[("BUILD_SOURCEVERSION", Some(&merge))],
        &["--check", "unit", "--files", "src/**"],
    );
    assert!(result.status.success());
    assert!(!azure_decision(&result).0);
}

#[test]
fn azure_matches_scopes_and_runs_ci_on_errors_payloads_and_required_signatures() {
    let repo = Repo::new();
    repo.write("azure-pipelines.yml", "steps: []\n");
    repo.commit();
    let mut options = Options::new(repo.path(), "azure-pipelines.yml", "test-*");
    options.ci = Ci::AzurePipelines;
    options.files = vec!["src/**".into()];
    let claim = create_claim(&options).unwrap();
    options.payload = Some(already_tested::payload::digest(b"slow-test\n"));
    let payload_claim = create_claim(&options).unwrap();
    repo.write(".git/azure-claim.md", &claim);
    let result = repo.azure(
        b"",
        &[],
        &[
            "--check",
            "test-linux",
            "--files",
            "src/**",
            "--body-file",
            ".git/azure-claim.md",
        ],
    );
    assert!(result.status.success());
    assert!(result.stderr.is_empty());
    assert!(azure_decision(&result).0);
    // The template passes the check and files as INPUT_CHECK and INPUT_FILES, like the Action.
    let inputs = [
        ("INPUT_CHECK", Some("test-linux")),
        ("INPUT_FILES", Some("\nsrc/**\n")),
    ];
    assert!(azure_decision(&repo.azure(claim.as_bytes(), &inputs, &[])).0);
    assert!(!azure_decision(&repo.azure(claim.as_bytes(), &inputs[..1], &[])).0);
    for (input, extra, message) in [
        (
            claim.as_bytes(),
            vec![],
            "Matching claim; duplicate tests may be skipped.",
        ),
        (
            b"No claim.".as_slice(),
            vec![],
            "No verified claim; run CI normally.",
        ),
        (
            claim.as_bytes(),
            vec![("BUILD_REASON", Some("Manual"))],
            "Not an Azure Repos PR build; run CI normally.",
        ),
        (
            payload_claim.as_bytes(),
            vec![],
            "Matching claim with a payload, which Azure Pipelines doesn't support; run CI normally.",
        ),
        (
            claim.as_bytes(),
            vec![("BUILD_SOURCEVERSION", None)],
            "BUILD_SOURCEVERSION is missing or is not a full commit ID. Running CI normally.",
        ),
    ] {
        let result = repo.azure(
            input,
            &extra,
            &["--check", "test-linux", "--files", "src/**"],
        );
        assert_eq!(azure_decision(&result).1, message, "{extra:?}");
    }
    for (input, extra, args) in [
        (claim.as_bytes(), vec![], vec![]),
        (b"No claim.".as_slice(), vec![], vec![]),
        (b"<!-- already-tested:v1 nope -->", vec![], vec![]),
        (b"\xff", vec![], vec![]),
        (
            claim.as_bytes(),
            vec![("BUILD_REASON", Some("Manual"))],
            vec![],
        ),
        (claim.as_bytes(), vec![("BUILD_REASON", None)], vec![]),
        (
            claim.as_bytes(),
            vec![("BUILD_REPOSITORY_PROVIDER", Some("GitHub"))],
            vec![],
        ),
        (
            claim.as_bytes(),
            vec![("BUILD_SOURCEVERSION", None)],
            vec![],
        ),
        (
            claim.as_bytes(),
            vec![(
                "BUILD_SOURCEVERSION",
                Some("0000000000000000000000000000000000000000"),
            )],
            vec![],
        ),
        (claim.as_bytes(), vec![], vec!["--workflow", "../bad.yml"]),
        (claim.as_bytes(), vec![], vec!["--body-file", "missing"]),
        (claim.as_bytes(), vec![], vec!["--files", "missing"]),
        (claim.as_bytes(), vec![], vec!["--check", "bad-["]),
        (claim.as_bytes(), vec![], vec!["--json"]),
        (claim.as_bytes(), vec![], vec!["--raw"]),
        (claim.as_bytes(), vec![], vec!["--sign"]),
        (claim.as_bytes(), vec![], vec!["--no-sign"]),
        (claim.as_bytes(), vec![], vec!["--payload", "missing"]),
        (claim.as_bytes(), vec![], vec!["--payload-ref", "refs/ci"]),
        (payload_claim.as_bytes(), vec![], vec![]),
        (
            claim.as_bytes(),
            vec![("INPUT_REQUIRE_SIGNATURE", Some("true"))],
            vec![],
        ),
        (
            claim.as_bytes(),
            vec![("INPUT_REQUIRE_SIGNATURE", Some("invalid"))],
            vec![],
        ),
    ] {
        let result = repo.azure(input, &extra, &args);
        assert!(result.status.success(), "{extra:?} {args:?}");
        assert!(!azure_decision(&result).0, "{extra:?} {args:?}");
    }
    let result = repo.azure(&vec![b'x'; 1024 * 1024 + 1], &[], &[]);
    assert!(result.status.success());
    assert!(!azure_decision(&result).0);
}

/// Returns the template's inline PowerShell step that contains `marker`, without its indentation.
#[cfg(windows)]
fn azure_template_script(marker: &str) -> String {
    let template = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("templates/azure-pipelines.yml"),
    )
    .unwrap();
    let lines: Vec<_> = template.lines().collect();
    lines
        .iter()
        .enumerate()
        .filter(|(_, line)| line.trim_end().ends_with("pwsh: |"))
        .map(|(start, line)| {
            let step = line.len() - line.trim_start().len();
            let block: Vec<_> = lines[start + 1..]
                .iter()
                .take_while(|line| {
                    line.is_empty() || line.len() - line.trim_start().len() > step + 2
                })
                .collect();
            let indent = block[0].len() - block[0].trim_start().len();
            block
                .iter()
                .map(|line| format!("{}\n", line.get(indent..).unwrap_or("")))
                .collect::<String>()
        })
        .find(|script| script.contains(marker))
        .unwrap()
}

#[cfg(windows)]
#[test]
fn azure_template_gate_reads_prs_and_keeps_failures_on_normal_ci() {
    let repo = Repo::new();
    repo.write("azure-pipelines.yml", "steps: []\n");
    repo.write("src/add.rs", "tested source\n");
    let head = repo.commit();
    let mut options = Options::new(repo.path(), "azure-pipelines.yml", "unit");
    options.ci = Ci::AzurePipelines;
    let claim = create_claim(&options).unwrap();
    options.files = vec!["src/**".into()];
    let files_claim = create_claim(&options).unwrap();
    repo.write(
        ".git/azure-gate.ps1",
        &azure_template_script("SYSTEM_PULLREQUEST_PULLREQUESTID"),
    );
    for (body, failure, expected, message) in [
        (
            claim.as_str(),
            "",
            true,
            "already-tested: Matching claim; duplicate tests may be skipped.",
        ),
        (
            "No claim.",
            "",
            false,
            "already-tested: No verified claim; run CI normally.",
        ),
        (
            files_claim.as_str(),
            "files",
            true,
            "already-tested: Matching claim; duplicate tests may be skipped.",
        ),
        (
            files_claim.as_str(),
            "",
            false,
            "already-tested: No verified claim; run CI normally.",
        ),
        (
            claim.as_str(),
            "api",
            false,
            "already-tested: Azure verification unavailable; run CI normally.",
        ),
        (
            claim.as_str(),
            "binary",
            false,
            "already-tested: Azure verification unavailable; run CI normally.",
        ),
        (
            claim.as_str(),
            "token",
            false,
            "already-tested: Azure verification unavailable; run CI normally.",
        ),
        (
            claim.as_str(),
            "source",
            false,
            "already-tested: BUILD_SOURCEVERSION is missing or is not a full commit ID. Running CI normally.",
        ),
        (
            claim.as_str(),
            "push",
            false,
            "already-tested: Not an Azure Repos PR build; run CI normally.",
        ),
    ] {
        repo.write(".git/azure-body.md", body);
        let mut command = Command::new("pwsh");
        command
            .args(["-NoProfile", "-Command", r#"
function Invoke-RestMethod {
    param($Uri, $Headers, $TimeoutSec)
    if ($env:TEST_AZURE_FAILURE -eq "api") { throw "API unavailable" }
    if ($Uri -cne "https://dev.azure.com/fixture/project/_apis/git/repositories/repository/pullrequests/7?api-version=7.1" -or
        $Headers.Authorization -cne "Bearer fixture-token" -or $TimeoutSec -ne 30) {
        throw "Unexpected request"
    }
    @{ description = [IO.File]::ReadAllText($env:TEST_AZURE_BODY) }
}
& ./.git/azure-gate.ps1
"#])
            .current_dir(repo.path())
            .env("BUILD_REASON", "PullRequest")
            .env("BUILD_REPOSITORY_PROVIDER", "TfsGit")
            .env("BUILD_SOURCEVERSION", &head)
            .env("SYSTEM_ACCESSTOKEN", "fixture-token")
            .env("SYSTEM_COLLECTIONURI", "https://dev.azure.com/fixture/")
            .env("SYSTEM_TEAMPROJECTID", "project")
            .env("BUILD_REPOSITORY_ID", "repository")
            .env("SYSTEM_PULLREQUEST_PULLREQUESTID", "7")
            .env("ALREADY_TESTED_WORKFLOW", "azure-pipelines.yml")
            .env("ALREADY_TESTED_CHECK", "unit")
            .env("ALREADY_TESTED_FILES", "")
            // Azure's task library deletes INPUT_* step variables; the gate must set its own.
            .env("INPUT_CHECK", "other")
            .env("INPUT_FILES", "missing")
            .env("ALREADY_TESTED_BINARY", env!("CARGO_BIN_EXE_already-tested"))
            .env("TEST_AZURE_FAILURE", failure)
            .env("TEST_AZURE_BODY", repo.path().join(".git/azure-body.md"));
        match failure {
            "files" => {
                command.env("ALREADY_TESTED_FILES", "src/**");
            }
            "binary" => {
                command.env("ALREADY_TESTED_BINARY", repo.path().join("missing.exe"));
            }
            "token" => {
                command.env_remove("SYSTEM_ACCESSTOKEN");
            }
            "source" => {
                command.env_remove("BUILD_SOURCEVERSION");
            }
            "push" => {
                command
                    .env("BUILD_REASON", "IndividualCI")
                    .env_remove("SYSTEM_PULLREQUEST_PULLREQUESTID");
            }
            _ => {}
        }
        let result = command.output().unwrap();
        assert!(result.status.success(), "{failure}: {result:?}");
        let output = String::from_utf8(result.stdout)
            .unwrap()
            .replace("\r\n", "\n");
        assert!(output.starts_with("##vso[task.setvariable variable=skip;isOutput=true]false\n"));
        assert_eq!(
            output.contains("##vso[task.setvariable variable=skip;isOutput=true]true\n"),
            expected,
            "{failure}: {output}"
        );
        assert!(
            output.contains(&format!("{message}\n")),
            "{failure}: {output}"
        );
    }
}

#[test]
fn verify_cli_errors_are_distinct_bounded_and_machine_readable() {
    let repo = Repo::new();
    let claim = repo.claim();
    for extra in [
        vec![],
        vec!["--workflow", "bad.yml"],
        vec!["--workflow", ".github/workflows/missing.yml"],
        vec!["--workflow", WORKFLOW, "--check", ""],
        vec!["--workflow", WORKFLOW, "--check", "bad-["],
        vec!["--workflow", WORKFLOW, "--files", "missing"],
        vec!["--workflow", WORKFLOW, "--body-file", "missing"],
        vec!["--workflow", WORKFLOW, "--raw"],
        vec!["--workflow", WORKFLOW, "--command", "echo bad"],
        vec!["--workflow", WORKFLOW, "--summary", "passed"],
        vec!["--workflow", WORKFLOW, "--environment", "untested"],
        vec!["--workflow", WORKFLOW, "--ci", "gitlab"],
        vec!["--workflow", WORKFLOW, "--ci", ""],
        vec!["--workflow"],
        vec!["--typo"],
    ] {
        let mut args = vec!["verify", "--json"];
        args.extend(extra);
        let result = repo.cli_input(&args, claim.as_bytes());
        assert_eq!(result.status.code(), Some(2), "{args:?}");
        assert!(result.stderr.is_empty(), "{args:?}");
        let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(report["skip"], false);
        assert_eq!(report["reason"], "error");
        assert!(report["matched_check"].is_null());
        assert!(!report["message"].as_str().unwrap().is_empty());
    }
    let args = ["verify", "--workflow", WORKFLOW, "--json"];
    for input in [vec![255], vec![b'x'; 1024 * 1024 + 1]] {
        let result = repo.cli_input(&args, &input);
        assert_eq!(result.status.code(), Some(2));
        assert!(result.stderr.is_empty());
        let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(report["reason"], "error");
    }
    let result = repo.cli(&["verify", "--workflow", WORKFLOW, "--body-file", "missing"]);
    assert_eq!(result.status.code(), Some(2));
    assert!(result.stdout.is_empty());
    assert!(
        String::from_utf8(result.stderr)
            .unwrap()
            .starts_with("already-tested:")
    );
    for flag in ["--json", "--body-file=.git/claim.md"] {
        let result = repo.cli(&["claim", "--workflow", WORKFLOW, flag]);
        assert_eq!(result.status.code(), Some(1));
        assert!(result.stdout.is_empty());
    }
    let result = repo.cli_input(
        &["verify", "--workflow", "bad.yml", "--json"],
        b"No supported claim.",
    );
    assert_eq!(result.status.code(), Some(2));
    let empty = Repo::empty("sha1");
    let result = empty.cli_input(&args, b"No supported claim.");
    assert_eq!(result.status.code(), Some(2));
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&result.stdout).unwrap()["reason"],
        "error"
    );
}

#[test]
fn verify_cli_checks_committed_head_and_filters_without_mutating_the_checkout() {
    let repo = Repo::new();
    let mut options = repo.options();
    options.files = vec!["src/**".into()];
    let claim = create_claim(&options).unwrap();
    repo.write(".git/claim.md", &claim);
    repo.write("src/add.rs", "dirty selected input");
    repo.git(&["add", "src/add.rs"]);
    repo.write("README.md", "dirty unselected input");
    let index = fs::read(repo.path().join(".git/index")).unwrap();
    let status = repo.git(&["status", "--porcelain"]);
    let body_path = repo.path().join(".git/claim.md");
    let args = [
        "verify",
        "--workflow",
        WORKFLOW,
        "--check",
        "unit",
        "--files",
        "src/**",
        "--body-file",
        body_path.to_str().unwrap(),
        "--json",
    ];
    let result = Command::new(env!("CARGO_BIN_EXE_already-tested"))
        .args(args)
        .current_dir(repo.path().join("src"))
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stdout)
    );
    assert_eq!(fs::read(repo.path().join(".git/index")).unwrap(), index);
    assert_eq!(repo.git(&["status", "--porcelain"]), status);
    assert_eq!(
        fs::read_to_string(repo.path().join("src/add.rs")).unwrap(),
        "dirty selected input"
    );
    let unfiltered = repo.cli_input(
        &[
            "verify",
            "--workflow",
            WORKFLOW,
            "--check",
            "unit",
            "--json",
        ],
        claim.as_bytes(),
    );
    assert_eq!(unfiltered.status.code(), Some(1));
    repo.commit();
    let stale = repo.cli(&args);
    assert_eq!(stale.status.code(), Some(1));
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&stale.stdout).unwrap()["reason"],
        "no_matching_claim"
    );
}

#[test]
fn cli_disclosure_is_exact_and_display_metadata_is_inert() {
    let repo = Repo::new();
    let claim = repo.claim();
    let commit = repo.git(&["rev-parse", "HEAD"]);
    let parsed: serde_json::Value = serde_json::from_str(
        claim
            .strip_prefix(already_tested::PREFIX)
            .unwrap()
            .strip_suffix(" -->")
            .unwrap(),
    )
    .unwrap();
    let hash = parsed["hash"]
        .as_str()
        .unwrap()
        .strip_prefix("sha256:")
        .unwrap();
    let args = ["claim", "--workflow", WORKFLOW, "--check", "unit"];
    let output = repo.cli(&args);
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!(
            "<details>\n<summary>unit - passed</summary>\n\n- **Workflow:** ` {WORKFLOW} `\n- **Check:** ` unit `\n- **Commit:** ` {commit} `\n- **Content SHA-256:** ` {hash} ` {claim}\n\n</details>\n"
        )
    );
    let command = "echo bad > executed";
    let mut with_metadata = args.to_vec();
    with_metadata.extend([
        "--summary",
        "<passed> & done",
        "--command",
        command,
        "--environment",
        "<host> & `tools` ``",
    ]);
    let output = repo.cli(&with_metadata);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("<summary>&lt;passed&gt; &amp; done</summary>\n\n- **Ran:** ` echo bad > executed `\n- **Environment:** ``` <host> & `tools` `` ```\n"));
    assert!(text.contains(&claim));
    assert!(!repo.path().join("executed").exists());
    let mut raw = args.to_vec();
    raw.push("--raw");
    assert_eq!(repo.cli(&raw).stdout, format!("{claim}\n").as_bytes());
    for option in ["--summary", "--command", "--environment"] {
        for value in ["", "  ", "\u{feff}", "first\nsecond", "first\rsecond"] {
            let mut invalid = args.to_vec();
            invalid.extend([option, value]);
            let output = repo.cli(&invalid);
            assert_eq!(output.status.code(), Some(1));
            assert!(output.stdout.is_empty());
            assert!(
                String::from_utf8(output.stderr)
                    .unwrap()
                    .contains("nonempty single-line")
            );
        }
        let mut invalid = raw.clone();
        invalid.extend([option, "metadata"]);
        let output = repo.cli(&invalid);
        assert_eq!(output.status.code(), Some(1));
        assert!(
            String::from_utf8(output.stderr)
                .unwrap()
                .contains("--raw cannot be combined")
        );
    }
}

#[test]
fn instructions_are_release_matched_offline_and_do_not_need_a_repository() {
    let directory = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_already-tested"))
        .args(["agent-instructions", "show"])
        .current_dir(directory.path())
        .env("PATH", "")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        include_str!("../assets/agent-instructions.md")
            .replace("{{VERSION}}", env!("CARGO_PKG_VERSION"))
    );
    for args in [
        vec!["agent-instructions"],
        vec!["agent-instructions", "show", "--workflow", WORKFLOW],
        vec!["agent-instructions", "update"],
        vec!["agent-instructions", "--force"],
        vec!["agent-instructions", "update", "--force", "--force"],
        vec!["agent-instructions", "update", "--path"],
        vec!["agent-instructions", "update", "--path", "--force"],
        vec![
            "agent-instructions",
            "update",
            "--path",
            "a.md",
            "--path=b.md",
        ],
    ] {
        let invalid = Command::new(env!("CARGO_BIN_EXE_already-tested"))
            .args(args)
            .current_dir(directory.path())
            .output()
            .unwrap();
        assert_eq!(invalid.status.code(), Some(1));
        assert!(invalid.stdout.is_empty());
    }
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 0);
}

#[test]
fn instruction_updates_use_the_git_root_and_upgrade_unedited_older_copies() {
    use sha2::{Digest, Sha256};
    let repo = Repo::new();
    repo.write(
        "AGENTS.md",
        "# Project Policy\n\nKeep these instructions.\n",
    );
    repo.write(
        ".github/instructions/project.instructions.md",
        "Existing directory alone does not select Copilot.\n",
    );
    repo.git(&["add", "AGENTS.md"]);
    let index = repo.git(&["diff", "--cached", "--binary"]);
    let head = repo.git(&["rev-parse", "HEAD"]);
    let output = Command::new(env!("CARGO_BIN_EXE_already-tested"))
        .args(["agent-instructions", "update"])
        .current_dir(repo.path().join("src"))
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let path = repo.path().join(".already-tested/agent-instructions.md");
    let contents = fs::read_to_string(&path).unwrap();
    let (header, body) = contents.split_once('\n').unwrap();
    let digest: String = Sha256::digest(body.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    assert_eq!(
        header,
        format!("<!-- already-tested:managed sha256:{digest} -->")
    );
    assert_eq!(
        body.as_bytes(),
        repo.cli(&["agent-instructions", "show"]).stdout
    );
    let modified = fs::metadata(&path).unwrap().modified().unwrap();
    let policy = fs::read_to_string(repo.path().join("AGENTS.md")).unwrap();
    assert!(policy.starts_with("# Project Policy\n\nKeep these instructions.\n"));
    assert!(policy.contains(".already-tested/agent-instructions.md"));
    let policy_modified = fs::metadata(repo.path().join("AGENTS.md"))
        .unwrap()
        .modified()
        .unwrap();
    assert!(repo.cli(&["agent-instructions", "update"]).status.success());
    assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), modified);
    assert_eq!(
        fs::metadata(repo.path().join("AGENTS.md"))
            .unwrap()
            .modified()
            .unwrap(),
        policy_modified
    );
    let older = body.replace(env!("CARGO_PKG_VERSION"), "0.1.0");
    let digest: String = Sha256::digest(older.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    repo.write(
        ".already-tested/agent-instructions.md",
        format!("<!-- already-tested:managed sha256:{digest} -->\n{older}"),
    );
    assert!(repo.cli(&["agent-instructions", "update"]).status.success());
    assert_eq!(fs::read_to_string(&path).unwrap(), contents);
    assert_eq!(repo.git(&["diff", "--cached", "--binary"]), index);
    assert_eq!(repo.git(&["rev-parse", "HEAD"]), head);
    assert_eq!(
        fs::read_to_string(repo.path().join("AGENTS.md")).unwrap(),
        policy
    );
}

#[test]
fn instruction_updates_detect_copilot_and_preserve_both_project_policies() {
    let repo = Repo::new();
    repo.write("AGENTS.md", "# Agent Policy\n\nDo not change this file.\n");
    let policy = "# Copilot Policy\n\nKeep this policy without a final newline.";
    repo.write(".github/copilot-instructions.md", policy);
    let output = repo.cli(&["agent-instructions", "update"]);
    assert!(output.status.success(), "{output:?}");
    let relative = ".github/instructions/already-tested.instructions.md";
    let path = repo.path().join(relative);
    let contents = fs::read_to_string(&path).unwrap();
    let wrapped = contents
        .strip_prefix("---\napplyTo: \"**\"\n---\n\n")
        .unwrap();
    assert_eq!(
        wrapped.split_once('\n').unwrap().1.as_bytes(),
        repo.cli(&["agent-instructions", "show"]).stdout
    );
    assert!(!repo.path().join(".already-tested").exists());
    let updated = fs::read_to_string(repo.path().join(".github/copilot-instructions.md")).unwrap();
    assert!(updated.starts_with(policy));
    assert!(updated.contains(relative));
    assert_eq!(
        fs::read_to_string(repo.path().join("AGENTS.md")).unwrap(),
        "# Agent Policy\n\nDo not change this file.\n"
    );
    let modified = fs::metadata(&path).unwrap().modified().unwrap();
    assert!(repo.cli(&["agent-instructions", "update"]).status.success());
    assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), modified);
    repo.write(
        relative,
        contents.replacen("applyTo: \"**\"", "applyTo: \"src/**\"", 1),
    );
    assert_eq!(
        repo.cli(&["agent-instructions", "update"]).status.code(),
        Some(1)
    );
    assert!(
        repo.cli(&["agent-instructions", "update", "--force"])
            .status
            .success()
    );
    assert_eq!(fs::read_to_string(path).unwrap(), contents);
    assert_eq!(
        fs::read_to_string(repo.path().join(".github/copilot-instructions.md")).unwrap(),
        updated
    );
}

#[test]
fn instruction_paths_override_detection_and_refresh_only_the_owned_reference() {
    for copilot in [false, true] {
        let repo = Repo::new();
        let policy = if copilot {
            ".github/copilot-instructions.md"
        } else {
            "AGENTS.md"
        };
        let original = "# Project Policy\n\nKeep all handwritten content.\n";
        repo.write(policy, original);
        let output = Command::new(env!("CARGO_BIN_EXE_already-tested"))
            .args(["agent-instructions", "update", "--path", "docs/local-ci.md"])
            .current_dir(repo.path().join("src"))
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let first = fs::read(repo.path().join("docs/local-ci.md")).unwrap();
        assert!(!repo.path().join(".already-tested").exists());
        assert!(!repo.path().join(".github/instructions").exists());
        assert!(
            repo.cli(&["agent-instructions", "update", "--path=docs/new-ci.md"])
                .status
                .success()
        );
        let updated = fs::read_to_string(repo.path().join(policy)).unwrap();
        assert!(updated.starts_with(original));
        assert!(updated.contains("docs/new-ci.md"));
        assert!(!updated.contains("docs/local-ci.md"));
        assert_eq!(
            updated.matches("<!-- already-tested:reference -->").count(),
            1
        );
        assert_eq!(
            fs::read(repo.path().join("docs/local-ci.md")).unwrap(),
            first
        );
        assert_eq!(fs::read(repo.path().join("docs/new-ci.md")).unwrap(), first);
        if copilot {
            assert!(!repo.path().join("AGENTS.md").exists());
        }
    }
}

#[test]
fn instruction_paths_cannot_escape_the_worktree_or_replace_policy_or_git_files() {
    let repo = Repo::new();
    let outside = Repo::new();
    let absolute = outside.path().join("outside.md");
    let status = repo.git(&["status", "--porcelain"]);
    let config = fs::read(repo.path().join(".git/config")).unwrap();
    for path in [
        "",
        ".",
        "../outside.md",
        "docs/../outside.md",
        ".git/config",
        ".GIT/new.md",
        "AGENTS.md",
        ".github/copilot-instructions.md",
        "docs/invalid\npath.md",
        absolute.to_str().unwrap(),
    ] {
        let output = repo.cli(&["agent-instructions", "update", "--path", path, "--force"]);
        assert_eq!(output.status.code(), Some(1), "{path}: {output:?}");
        assert!(output.stdout.is_empty());
    }
    assert!(!absolute.exists());
    assert_eq!(repo.git(&["status", "--porcelain"]), status);
    assert_eq!(fs::read(repo.path().join(".git/config")).unwrap(), config);
}

#[test]
fn instruction_updates_leave_invalid_policy_untouched_even_with_force() {
    for policy in ["AGENTS.md", ".github/copilot-instructions.md"] {
        for bytes in [
            b"<!-- already-tested:reference -->\nIncomplete reference.\n".to_vec(),
            vec![0xff],
        ] {
            let repo = Repo::new();
            repo.write(policy, &bytes);
            assert_eq!(
                repo.cli(&["agent-instructions", "update", "--force"])
                    .status
                    .code(),
                Some(1)
            );
            assert_eq!(fs::read(repo.path().join(policy)).unwrap(), bytes);
            assert!(!repo.path().join(".already-tested").exists());
            assert!(!repo.path().join(".github/instructions").exists());
        }
    }
}

#[test]
fn instruction_updates_refuse_local_edits_unless_explicitly_forced() {
    let repo = Repo::new();
    assert!(repo.cli(&["agent-instructions", "update"]).status.success());
    assert!(
        fs::read_to_string(repo.path().join("AGENTS.md"))
            .unwrap()
            .contains(".already-tested/agent-instructions.md")
    );
    let path = repo.path().join(".already-tested/agent-instructions.md");
    let original = fs::read(&path).unwrap();
    let mut edited = original.clone();
    edited.extend_from_slice(b"\nCustom project policy.\n");
    for bytes in [edited, b"unrecognized instructions\n".to_vec(), vec![0xff]] {
        repo.write(".already-tested/agent-instructions.md", &bytes);
        let output = repo.cli(&["agent-instructions", "update"]);
        assert_eq!(output.status.code(), Some(1));
        assert!(
            String::from_utf8(output.stderr)
                .unwrap()
                .contains("--force")
        );
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert!(
            repo.cli(&["agent-instructions", "update", "--force"])
                .status
                .success()
        );
        assert_eq!(fs::read(&path).unwrap(), original);
    }
}

#[test]
fn instruction_updates_reject_nonregular_directories_and_destinations() {
    for parent_file in [true, false] {
        let repo = Repo::new();
        if parent_file {
            repo.write(".already-tested", "keep parent file\n");
        } else {
            repo.write(
                ".already-tested/agent-instructions.md/keep",
                "keep directory\n",
            );
        }
        for force in [false, true] {
            let args = if force {
                vec!["agent-instructions", "update", "--force"]
            } else {
                vec!["agent-instructions", "update"]
            };
            assert_eq!(repo.cli(&args).status.code(), Some(1));
        }
        if parent_file {
            assert_eq!(
                fs::read(repo.path().join(".already-tested")).unwrap(),
                b"keep parent file\n"
            );
        } else {
            assert!(
                repo.path()
                    .join(".already-tested/agent-instructions.md")
                    .is_dir()
            );
        }
    }
}

#[test]
#[cfg(unix)]
fn instruction_updates_never_follow_symlinked_directories_or_files() {
    use std::os::unix::fs::symlink;
    for directory_link in [true, false] {
        let repo = Repo::new();
        let outside = Repo::new();
        let target = outside.path().join("agent-instructions.md");
        outside.write("agent-instructions.md", b"outside policy\n");
        let files = fs::read_dir(outside.path()).unwrap().count();
        if directory_link {
            symlink(outside.path(), repo.path().join(".already-tested")).unwrap();
        } else {
            repo.write(".already-tested/keep", "keep directory\n");
            symlink(
                &target,
                repo.path().join(".already-tested/agent-instructions.md"),
            )
            .unwrap();
        }
        for args in [
            vec!["agent-instructions", "update"],
            vec!["agent-instructions", "update", "--force"],
        ] {
            assert_eq!(repo.cli(&args).status.code(), Some(1));
        }
        assert_eq!(fs::read(&target).unwrap(), b"outside policy\n");
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), files);
    }
    for link in [
        "AGENTS.md",
        ".github/copilot-instructions.md",
        ".github/instructions",
        "docs/linked",
    ] {
        let repo = Repo::new();
        let outside = Repo::new();
        outside.write("policy.md", b"outside policy\n");
        let directory_link = link == ".github/instructions" || link == "docs/linked";
        if link == ".github/instructions" {
            repo.write(".github/copilot-instructions.md", "# Copilot Policy\n");
        }
        if link == "docs/linked" {
            repo.write("docs/keep", "keep parent directory\n");
        }
        let target = if directory_link {
            outside.path().to_path_buf()
        } else {
            outside.path().join("policy.md")
        };
        symlink(&target, repo.path().join(link)).unwrap();
        let status = repo.git(&["status", "--porcelain"]);
        let output = if link == "docs/linked" {
            repo.cli(&[
                "agent-instructions",
                "update",
                "--path",
                "docs/linked/guide.md",
                "--force",
            ])
        } else {
            repo.cli(&["agent-instructions", "update", "--force"])
        };
        assert_eq!(output.status.code(), Some(1), "{link}: {output:?}");
        assert_eq!(repo.git(&["status", "--porcelain"]), status);
        assert_eq!(
            fs::read(outside.path().join("policy.md")).unwrap(),
            b"outside policy\n"
        );
        assert!(!outside.path().join("guide.md").exists());
    }
}

#[test]
fn library_cli_and_action_complete_source_and_description_edit_round_trip() {
    let repo = Repo::new();
    let source = repo.git(&["rev-parse", "HEAD"]);
    let output = repo.cli(&["claim", "--workflow", WORKFLOW, "--check", "unit"]);
    assert!(output.status.success());
    let body = String::from_utf8(output.stdout).unwrap();
    assert!(verify_claim(Some(&body), &repo.options()).unwrap());
    let (result, output) = repo.action(body.clone().into(), &source, &[]);
    assert!(result.status.success());
    assert_eq!(output, "skip=true\nsignature=none\npayload=\n");
    let (result, output) = repo.action("Tests passed".into(), &source, &[]);
    assert!(result.status.success());
    assert_eq!(output, "skip=false\nsignature=none\npayload=\n");
    repo.write("src/add.rs", "changed committed source");
    let changed = repo.commit();
    let (result, output) = repo.action(body.into(), &changed, &[]);
    assert!(result.status.success());
    assert_eq!(output, "skip=false\nsignature=none\npayload=\n");
    let fresh = repo.claim();
    let (result, output) = repo.action(fresh.into(), &changed, &[]);
    assert!(result.status.success());
    assert_eq!(output, "skip=true\nsignature=none\npayload=\n");
}

#[test]
fn action_verifies_queued_merge_content_not_pr_head_or_checkout() {
    for (path, content) in [
        ("src/base.rs", Some("new base source\n")),
        ("src/add.rs", Some("changed base source\n")),
        ("README.md", None),
    ] {
        let repo = Repo::new();
        let base = repo.git(&["rev-parse", "HEAD"]);
        repo.write("src/pr.rs", "PR source\n");
        let source = repo.commit();
        let claim = repo.claim();
        repo.git(&["checkout", "-qb", "target", &base]);
        if let Some(content) = content {
            repo.write(path, content);
        } else {
            repo.git(&["rm", "--", path]);
        }
        repo.commit();
        repo.git(&["merge", "--no-ff", "-qm", "Merge PR", &source]);
        let merged = repo.git(&["rev-parse", "HEAD"]);
        let merged_claim = repo.claim();
        repo.git(&["checkout", "-q", "--detach", &source]);
        let index = fs::read(repo.path().join(".git/index")).unwrap();
        let status = repo.git(&["status", "--porcelain"]);
        let summary = repo.path().join(".git/summary");
        for (body, expected) in [
            (claim, "skip=false\nsignature=none\npayload=\n"),
            (merged_claim, "skip=true\nsignature=none\npayload=\n"),
        ] {
            repo.write(".git/summary", "");
            let (result, output) = repo.action(
                body.into(),
                &source,
                &[
                    ("GITHUB_SHA", Some(&merged)),
                    ("GITHUB_WORKFLOW_SHA", Some(&merged)),
                    ("GITHUB_STEP_SUMMARY", Some(summary.to_str().unwrap())),
                ],
            );
            assert!(result.status.success());
            assert_eq!(output, expected, "{path}");
            assert!(fs::read_to_string(&summary).unwrap().contains(&merged));
        }
        assert_eq!(repo.git(&["rev-parse", "HEAD"]), source);
        assert_eq!(repo.git(&["status", "--porcelain"]), status);
        assert_eq!(fs::read(repo.path().join(".git/index")).unwrap(), index);
    }
}

#[test]
fn action_reuses_claims_for_equivalent_merge_content_and_unselected_base_changes() {
    for filtered in [false, true] {
        let repo = Repo::new();
        let base = repo.git(&["rev-parse", "HEAD"]);
        repo.write("src/pr.rs", "PR source\n");
        let source = repo.commit();
        let mut options = repo.options();
        let files = if filtered { "src/**" } else { "" };
        if filtered {
            options.files = vec![files.into()];
        }
        let claim = create_claim(&options).unwrap();
        repo.git(&["checkout", "-qb", "target", &base]);
        if filtered {
            repo.write("README.md", "unselected base changes\n");
            repo.commit();
        } else {
            repo.git(&["commit", "--allow-empty", "-qm", "Base metadata"]);
        }
        repo.git(&["merge", "--no-ff", "-qm", "Merge PR", &source]);
        let merged = repo.git(&["rev-parse", "HEAD"]);
        let (result, output) = repo.action(
            claim.into(),
            &source,
            &[("GITHUB_SHA", Some(&merged)), ("INPUT_FILES", Some(files))],
        );
        assert!(result.status.success());
        assert_eq!(output, "skip=true\nsignature=none\npayload=\n");
    }
}

#[test]
fn blanket_claim_defaults_round_trip_without_inferring_blanket_from_named_claims() {
    let repo = Repo::new();
    let source = repo.git(&["rev-parse", "HEAD"]);
    let default = repo.cli(&["claim", "--workflow", WORKFLOW]);
    assert!(default.status.success());
    let explicit = repo.cli(&["claim", "--workflow", WORKFLOW, "--check", "*"]);
    assert!(explicit.status.success());
    assert_eq!(default.stdout, explicit.stdout);
    let body = String::from_utf8(default.stdout).unwrap();
    assert!(verify_claim(Some(&body), &Options::new(repo.path(), WORKFLOW, "*")).unwrap());
    let unit = repo.claim();
    for (claim, check, expected) in [
        (body.as_str(), None, true),
        (body.as_str(), Some("*"), true),
        (body.as_str(), Some("unit"), true),
        (unit.as_str(), None, false),
        (unit.as_str(), Some("unit"), true),
        ("No claim.", None, false),
        (body.as_str(), Some("unit*"), true),
        (body.as_str(), Some(""), true),
    ] {
        let (result, output) = repo.action(claim.into(), &source, &[("INPUT_CHECK", check)]);
        assert!(result.status.success());
        assert_eq!(
            output,
            format!("skip={expected}\nsignature=none\npayload=\n")
        );
    }
    repo.write("src/add.rs", "changed source");
    let changed = repo.commit();
    let (result, output) = repo.action(body.into(), &changed, &[("INPUT_CHECK", None)]);
    assert!(result.status.success());
    assert_eq!(output, "skip=false\nsignature=none\npayload=\n");
}

#[test]
fn check_globs_require_full_scope_coverage_in_both_directions() {
    let repo = Repo::new();
    for (claim, gate, expected) in [
        ("*", "test-linux", true),
        ("test-*", "test-linux", true),
        ("test-*", "test-l*", true),
        ("test-linux", "test-*", false),
        ("test-l*", "test-*", false),
        ("test-*", "*", false),
        ("test-*", "lint-*", false),
        ("test-?", "test-[lm]", true),
        ("test-[lm]", "test-?", false),
        ("test-[lm]*", "test-linux", true),
        ("test-[lm]*", "test-[lw]*", false),
        ("test-[!w]*", "test-[lm]*", true),
        ("test-[!w]*", "test-*", false),
        ("{test,lint}-*", "test-*", true),
        ("test-*", "{test,lint}-*", false),
        ("test-*x", "test-x*", false),
        ("**", "*", true),
        ("test/*", "test/linux/*", true),
        ("test/*", "lint/*", false),
        ("?", "[a-z]", true),
        ("[a-z]", "?", false),
    ] {
        let claim = create_claim(&Options::new(repo.path(), WORKFLOW, claim)).unwrap();
        assert_eq!(
            verify_claim(Some(&claim), &Options::new(repo.path(), WORKFLOW, gate)).unwrap(),
            expected,
            "{claim} -> {gate}"
        );
    }
}

#[test]
fn glob_claims_keep_canonical_hash_binding_and_never_union_partial_claims() {
    let repo = Repo::new();
    let claim = create_claim(&Options::new(repo.path(), WORKFLOW, "test-*")).unwrap();
    let gate = Options::new(repo.path(), WORKFLOW, "test-linux");
    for invalid in [
        claim.replace("\"check\":", "\"check\": "),
        claim.replace("\"check\":\"test-*\"", "\"check\":\"*\""),
        claim.replace("sha256:", "sha256:0"),
        claim.replace(" -->", "oops -->"),
        claim.replace(":v1 ", ":v2 "),
    ] {
        assert!(!verify_claim(Some(&invalid), &gate).unwrap(), "{invalid}");
    }
    let partial = ["test-linux", "test-windows"]
        .map(|check| create_claim(&Options::new(repo.path(), WORKFLOW, check)).unwrap())
        .join("\n");
    assert!(
        !verify_claim(
            Some(&partial),
            &Options::new(repo.path(), WORKFLOW, "test-*")
        )
        .unwrap()
    );
    let source = repo.git(&["rev-parse", "HEAD"]);
    let (result, output) = repo.action(claim.into(), &source, &[("INPUT_CHECK", Some("test-l*"))]);
    assert!(result.status.success());
    assert_eq!(output, "skip=true\nsignature=none\npayload=\n");
}

#[test]
fn verification_checks_later_scopes_and_refreshes_content_between_calls() {
    let repo = Repo::new();
    let gate = Options::new(repo.path(), WORKFLOW, "test-linux");
    let stale = ["test-{linux,a}", "test-{linux,b}"]
        .map(|check| create_claim(&Options::new(repo.path(), WORKFLOW, check)).unwrap())
        .join("\n");
    repo.write("src/add.rs", "changed source");
    repo.commit();
    let fresh = create_claim(&Options::new(repo.path(), WORKFLOW, "test-*")).unwrap();
    let body = format!("{stale}\n{fresh}");
    assert_eq!(
        verify_claim_details(Some(&body), &gate).unwrap(),
        Verification::Matched {
            check: "test-*".into(),
            payload: None,
        }
    );
    repo.write("src/add.rs", "changed again");
    repo.commit();
    assert_eq!(
        verify_claim_details(Some(&body), &gate).unwrap(),
        Verification::NoMatch
    );
    let fresh = create_claim(&Options::new(repo.path(), WORKFLOW, "test-*")).unwrap();
    assert!(verify_claim(Some(&format!("{body}\n{fresh}")), &gate).unwrap());
}

#[test]
fn check_glob_resource_limits_request_normal_ci() {
    let repo = Repo::new();
    let expensive = format!("*a{}", "?".repeat(32));
    assert!(
        create_claim(&Options::new(repo.path(), WORKFLOW, expensive))
            .unwrap_err()
            .to_string()
            .contains("Cannot compile check scope")
    );
    let body = (0..33).map(|id| {
        format!("<!-- already-tested:v1 {{\"workflow\":\"{WORKFLOW}\",\"check\":\"check-{id}\",\"hash\":\"sha256:bad\"}} -->")
    }).collect::<Vec<_>>().join("\n");
    let source = repo.git(&["rev-parse", "HEAD"]);
    let (result, output) = repo.action(body.into(), &source, &[("INPUT_CHECK", None)]);
    assert!(result.status.success());
    assert_eq!(output, "skip=false\nsignature=none\npayload=\n");
    assert!(
        String::from_utf8(result.stdout)
            .unwrap()
            .contains("Too many distinct claim scopes")
    );
}

#[test]
fn blanket_claim_binds_workflow_and_filters_and_never_skips_pushes() {
    let repo = Repo::new();
    let source = repo.git(&["rev-parse", "HEAD"]);
    let mut options = Options::new(repo.path(), WORKFLOW, "test-*");
    options.files = vec!["src/**".into()];
    let claim = create_claim(&options).unwrap();
    let extra = [
        ("INPUT_CHECK", Some("test-linux")),
        ("INPUT_FILES", Some("src/**")),
    ];
    let (result, output) = repo.action(claim.clone().into(), &source, &extra);
    assert!(result.status.success());
    assert_eq!(output, "skip=true\nsignature=none\npayload=\n");
    for overrides in [
        vec![("INPUT_FILES", Some(""))],
        vec![("GITHUB_EVENT_NAME", Some("push"))],
        vec![(
            "GITHUB_WORKFLOW_REF",
            Some("owner/project/.github/workflows/other.yml@refs/heads/master"),
        )],
    ] {
        let mut inputs = extra.to_vec();
        inputs.extend(overrides);
        let (result, output) = repo.action(claim.clone().into(), &source, &inputs);
        assert!(result.status.success());
        assert_eq!(output, "skip=false\nsignature=none\npayload=\n");
    }
    repo.write(WORKFLOW, "name: Changed workflow\n");
    repo.commit();
    let (result, output) = repo.action(claim.into(), &source, &extra);
    assert!(result.status.success());
    assert_eq!(output, "skip=false\nsignature=none\npayload=\n");
}

#[test]
fn action_binds_filters_identity_and_actual_executing_workflow_not_checkout() {
    let repo = Repo::new();
    let mut options = repo.options();
    options.files = vec!["src/**".into()];
    let claim = create_claim(&options).unwrap();
    let source = repo.git(&["rev-parse", "HEAD"]);
    let (result, output) = repo.action(
        claim.clone().into(),
        &source,
        &[("INPUT_FILES", Some("\r\n\u{feff} src/**\u{feff}\r\n\n"))],
    );
    assert!(result.status.success());
    assert_eq!(output, "skip=true\nsignature=none\npayload=\n");
    for extra in [
        vec![],
        vec![
            ("INPUT_CHECK", Some("other")),
            ("INPUT_FILES", Some("src/**")),
        ],
    ] {
        let (result, output) = repo.action(claim.clone().into(), &source, &extra);
        assert!(result.status.success());
        assert_eq!(output, "skip=false\nsignature=none\npayload=\n");
    }
    repo.write(
        "README.md",
        "new base content irrelevant to selected source",
    );
    let base = repo.commit();
    let (result, output) = repo.action(
        claim.clone().into(),
        &source,
        &[
            ("INPUT_FILES", Some("src/**")),
            ("GITHUB_WORKFLOW_SHA", Some(&base)),
        ],
    );
    assert!(result.status.success());
    assert_eq!(output, "skip=true\nsignature=none\npayload=\n");
    repo.write(WORKFLOW, "name: Workflow changed on base\n");
    repo.commit();
    let (result, output) = repo.action(claim.into(), &source, &[("INPUT_FILES", Some("src/**"))]);
    assert!(result.status.success());
    assert_eq!(output, "skip=false\nsignature=none\npayload=\n");
}

#[test]
fn action_summaries_report_exact_glob_and_blanket_matches_without_copying_metadata() {
    let repo = Repo::new();
    let source = repo.git(&["rev-parse", "HEAD"]);
    let summary = repo.path().join(".git/summary");
    let path = summary.to_str().unwrap();
    for (scope, gate, displayed_scope) in [
        ("unit", Some("unit"), "` unit `"),
        ("u*", Some("unit"), "` u* `"),
        ("*", None, "` * `"),
        ("*", Some(""), "` * `"),
        (
            "{unit,<b>|`[x](https://bad.invalid)}",
            Some("unit"),
            "`` {unit,<b>\\|`[x](https://bad.invalid)} ``",
        ),
    ] {
        let claim = create_claim(&Options::new(repo.path(), WORKFLOW, scope)).unwrap();
        let body = format!("<details>DO_NOT_COPY_METADATA</details>\n{claim}");
        repo.write(".git/summary", "Earlier step.\n");
        let (result, output) = repo.action(
            body.into(),
            &source,
            &[("GITHUB_STEP_SUMMARY", Some(path)), ("INPUT_CHECK", gate)],
        );
        assert!(result.status.success());
        assert_eq!(output, "skip=true\nsignature=none\npayload=\n");
        let report = fs::read_to_string(&summary).unwrap();
        assert!(report.starts_with("Earlier step.\n\n### Already Tested\n"));
        assert!(report.contains("Matching local claim; gated work may be skipped."));
        let workflow_commit = repo.git(&["rev-parse", "HEAD"]);
        assert!(report.contains(&format!(
            "| Workflow | [` {WORKFLOW} `](https://github.com/owner/project/blob/{workflow_commit}/{WORKFLOW}) |"
        )));
        let displayed_gate = if gate.is_none_or(str::is_empty) {
            "` * `"
        } else {
            "` unit `"
        };
        assert!(report.contains(&format!("| Gate | {displayed_gate} |")));
        assert!(report.contains(&format!(
            "| Source commit | [` {source} `](https://github.com/owner/project/commit/{source}) |"
        )));
        assert!(report.contains(&format!("| Matched claim | {displayed_scope} |")));
        assert!(report.contains("Claims are trusted statements, not proof that tests ran."));
        assert!(!report.contains("DO_NOT_COPY_METADATA"));
    }
    // Without a plausible repository, values are shown without links.
    let claim = create_claim(&Options::new(repo.path(), WORKFLOW, "unit")).unwrap();
    for repository in [None, Some("owner/project](https://bad.invalid)")] {
        repo.write(".git/summary", "");
        let (result, _) = repo.action(
            claim.clone().into(),
            &source,
            &[
                ("GITHUB_STEP_SUMMARY", Some(path)),
                ("GITHUB_REPOSITORY", repository),
            ],
        );
        assert!(result.status.success());
        let report = fs::read_to_string(&summary).unwrap();
        assert!(
            report.contains(&format!("| Workflow | ` {WORKFLOW} ` |")),
            "{report}"
        );
        assert!(
            report.contains(&format!("| Source commit | ` {source} ` |")),
            "{report}"
        );
        assert!(!report.contains("bad.invalid"), "{report}");
    }
}

#[test]
fn action_summaries_explain_fallbacks_without_guessing_why_a_claim_is_stale() {
    let repo = Repo::new();
    let claim = repo.claim();
    repo.write("src/add.rs", "changed source");
    let source = repo.commit();
    let summary = repo.path().join(".git/summary");
    let path = summary.to_str().unwrap();
    for body in ["No claim.", claim.as_str()] {
        repo.write(".git/summary", "");
        let (result, output) =
            repo.action(body.into(), &source, &[("GITHUB_STEP_SUMMARY", Some(path))]);
        assert!(result.status.success());
        assert_eq!(output, "skip=false\nsignature=none\npayload=\n");
        let report = fs::read_to_string(&summary).unwrap();
        assert!(report.contains("Run CI normally."));
        assert!(
            report.contains("No matching claim was found for this gate and committed content.")
        );
        assert!(!report.contains("Matched claim"));
        assert!(!report.contains("source changed"));
    }
    for (extra, expected) in [
        (
            ("GITHUB_EVENT_NAME", Some("push")),
            "Only pull-request events can skip CI.",
        ),
        (
            ("GITHUB_SHA", None),
            "The queued source commit ID is missing or invalid.",
        ),
        (
            ("GITHUB_WORKFLOW_SHA", None),
            "The executing workflow commit ID is missing or invalid.",
        ),
        (("INPUT_CHECK", Some("[<b>|`")), "[<b>|`"),
    ] {
        repo.write(".git/summary", "");
        let (result, output) = repo.action(
            claim.clone().into(),
            &source,
            &[("GITHUB_STEP_SUMMARY", Some(path)), extra],
        );
        assert!(result.status.success());
        assert_eq!(output, "skip=false\nsignature=none\npayload=\n");
        let report = fs::read_to_string(&summary).unwrap();
        assert!(report.contains("Run CI normally."));
        assert!(report.contains(expected), "{report}");
    }
    let long_error = format!("<b>\n{}DO_NOT_COPY_TAIL", "x".repeat(1024));
    repo.write(".git/summary", "");
    let (result, output) = repo.action(
        claim.into(),
        &source,
        &[
            ("GITHUB_STEP_SUMMARY", Some(path)),
            ("GIT_CONFIG_COUNT", Some("1")),
            ("GIT_CONFIG_KEY_0", Some("core.abbrev")),
            ("GIT_CONFIG_VALUE_0", Some(&long_error)),
        ],
    );
    assert!(result.status.success());
    assert_eq!(output, "skip=false\nsignature=none\npayload=\n");
    let report = fs::read_to_string(&summary).unwrap();
    assert!(report.contains("Verification failed:"));
    assert!(report.contains("... `"));
    assert!(report.len() < 2048);
    assert!(!report.contains("DO_NOT_COPY_TAIL"));
    assert!(!report.contains("<b>\n"));
}

#[test]
fn summary_writes_append_and_never_change_the_action_decision_or_mask_output_errors() {
    let repo = Repo::new();
    let claim = repo.claim();
    let source = repo.git(&["rev-parse", "HEAD"]);
    let summary = repo.path().join(".git/summary");
    let path = summary.to_str().unwrap();
    repo.write(".git/summary", "Earlier step.\n");
    for body in [claim.as_str(), "No claim."] {
        let (result, _) = repo.action(body.into(), &source, &[("GITHUB_STEP_SUMMARY", Some(path))]);
        assert!(result.status.success());
    }
    let previous = fs::read_to_string(&summary).unwrap();
    assert!(previous.starts_with("Earlier step.\n"));
    assert_eq!(previous.matches("### Already Tested").count(), 2);
    for invalid in [
        repo.path().to_path_buf(),
        repo.path().join("missing/summary"),
    ] {
        for (body, expected) in [
            (claim.as_str(), "skip=true\nsignature=none\npayload=\n"),
            ("No claim.", "skip=false\nsignature=none\npayload=\n"),
        ] {
            let (result, output) = repo.action(
                body.into(),
                &source,
                &[("GITHUB_STEP_SUMMARY", Some(invalid.to_str().unwrap()))],
            );
            assert!(result.status.success());
            assert_eq!(output, expected);
            assert!(
                String::from_utf8(result.stderr)
                    .unwrap()
                    .contains("Could not write job summary")
            );
        }
    }
    let (result, output) = repo.action(claim.clone().into(), &source, &[]);
    assert!(result.status.success());
    assert_eq!(output, "skip=true\nsignature=none\npayload=\n");
    assert!(result.stderr.is_empty());
    assert_eq!(fs::read_to_string(&summary).unwrap(), previous);
    let (result, _) = repo.action(
        claim.into(),
        &source,
        &[
            ("GITHUB_STEP_SUMMARY", Some(path)),
            ("GITHUB_OUTPUT", Some(repo.path().to_str().unwrap())),
        ],
    );
    assert!(!result.status.success());
    assert_eq!(fs::read_to_string(&summary).unwrap(), previous);
}

#[test]
fn action_fails_safe_for_untrusted_events_and_operational_failures_but_output_errors_fail() {
    let repo = Repo::new();
    let claim = repo.claim();
    let source = repo.git(&["rev-parse", "HEAD"]);
    let missing = repo.path().join("missing");
    let missing = missing.to_str().unwrap();
    let invalid_event = repo.path().join("README.md");
    let invalid_event = invalid_event.to_str().unwrap();
    for (name, value) in [
        ("GITHUB_EVENT_PATH", Some(missing)),
        ("GITHUB_EVENT_PATH", Some(invalid_event)),
        ("GITHUB_SHA", None),
        ("GITHUB_SHA", Some("")),
        ("GITHUB_SHA", Some("HEAD")),
        ("GITHUB_WORKFLOW_REF", Some("")),
        ("GITHUB_WORKFLOW_REF", None),
        ("GITHUB_WORKFLOW_SHA", Some("")),
        ("GITHUB_WORKSPACE", Some(missing)),
        ("INPUT_FILES", Some("missing-path")),
    ] {
        let (result, output) = repo.action(claim.clone().into(), &source, &[(name, value)]);
        assert!(
            result.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(output, "skip=false\nsignature=none\npayload=\n");
        let log = String::from_utf8(result.stdout).unwrap();
        assert!(log.contains("Running CI normally."), "{name}: {log}");
        assert_eq!(log.lines().count(), 2);
    }
    for source in ["--help", &"0".repeat(40)] {
        let (result, output) = repo.action(claim.clone().into(), source, &[]);
        assert!(result.status.success());
        assert_eq!(output, "skip=false\nsignature=none\npayload=\n");
        assert!(
            String::from_utf8(result.stdout)
                .unwrap()
                .contains("Running CI normally.")
        );
    }
    for event in ["push", "workflow_dispatch", "pull_request_target"] {
        let (result, output) = repo.action(
            claim.clone().into(),
            &source,
            &[
                ("GITHUB_EVENT_NAME", Some(event)),
                ("GITHUB_EVENT_PATH", Some(missing)),
            ],
        );
        assert!(result.status.success());
        assert_eq!(output, "skip=false\nsignature=none\npayload=\n");
        assert!(
            !String::from_utf8(result.stdout)
                .unwrap()
                .contains("Running CI normally.")
        );
    }
    for value in [
        serde_json::Value::Null,
        serde_json::json!(42),
        serde_json::json!("<!-- already-tested:v2 nope -->"),
    ] {
        let (result, output) = repo.action(value, &source, &[]);
        assert!(result.status.success());
        assert_eq!(output, "skip=false\nsignature=none\npayload=\n");
    }
    for output_path in [None, Some(repo.path().to_str().unwrap()), Some(missing)] {
        // A missing file itself is appendable; a missing parent is not.
        let nested = format!("{missing}/output");
        let output_path = output_path.map(|path| {
            if path == missing {
                nested.as_str()
            } else {
                path
            }
        });
        let (result, _) = repo.action(
            claim.clone().into(),
            &source,
            &[("GITHUB_OUTPUT", output_path)],
        );
        assert_eq!(result.status.code(), Some(1));
        assert!(
            String::from_utf8(result.stderr)
                .unwrap()
                .starts_with("already-tested:")
        );
    }
    repo.write("append-output", "existing\n");
    let path = repo.path().join("append-output");
    let (result, _) = repo.action(
        claim.into(),
        &source,
        &[("GITHUB_OUTPUT", Some(path.to_str().unwrap()))],
    );
    assert!(result.status.success());
    assert_eq!(
        fs::read_to_string(path).unwrap(),
        "existing\nskip=true\nsignature=none\npayload=\n"
    );
}

#[test]
fn committed_blob_output_is_capped_at_64_mib() {
    let repo = Repo::new();
    let claim = repo.claim();
    repo.index_file("large.bin", "100644", &vec![0; 64 * 1024 * 1024]);
    repo.commit_index();
    assert!(
        verify_claim(Some(&claim), &repo.options())
            .unwrap_err()
            .to_string()
            .contains("64 MiB")
    );
}

/// Serves fixed responses for a fake GitHub REST API and records requests.
struct FakeGitHub {
    url: String,
    requests: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}

impl FakeGitHub {
    fn new(routes: Vec<(String, u16, String)>) -> Self {
        use std::io::{BufRead, BufReader};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let requests = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let recorded = requests.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request = String::new();
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                        break;
                    }
                    request.push_str(&line);
                }
                let target = request.split(' ').nth(1).unwrap_or_default().to_owned();
                recorded.lock().unwrap().push(request);
                let (status, body) = routes
                    .iter()
                    .find(|(path, _, _)| *path == target)
                    .map_or((404, "{}".to_owned()), |(_, status, body)| {
                        (*status, body.clone())
                    });
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} Fixture\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        Self { url, requests }
    }

    fn keys(login: &str, gpg: serde_json::Value, ssh: serde_json::Value) -> Self {
        Self::new(vec![
            (
                format!("/users/{login}/gpg_keys?per_page=100&page=1"),
                200,
                gpg.to_string(),
            ),
            (
                format!("/users/{login}/ssh_signing_keys?per_page=100&page=1"),
                200,
                ssh.to_string(),
            ),
        ])
    }

    fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }
}

impl Repo {
    /// Configure Git commit signing with a new SSH key, returning its public key.
    fn ssh_signing(&self) -> String {
        let key = self.path().join(".git/signing-key");
        let _ = fs::remove_file(&key);
        let _ = fs::remove_file(key.with_extension("pub"));
        let output = Command::new("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-C", "fixture", "-f"])
            .arg(&key)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        self.git(&["config", "gpg.format", "ssh"]);
        self.git(&["config", "user.signingkey", key.to_str().unwrap()]);
        let public = fs::read_to_string(key.with_extension("pub")).unwrap();
        public.split(' ').take(2).collect::<Vec<_>>().join(" ")
    }

    /// Run the CLI without the developer's global and system Git settings.
    fn signing_cli(&self, args: &[&str], gnupg: Option<&Path>) -> Output {
        let global = self.path().join(".git/empty-global-config");
        fs::write(&global, "").unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_already-tested"));
        command
            .args(args)
            .current_dir(self.path())
            .env("GIT_CONFIG_GLOBAL", global)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env_remove("GITHUB_EVENT_NAME")
            .env_remove("GITHUB_OUTPUT")
            .env_remove("GITHUB_STEP_SUMMARY");
        if let Some(home) = gnupg {
            command.env("GNUPGHOME", home);
        }
        command.output().unwrap()
    }

    fn signed_action(
        &self,
        body: &str,
        author: &str,
        association: &str,
        github: &FakeGitHub,
        extra: &[(&str, Option<&str>)],
    ) -> (String, String) {
        let source = self.git(&["rev-parse", "HEAD"]);
        let summary = self.path().join(".git/summary");
        fs::write(&summary, "").unwrap();
        let mut env = vec![
            ("GITHUB_API_URL", Some(github.url.as_str())),
            ("INPUT_TOKEN", Some("fixture-token")),
            ("GITHUB_STEP_SUMMARY", Some(summary.to_str().unwrap())),
        ];
        env.extend_from_slice(extra);
        let (result, output) = self.github_event(
            &["action"],
            serde_json::json!({
                "body": body,
                "head": { "sha": source },
                "user": { "login": author },
                "author_association": association,
            }),
            &source,
            &env,
        );
        assert!(result.status.success(), "{result:?}");
        let summary = fs::read_to_string(summary).unwrap();
        (output, format!("{summary}\n{}", stdout(&result)))
    }
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

const SIGNATURE: &str = already_tested::signature::SIGNATURE_PREFIX;

#[test]
fn ssh_signed_claims_are_labeled_and_can_be_required() {
    let repo = Repo::new();
    let public = repo.ssh_signing();
    repo.git(&["config", "commit.gpgsign", "true"]);
    let output = repo.signing_cli(&["claim", "--workflow", WORKFLOW, "--check", "unit"], None);
    assert!(output.status.success(), "{output:?}");
    let signed = stdout(&output);
    let claim = repo.claim();
    assert!(signed.contains(&format!("{claim}{SIGNATURE}")), "{signed}");
    // The disclosure names the signing key, which verification later attributes.
    let shown = signed
        .split_once("- **Signature:** ` SSH key ")
        .and_then(|(_, rest)| rest.split_once(" `\n"))
        .map(|(key, _)| key.to_owned())
        .unwrap_or_else(|| panic!("{signed}"));
    assert!(shown.starts_with("SHA256:"), "{signed}");
    let body = format!("Prose before.\n\n{signed}\nProse after.");
    let github = FakeGitHub::keys(
        "author",
        serde_json::json!([]),
        serde_json::json!([{ "id": 1, "key": public }]),
    );
    let (skip, summary) = repo.signed_action(&body, "author", "CONTRIBUTOR", &github, &[]);
    assert_eq!(
        skip, "skip=true\nsignature=verified\npayload=\n",
        "{summary}"
    );
    assert!(
        summary.contains(&format!(
            "| Signature | ✅ ` Signed by @author with SSH key {shown}. ` |"
        )) && summary.contains(
            "::notice title=Already Tested::Verified: Signed by @author with SSH key SHA256:"
        ),
        "{summary}"
    );
    let requests = github.requests();
    assert_eq!(requests.len(), 2);
    assert!(
        requests
            .iter()
            .all(|request| request.contains("Bearer fixture-token")),
        "{requests:?}"
    );
    let required = [("INPUT_REQUIRE_SIGNATURE", Some("true"))];
    let (skip, summary) = repo.signed_action(&body, "author", "CONTRIBUTOR", &github, &required);
    assert_eq!(skip, "skip=false\nsignature=verified\npayload=\n");
    assert!(summary.contains(
        "Signed claims are required. @author does not have write access to this repository."
    ));
    assert!(summary.contains("✅ ` Signed by @author"));
    assert!(summary.contains(
        "::warning title=Already Tested::Signed claims are required; running CI normally. @author does not have write access to this repository."
    ));
    for association in ["OWNER", "MEMBER", "COLLABORATOR"] {
        let (skip, _) = repo.signed_action(&body, "author", association, &github, &required);
        assert_eq!(skip, "skip=true\nsignature=verified\npayload=\n");
    }
    // Another account's keys, a tampered signature, and lookup failures are unverified.
    let other = FakeGitHub::keys("other", serde_json::json!([]), serde_json::json!([]));
    let encoded = signed
        .split("\"signature\":\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    let mut changed = encoded.to_owned().into_bytes();
    let index = changed.len() / 2;
    changed[index] = if changed[index] == b'A' { b'B' } else { b'A' };
    let tampered = body.replace(encoded, std::str::from_utf8(&changed).unwrap());
    let failing = FakeGitHub::new(Vec::new());
    for (body, author, github, reason) in [
        (
            body.as_str(),
            "other",
            &other,
            "does not match this claim or any SSH signing key of @other.",
        ),
        (
            tampered.as_str(),
            "author",
            &github,
            "Unverified: The signature",
        ),
        (
            body.as_str(),
            "author",
            &failing,
            "Could not fetch gpg_keys for @author:",
        ),
        (
            body.as_str(),
            "bad/login",
            &github,
            "@bad/login cannot have GitHub signing keys.",
        ),
    ] {
        let (skip, summary) = repo.signed_action(body, author, "OWNER", github, &[]);
        assert_eq!(
            skip, "skip=true\nsignature=unverified\npayload=\n",
            "{summary}"
        );
        assert!(summary.contains("| Signature | ❌ ` "), "{summary}");
        assert!(summary.contains(reason), "{summary}");
        let (skip, summary) = repo.signed_action(body, author, "OWNER", github, &required);
        assert_eq!(skip, "skip=false\nsignature=unverified\npayload=\n");
        assert!(
            summary.contains(
                "Signed claims are required. The matching claim's signature is unverified."
            )
        );
    }
    // Unsigned claims carry no label, fetch no keys, and cannot satisfy a requirement.
    let quiet = FakeGitHub::new(Vec::new());
    let (skip, summary) = repo.signed_action(&claim, "author", "OWNER", &quiet, &[]);
    assert_eq!(skip, "skip=true\nsignature=none\npayload=\n");
    assert!(!summary.contains("| Signature |") && !summary.contains("::"));
    let (skip, summary) = repo.signed_action(&claim, "author", "OWNER", &quiet, &required);
    assert_eq!(skip, "skip=false\nsignature=none\npayload=\n");
    assert!(summary.contains("Signed claims are required. The matching claim is not signed."));
    assert!(quiet.requests().is_empty());
    // A verified copy later in the description satisfies the requirement.
    let both = format!("{claim}\n{body}");
    let (skip, _) = repo.signed_action(&both, "author", "OWNER", &github, &required);
    assert_eq!(skip, "skip=true\nsignature=verified\npayload=\n");
    // A malformed attached signature is unverified, and invalid settings run CI.
    let malformed = format!("{claim}{SIGNATURE}{{\"format\":\"x509\"}} -->");
    let (skip, summary) = repo.signed_action(&malformed, "author", "OWNER", &github, &required);
    assert_eq!(skip, "skip=false\nsignature=unverified\npayload=\n");
    assert!(
        summary.contains("Unverified: The signature is malformed."),
        "{summary}"
    );
    let (skip, summary) = repo.signed_action(
        &body,
        "author",
        "OWNER",
        &github,
        &[("INPUT_REQUIRE_SIGNATURE", Some("yes"))],
    );
    assert_eq!(skip, "skip=false\nsignature=none\npayload=\n");
    assert!(
        summary.contains("require-signature must be true or false."),
        "{summary}"
    );
}

#[test]
fn claim_signing_follows_flags_then_already_tested_sign_then_commit_gpgsign() {
    let repo = Repo::new();
    repo.ssh_signing();
    let signed = |args: &[&str]| {
        let mut all = vec!["claim", "--workflow", WORKFLOW, "--raw"];
        all.extend_from_slice(args);
        let output = repo.signing_cli(&all, None);
        assert!(output.status.success(), "{output:?}");
        stdout(&output).contains(SIGNATURE)
    };
    assert!(!signed(&[]));
    assert!(signed(&["--sign"]));
    repo.git(&["config", "commit.gpgsign", "true"]);
    assert!(signed(&[]));
    assert!(!signed(&["--no-sign"]));
    repo.git(&["config", "already-tested.sign", "false"]);
    assert!(!signed(&[]));
    assert!(signed(&["--sign"]));
    repo.git(&["config", "already-tested.sign", "true"]);
    repo.git(&["config", "commit.gpgsign", "false"]);
    assert!(signed(&[]));
    let raw = stdout(&repo.signing_cli(&["claim", "--workflow", WORKFLOW, "--raw"], None));
    let claim = create_claim(&Options::new(repo.path(), WORKFLOW, "*")).unwrap();
    assert!(raw.starts_with(&format!("{claim}{SIGNATURE}")), "{raw}");
    assert!(raw.trim_end().ends_with(" -->"));
    for (args, config, error) in [
        (
            vec!["--sign", "--no-sign"],
            None,
            "--sign cannot be combined with --no-sign.",
        ),
        (
            vec![],
            Some(("gpg.format", "x509")),
            "Claims cannot be signed with gpg.format x509; use openpgp or ssh.",
        ),
        (
            vec![],
            Some(("user.signingkey", "/missing/key")),
            "Could not sign the claim with SSH:",
        ),
        (
            vec![],
            Some(("already-tested.sign", "maybe")),
            "Git command failed:",
        ),
    ] {
        let previous = config.map(|(key, _)| repo.git(&["config", key]));
        if let Some((key, value)) = config {
            repo.git(&["config", key, value]);
        }
        let mut all = vec!["claim", "--workflow", WORKFLOW];
        all.extend(args);
        let output = repo.signing_cli(&all, None);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(output.stdout.is_empty());
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(error),
            "{output:?}"
        );
        if let (Some((key, _)), Some(previous)) = (config, previous) {
            repo.git(&["config", key, &previous]);
        }
    }
    let output = repo.signing_cli(&["verify", "--workflow", WORKFLOW, "--sign"], None);
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("--sign is only valid for claim."),
        "{output:?}"
    );
    // `ci` runs the Action, which fails safe; isolate it from the runner's real outputs.
    let source = repo.git(&["rev-parse", "HEAD"]);
    let (result, written) = repo.github(&["ci", "--no-sign"], "".into(), &source, &[]);
    assert!(result.status.success(), "{result:?}");
    assert_eq!(written, "skip=false\nsignature=none\npayload=\n");
    assert!(
        stdout(&result).contains("--no-sign is not valid for ci."),
        "{result:?}"
    );
}

#[test]
#[cfg_attr(
    windows,
    ignore = "Git for Windows' MSYS gpg treats native temporary paths as relative."
)]
fn openpgp_signed_claims_verify_against_paginated_github_gpg_keys() {
    let repo = Repo::new();
    let home = tempfile::tempdir().unwrap();
    let gpg = |args: &[&str]| {
        let output = Command::new("gpg")
            .arg("--homedir")
            .arg(home.path())
            .args(["--batch", "--no-tty"])
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        stdout(&output)
    };
    gpg(&[
        "--passphrase",
        "",
        "--quick-gen-key",
        "Fixture <fixture@example.invalid>",
        "ed25519",
        "sign",
        "never",
    ]);
    let key_id = gpg(&["--with-colons", "--list-keys"])
        .lines()
        .find(|line| line.starts_with("pub:"))
        .unwrap()
        .split(':')
        .nth(4)
        .unwrap()
        .to_owned();
    let raw_key = gpg(&["--armor", "--export", &key_id]);
    repo.git(&["config", "gpg.format", "openpgp"]);
    repo.git(&["config", "user.signingkey", &key_id]);
    let output = repo.signing_cli(
        &["claim", "--workflow", WORKFLOW, "--check", "unit", "--sign"],
        Some(home.path()),
    );
    let _ = Command::new("gpgconf")
        .env("GNUPGHOME", home.path())
        .args(["--kill", "all"])
        .output();
    assert!(output.status.success(), "{output:?}");
    let body = stdout(&output);
    assert!(
        body.contains(&format!("- **Signature:** ` GPG key {key_id} `\n")),
        "{body}"
    );
    let filler: Vec<_> = (0..100)
        .map(|id| serde_json::json!({ "id": id, "key_id": "0000000000000000", "can_sign": true }))
        .collect();
    let key = |can_sign: bool| {
        serde_json::json!([{
            "id": 100, "key_id": key_id, "raw_key": raw_key, "can_sign": can_sign, "subkeys": []
        }])
    };
    let route = |page: u8, value: &serde_json::Value| {
        (
            format!("/users/author/gpg_keys?per_page=100&page={page}"),
            200,
            value.to_string(),
        )
    };
    let ssh = (
        "/users/author/ssh_signing_keys?per_page=100&page=1".to_owned(),
        200,
        "[]".to_owned(),
    );
    let github = FakeGitHub::new(vec![
        route(1, &serde_json::json!(filler)),
        route(2, &key(true)),
        ssh.clone(),
    ]);
    let required = [("INPUT_REQUIRE_SIGNATURE", Some("true"))];
    let (skip, summary) = repo.signed_action(&body, "author", "MEMBER", &github, &required);
    assert_eq!(
        skip, "skip=true\nsignature=verified\npayload=\n",
        "{summary}"
    );
    assert!(
        summary.contains(&format!(
            "| Signature | ✅ ` Signed by @author with GPG key {key_id}. ` |"
        )),
        "{summary}"
    );
    let cannot_sign = FakeGitHub::new(vec![route(1, &key(false)), ssh]);
    let (skip, summary) = repo.signed_action(&body, "author", "MEMBER", &cannot_sign, &required);
    assert_eq!(skip, "skip=false\nsignature=unverified\npayload=\n");
    assert!(
        summary.contains("does not match this claim or any GPG signing key of @author."),
        "{summary}"
    );
}

#[test]
#[cfg(unix)]
fn verification_needs_no_gpg_and_checks_subkeys_and_expiration() {
    let repo = Repo::new();
    let home = tempfile::tempdir().unwrap();
    let gpg = |args: &[&str]| {
        let output = Command::new("gpg")
            .arg("--homedir")
            .arg(home.path())
            .args(["--batch", "--no-tty", "--passphrase", ""])
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        stdout(&output)
    };
    gpg(&[
        "--quick-gen-key",
        "Fixture <fixture@example.invalid>",
        "ed25519",
        "cert",
        "never",
    ]);
    let colons = |listing: String, kind: &str, field: usize| {
        listing
            .lines()
            .find(|line| line.starts_with(kind))
            .unwrap()
            .split(':')
            .nth(field)
            .unwrap()
            .to_owned()
    };
    let listing = gpg(&["--with-colons", "--list-keys"]);
    let primary = colons(listing.clone(), "pub:", 4);
    let fingerprint = colons(listing, "fpr:", 9);
    gpg(&["--quick-add-key", &fingerprint, "ed25519", "sign", "never"]);
    let subkey = colons(gpg(&["--with-colons", "--list-keys"]), "sub:", 4);
    let raw_key = gpg(&["--armor", "--export", &primary]);
    repo.git(&["config", "gpg.format", "openpgp"]);
    repo.git(&["config", "user.signingkey", &format!("{subkey}!")]);
    let output = repo.signing_cli(
        &["claim", "--workflow", WORKFLOW, "--check", "unit", "--sign"],
        Some(home.path()),
    );
    let _ = Command::new("gpgconf")
        .env("GNUPGHOME", home.path())
        .args(["--kill", "all"])
        .output();
    assert!(output.status.success(), "{output:?}");
    let body = stdout(&output);
    assert!(
        body.contains(&format!("- **Signature:** ` GPG key {subkey} `\n")),
        "{body}"
    );
    // Verify with only Git and curl available, as on a runner without `gpg`.
    let bin = tempfile::tempdir().unwrap();
    for program in ["git", "curl"] {
        let found = Command::new("which").arg(program).output().unwrap();
        let path = String::from_utf8(found.stdout).unwrap();
        std::os::unix::fs::symlink(path.trim(), bin.path().join(program)).unwrap();
    }
    let path = [("PATH", Some(bin.path().to_str().unwrap()))];
    let github = |expires_at: serde_json::Value, subkey_expires_at: serde_json::Value| {
        FakeGitHub::keys(
            "author",
            serde_json::json!([{
                "id": 1, "key_id": primary, "raw_key": raw_key, "can_sign": false,
                "expires_at": expires_at,
                "subkeys": [{ "id": 2, "key_id": subkey, "can_sign": true, "expires_at": subkey_expires_at }]
            }]),
            serde_json::json!([]),
        )
    };
    let current = github(serde_json::Value::Null, "2999-01-01T00:00:00Z".into());
    let (skip, summary) = repo.signed_action(&body, "author", "OWNER", &current, &path);
    assert_eq!(
        skip, "skip=true\nsignature=verified\npayload=\n",
        "{summary}"
    );
    assert!(
        summary.contains(&format!(
            "| Signature | ✅ ` Signed by @author with GPG key {subkey}. ` |"
        )),
        "{summary}"
    );
    for (key, sub) in [
        ("2000-01-01T00:00:00Z", serde_json::Value::Null),
        ("2999-01-01T00:00:00Z", "2000-01-01T00:00:00Z".into()),
        ("not a time", serde_json::Value::Null),
    ] {
        let (_, summary) =
            repo.signed_action(&body, "author", "OWNER", &github(key.into(), sub), &path);
        assert!(
            summary.contains("does not match this claim or any GPG signing key of @author."),
            "{summary}"
        );
    }
}

const PAYLOAD: &str = "tests::slow_one\ntests::slow_two\n";

impl Repo {
    /// Add a bare repository as `remote`, returning its path.
    fn bare_remote(&self, remote: &str) -> tempfile::TempDir {
        let bare = tempfile::tempdir().unwrap();
        let output = Command::new("git")
            .args(["init", "-q", "--bare"])
            .arg(bare.path())
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        self.git(&["remote", "add", remote, bare.path().to_str().unwrap()]);
        bare
    }

    fn payload_claim(&self, payload: &str) -> String {
        let mut options = self.options();
        options.payload = Some(payload.to_owned());
        create_claim(&options).unwrap()
    }
}

fn bare_git(bare: &Path, args: &[&str]) -> Output {
    Command::new("git")
        .arg("--git-dir")
        .arg(bare)
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn payload_claims_push_a_blob_ref_and_match_only_their_digest() {
    let repo = Repo::new();
    let origin = repo.bare_remote("origin");
    repo.write(".git/skip.txt", PAYLOAD);
    let digest = already_tested::payload::digest(PAYLOAD.as_bytes());
    let hex = digest.strip_prefix("sha256:").unwrap();
    let args = [
        "claim",
        "--workflow",
        WORKFLOW,
        "--check",
        "unit",
        "--payload",
        ".git/skip.txt",
        "--raw",
    ];
    let output = repo.cli(&args);
    assert!(output.status.success(), "{output:?}");
    let claim = stdout(&output).trim_end().to_owned();
    assert_eq!(claim, repo.payload_claim(&digest));
    assert!(
        claim.ends_with(&format!("\",\"payload\":\"{digest}\"}} -->")),
        "{claim}"
    );
    let stored = bare_git(
        origin.path(),
        &["cat-file", "-p", &format!("refs/already-tested/{hex}")],
    );
    assert!(stored.status.success(), "{stored:?}");
    assert_eq!(stored.stdout, PAYLOAD.as_bytes());
    // The ref is content-addressed, so claiming again succeeds without changes.
    assert!(repo.cli(&args).status.success());
    // Without a payload, the claim keeps its original bytes.
    assert!(!repo.claim().contains("payload"));
    assert_eq!(
        verify_claim_details(Some(&claim), &repo.options()).unwrap(),
        Verification::Matched {
            check: "unit".into(),
            payload: Some(digest.clone()),
        }
    );
    // A full claim for the gate wins over a payload claim.
    let both = format!("{claim}\n{}", repo.claim());
    assert_eq!(
        verify_claim_details(Some(&both), &repo.options()).unwrap(),
        Verification::Matched {
            check: "unit".into(),
            payload: None,
        }
    );
    // The digest is data: a signature, not the content hash, protects it.
    let zeros = format!("sha256:{}", "0".repeat(64));
    assert_eq!(
        verify_claim_details(Some(&claim.replace(&digest, &zeros)), &repo.options()).unwrap(),
        Verification::Matched {
            check: "unit".into(),
            payload: Some(zeros),
        }
    );
    // Malformed and unknown payload digests never match.
    let changed = claim.replace(hex, &"0".repeat(63));
    let uppercase = claim.replace(hex, &hex.to_uppercase());
    let other = claim.replace("\"payload\":\"sha256:", "\"payload\":\"sha512:");
    let number = claim.replace(&format!("\"{digest}\""), "1");
    for body in [changed, uppercase, other, number] {
        assert_eq!(
            verify_claim_details(Some(&body), &repo.options()).unwrap(),
            Verification::NoMatch,
            "{body}"
        );
    }
    let output = repo.cli_input(
        &[
            "verify",
            "--workflow",
            WORKFLOW,
            "--check",
            "unit",
            "--json",
        ],
        claim.as_bytes(),
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["skip"], false);
    assert_eq!(json["reason"], "matched_payload");
    assert_eq!(json["payload"], digest.as_str());
    let output = repo.cli_input(
        &["verify", "--workflow", WORKFLOW, "--check", "unit"],
        claim.as_bytes(),
    );
    assert!(
        stdout(&output).contains(&format!("Payload: {digest}")),
        "{output:?}"
    );
    let output = repo.cli(&[
        "claim",
        "--workflow",
        WORKFLOW,
        "--check",
        "unit",
        "--payload",
        ".git/skip.txt",
    ]);
    assert!(
        stdout(&output).contains(&format!("- **Payload:** ` {digest} `")),
        "{output:?}"
    );
}

#[test]
fn payload_claims_push_to_the_branch_push_remote_and_report_errors() {
    let repo = Repo::new();
    repo.write(".git/skip.txt", PAYLOAD);
    let hex = already_tested::payload::digest(PAYLOAD.as_bytes())
        .strip_prefix("sha256:")
        .unwrap()
        .to_owned();
    let claim = |path: &str| {
        repo.cli(&[
            "claim",
            "--workflow",
            WORKFLOW,
            "--check",
            "unit",
            "--payload",
            path,
        ])
    };
    // Without a reachable remote, no claim is printed.
    let output = claim(".git/skip.txt");
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("Could not push the payload to origin:"),
        "{output:?}"
    );
    let origin = repo.bare_remote("origin");
    let fork = repo.bare_remote("fork");
    repo.git(&["config", "branch.master.pushRemote", "fork"]);
    assert!(claim(".git/skip.txt").status.success());
    let reference = format!("refs/already-tested/{hex}");
    assert!(
        bare_git(fork.path(), &["cat-file", "-e", &reference])
            .status
            .success()
    );
    assert!(
        !bare_git(origin.path(), &["cat-file", "-e", &reference])
            .status
            .success()
    );
    // Missing and too large payloads fail before pushing.
    let output = claim(".git/missing.txt");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("Cannot read payload .git/missing.txt:")
    );
    repo.write(".git/large.txt", vec![b'x'; 1024 * 1024 + 1]);
    let output = claim(".git/large.txt");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("The payload exceeds the 1 MiB limit.")
    );
    // A dirty checkout fails before pushing.
    repo.write("README.md", "# Changed\n");
    repo.write(".git/other.txt", "other\n");
    let output = claim(".git/other.txt");
    assert!(String::from_utf8_lossy(&output.stderr).contains("Commit tracked changes"));
    let other = already_tested::payload::digest(b"other\n");
    let other = format!(
        "refs/already-tested/{}",
        other.strip_prefix("sha256:").unwrap()
    );
    assert!(
        !bare_git(fork.path(), &["cat-file", "-e", &other])
            .status
            .success()
    );
    repo.git(&["checkout", "--", "README.md"]);
    // A configured prefix, with a trailing slash ignored, holds the payload.
    let custom = |prefix: &str| {
        repo.cli(&[
            "claim",
            "--workflow",
            WORKFLOW,
            "--check",
            "unit",
            "--payload",
            ".git/skip.txt",
            "--payload-ref",
            prefix,
        ])
    };
    let output = custom("refs/ci/payloads/");
    assert!(output.status.success(), "{output:?}");
    assert!(
        bare_git(
            fork.path(),
            &["cat-file", "-e", &format!("refs/ci/payloads/{hex}")]
        )
        .status
        .success()
    );
    for (prefix, error) in [
        ("ci-payloads", "The payload ref must start with refs/."),
        (
            "refs/heads/payloads",
            "The payload ref cannot be under refs/heads/ or refs/tags/.",
        ),
        (
            "refs/tags",
            "The payload ref cannot be under refs/heads/ or refs/tags/.",
        ),
        (
            "refs/bad..name",
            "The payload ref is not a valid Git ref name.",
        ),
        (
            "refs/.hidden",
            "The payload ref is not a valid Git ref name.",
        ),
        (
            "refs/x.lock",
            "The payload ref is not a valid Git ref name.",
        ),
        ("refs/a b", "The payload ref is not a valid Git ref name."),
        (
            "refs//double",
            "The payload ref is not a valid Git ref name.",
        ),
    ] {
        let output = custom(prefix);
        assert_eq!(output.status.code(), Some(1), "{prefix}: {output:?}");
        assert!(output.stdout.is_empty());
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(error),
            "{prefix}: {output:?}"
        );
    }
    let output = repo.cli(&[
        "claim",
        "--workflow",
        WORKFLOW,
        "--payload-ref",
        "refs/ci/payloads",
    ]);
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("--payload-ref requires --payload."),
        "{output:?}"
    );
    for name in ["--payload", "--payload-ref"] {
        let output = repo.cli(&["verify", "--workflow", WORKFLOW, name, ".git/skip.txt"]);
        assert_eq!(output.status.code(), Some(2));
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .contains(&format!("{name} is only valid for claim.")),
            "{output:?}"
        );
    }
    let source = repo.git(&["rev-parse", "HEAD"]);
    let (result, written) = repo.github(
        &["ci", "--payload", ".git/skip.txt"],
        "".into(),
        &source,
        &[],
    );
    assert!(result.status.success(), "{result:?}");
    assert_eq!(written, "skip=false\nsignature=none\npayload=\n");
    assert!(
        stdout(&result).contains("--payload is not valid for ci."),
        "{result:?}"
    );
    let (result, _) = repo.github(
        &["ci", "--payload-ref", "refs/ci/payloads"],
        "".into(),
        &source,
        &[],
    );
    assert!(
        stdout(&result).contains("--payload-ref is not valid for ci."),
        "{result:?}"
    );
}

#[test]
fn the_action_fetches_payloads_from_the_head_repository() {
    let repo = Repo::new();
    let digest = already_tested::payload::digest(PAYLOAD.as_bytes());
    let hex = digest.strip_prefix("sha256:").unwrap().to_owned();
    let oid = String::from_utf8(repo.git_bytes(&["hash-object", "--stdin"], PAYLOAD.as_bytes()))
        .unwrap()
        .trim()
        .to_owned();
    let claim = repo.payload_claim(&digest);
    let source = repo.git(&["rev-parse", "HEAD"]);
    let temp = repo.path().join(".git/runner-temp");
    repo.write(".git/runner-temp/.keep", "");
    let summary = repo.path().join(".git/summary");
    let routes_under = |prefix: &str, blob: &str| {
        FakeGitHub::new(vec![
            (
                format!("/repos/contributor/project/git/ref/{prefix}/{hex}"),
                200,
                serde_json::json!({ "object": { "type": "blob", "sha": oid } }).to_string(),
            ),
            (
                format!("/repos/contributor/project/git/blobs/{oid}"),
                200,
                blob.to_owned(),
            ),
        ])
    };
    let routes = |blob: &str| routes_under("already-tested", blob);
    let run = |body: &str,
               head: serde_json::Value,
               github: &FakeGitHub,
               extra: &[(&str, Option<&str>)]| {
        repo.write(".git/summary", "");
        let mut env = vec![
            ("GITHUB_API_URL", Some(github.url.as_str())),
            ("INPUT_TOKEN", Some("fixture-token")),
            ("RUNNER_TEMP", Some(temp.to_str().unwrap())),
            ("GITHUB_STEP_SUMMARY", Some(summary.to_str().unwrap())),
        ];
        env.extend_from_slice(extra);
        let (result, output) = repo.github_event(
            &["action"],
            serde_json::json!({
                "body": body,
                "head": { "sha": source, "repo": head },
                "user": { "login": "author" },
                "author_association": "OWNER",
            }),
            &source,
            &env,
        );
        assert!(result.status.success(), "{result:?}");
        (
            output,
            format!(
                "{}\n{}",
                fs::read_to_string(&summary).unwrap(),
                stdout(&result)
            ),
        )
    };
    let head = serde_json::json!({ "full_name": "contributor/project" });
    let github = routes(PAYLOAD);
    let (output, summary_text) = run(&claim, head.clone(), &github, &[]);
    let path = temp.join(format!("already-tested-payload-{hex}"));
    assert_eq!(
        output,
        format!("skip=false\nsignature=none\npayload={}\n", path.display()),
        "{summary_text}"
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), PAYLOAD);
    assert!(
        summary_text.contains("**Run CI with the claim's payload.**"),
        "{summary_text}"
    );
    assert!(
        summary_text.contains(&format!(
            "| Payload | ✅ ` {digest} ` from ` refs/already-tested/{hex} ` |"
        )),
        "{summary_text}"
    );
    assert!(summary_text.contains("Matching claim with a payload; run CI with it."));
    let requests = github.requests();
    assert_eq!(requests.len(), 2, "{requests:?}");
    assert!(
        requests.iter().all(|r| r.contains("Bearer fixture-token")),
        "{requests:?}"
    );
    // Fetch failures, tampered content, and a missing head repository run CI normally.
    let failing = FakeGitHub::new(Vec::new());
    let tampered = routes("tests::other\n");
    for (head, github, reason) in [
        (
            head.clone(),
            &failing,
            "Could not fetch refs/already-tested/",
        ),
        (
            head.clone(),
            &tampered,
            "The payload does not match the claim's digest.",
        ),
        (
            serde_json::Value::Null,
            &github,
            "The PR head repository is missing.",
        ),
        (
            serde_json::json!({ "full_name": "bad name" }),
            &github,
            "The PR head repository is missing or invalid.",
        ),
    ] {
        let (output, summary_text) = run(&claim, head, github, &[]);
        assert_eq!(
            output, "skip=false\nsignature=none\npayload=\n",
            "{summary_text}"
        );
        assert!(
            summary_text.contains(&format!("| Payload | ❌ ` {reason}")),
            "{summary_text}"
        );
        assert!(
            summary_text.contains(&format!(
                "::warning title=Already Tested::Could not fetch the claim's payload; running CI normally. {reason}"
            )),
            "{summary_text}"
        );
    }
    // The payload-ref input selects the prefix; an empty one uses the default.
    let custom = routes_under("ci/payloads", PAYLOAD);
    let input = [("INPUT_PAYLOAD_REF", Some("refs/ci/payloads/"))];
    let (output, summary_text) = run(&claim, head.clone(), &custom, &input);
    assert_eq!(
        output,
        format!("skip=false\nsignature=none\npayload={}\n", path.display()),
        "{summary_text}"
    );
    assert!(
        summary_text.contains(&format!("from ` refs/ci/payloads/{hex} ` |")),
        "{summary_text}"
    );
    let (output, _) = run(
        &claim,
        head.clone(),
        &github,
        &[("INPUT_PAYLOAD_REF", Some(""))],
    );
    assert_eq!(
        output,
        format!("skip=false\nsignature=none\npayload={}\n", path.display())
    );
    // An invalid payload-ref runs CI normally without fetching.
    let unused = routes(PAYLOAD);
    let (output, summary_text) = run(
        &claim,
        head.clone(),
        &unused,
        &[("INPUT_PAYLOAD_REF", Some("refs/heads/payloads"))],
    );
    assert_eq!(output, "skip=false\nsignature=none\npayload=\n");
    assert!(
        summary_text.contains("The payload ref cannot be under refs/heads/ or refs/tags/."),
        "{summary_text}"
    );
    assert!(unused.requests().is_empty());
    // A full claim skips without fetching, and rejected claims fetch nothing.
    let quiet = routes(PAYLOAD);
    let (output, _) = run(
        &format!("{claim}\n{}", repo.claim()),
        head.clone(),
        &quiet,
        &[],
    );
    assert_eq!(output, "skip=true\nsignature=none\npayload=\n");
    let required = [("INPUT_REQUIRE_SIGNATURE", Some("true"))];
    let (output, summary_text) = run(&claim, head, &quiet, &required);
    assert_eq!(output, "skip=false\nsignature=none\npayload=\n");
    assert!(
        summary_text.contains("The matching claim is not signed."),
        "{summary_text}"
    );
    assert!(quiet.requests().is_empty());
}

#[test]
fn prune_validates_options_and_needs_no_github_without_payload_refs() {
    let repo = Repo::new();
    let _origin = repo.bare_remote("origin");
    for (args, error) in [
        (vec!["--bogus"], "Invalid prune option: --bogus"),
        (
            vec!["--dry-run", "--dry-run"],
            "Invalid prune option: --dry-run",
        ),
        (vec!["--dry-run=yes"], "Invalid prune option: --dry-run=yes"),
        (vec!["--remote"], "--remote requires a value."),
        (
            vec!["--payload-ref", "refs/heads/x", "--repository", "o/r"],
            "The payload ref cannot be under refs/heads/ or refs/tags/.",
        ),
        (
            vec!["--repository", "bad"],
            "The repository must be owner/name.",
        ),
        (
            vec![],
            "Cannot infer the GitHub repository from origin; pass --repository.",
        ),
        (
            vec!["--remote", "missing", "--repository", "o/r"],
            "Could not list payload refs on missing:",
        ),
    ] {
        let mut full = vec!["prune"];
        full.extend(args.iter().copied());
        let output = repo.cli(&full);
        assert_eq!(output.status.code(), Some(1), "{args:?}: {output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(error),
            "{args:?}: {output:?}"
        );
    }
    // GitHub remotes infer the repository, preferring upstream.
    repo.git(&[
        "remote",
        "add",
        "upstream",
        "git@github.com:owner/project.git",
    ]);
    let output = repo.cli(&["prune", "--remote=origin", "--dry-run"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        stdout(&output),
        "No payload refs under refs/already-tested on origin.\n"
    );
    assert_eq!(
        already_tested::payload::github_repository(repo.path(), "upstream").as_deref(),
        Some("owner/project")
    );
    repo.git(&[
        "remote",
        "set-url",
        "upstream",
        "https://github.com/owner/other",
    ]);
    assert_eq!(
        already_tested::payload::github_repository(repo.path(), "upstream").as_deref(),
        Some("owner/other")
    );
    let body = format!(
        "text\n{}\n{}\n<!-- already-tested:v1 {{\"payload\":\"sha256:bad\"}} -->",
        repo.payload_claim(&already_tested::payload::digest(b"one")),
        repo.claim()
    );
    assert_eq!(
        already_tested::payload::claimed(&body),
        vec![already_tested::payload::digest(b"one")]
    );
}

#[test]
#[cfg(unix)]
#[cfg_attr(
    dylint_lib = "general",
    allow(
        non_thread_safe_call_in_test,
        reason = "The fake gh lives in this test's own temporary directory."
    )
)]
fn prune_deletes_payload_refs_no_open_pull_request_claims() {
    use std::os::unix::fs::PermissionsExt as _;
    let repo = Repo::new();
    let origin = repo.bare_remote("origin");
    let push = |content: &str, prefix: &str| {
        repo.write(".git/payload.txt", content);
        let output = repo.cli(&[
            "claim",
            "--workflow",
            WORKFLOW,
            "--payload",
            ".git/payload.txt",
            "--payload-ref",
            prefix,
        ]);
        assert!(output.status.success(), "{output:?}");
        let digest = already_tested::payload::digest(content.as_bytes());
        format!("{prefix}/{}", digest.strip_prefix("sha256:").unwrap())
    };
    let kept = push("kept\n", "refs/already-tested");
    let stale = push("stale\n", "refs/already-tested");
    let other = push("other\n", "refs/ci/payloads");
    let exists = |name: &str| {
        bare_git(origin.path(), &["cat-file", "-e", name])
            .status
            .success()
    };
    // A fake gh lists open pull requests; it records its arguments.
    let bin = tempfile::tempdir().unwrap();
    let gh = bin.path().join("gh");
    fs::write(
        &gh,
        "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$FAKE_GH_ARGS\"\ncat \"$FAKE_GH_OUTPUT\"\nexit \"${FAKE_GH_STATUS:-0}\"\n",
    )
    .unwrap();
    fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!(
        "{}:{}",
        bin.path().display(),
        std::env::var("PATH").unwrap()
    );
    let args_file = repo.path().join(".git/gh-args");
    let output_file = repo.path().join(".git/gh-output");
    let claim = repo.payload_claim(&already_tested::payload::digest(b"kept\n"));
    let lines = [
        serde_json::json!([7, format!("Body\n{claim}")]).to_string(),
        serde_json::json!([9, claim]).to_string(),
        serde_json::json!([8, ""]).to_string(),
    ];
    let prune = |args: &[&str], status: &str| {
        let mut full = vec!["prune", "--repository", "owner/project"];
        full.extend_from_slice(args);
        Command::new(env!("CARGO_BIN_EXE_already-tested"))
            .args(&full)
            .current_dir(repo.path())
            .env("PATH", &path)
            .env("FAKE_GH_ARGS", &args_file)
            .env("FAKE_GH_OUTPUT", &output_file)
            .env("FAKE_GH_STATUS", status)
            .output()
            .unwrap()
    };
    // gh failures and invalid output delete nothing.
    repo.write(".git/gh-output", "");
    let output = prune(&[], "1");
    assert_eq!(output.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("Could not list open pull requests in owner/project:"),
        "{output:?}"
    );
    repo.write(".git/gh-output", "not json\n");
    let output = prune(&[], "0");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("gh returned an invalid pull request"),
        "{output:?}"
    );
    assert!(exists(&kept) && exists(&stale) && exists(&other));
    repo.write(".git/gh-output", format!("{}\n", lines.join("\n")));
    let output = prune(&["--dry-run"], "0");
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        stdout(&output),
        format!(
            "Kept {kept} (#7, #9).\nWould delete {stale}.\nWould delete 1 payload ref from origin; kept 1.\n"
        )
    );
    assert_eq!(
        fs::read_to_string(&args_file).unwrap(),
        "api\n--paginate\nrepos/owner/project/pulls?state=open&per_page=100\n--jq\n.[] | [.number, (.body // \"\")] | @json\n"
    );
    assert!(exists(&stale));
    let output = prune(&[], "0");
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        stdout(&output),
        format!(
            "Kept {kept} (#7, #9).\nDeleted {stale}.\nDeleted 1 payload ref from origin; kept 1.\n"
        )
    );
    assert!(exists(&kept) && !exists(&stale) && exists(&other));
    // Another prefix is pruned only when selected.
    let output = prune(&["--payload-ref", "refs/ci/payloads/"], "0");
    assert_eq!(
        stdout(&output),
        format!("Deleted {other}.\nDeleted 1 payload ref from origin; kept 0.\n")
    );
    assert!(exists(&kept) && !exists(&other));
}
