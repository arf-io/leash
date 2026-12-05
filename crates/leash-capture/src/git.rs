//! Import a local Git commit and compare its changed files with independently held versions.
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use leash_model::{
    Draft, Grade, HostId, Kind, Plane, Producer, Ref, RefKind, Subject, Surface, Timestamp,
};
use leash_store::{Archive, Store};
use serde_json::json;

type Error = Box<dyn std::error::Error>;
const MAX_DIFF: usize = 2 << 20;
const MAX_COMPARE: u64 = 8 << 20;

fn command(repo: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.arg("--no-replace-objects")
        .arg("-C")
        .arg(repo)
        .env_remove("GIT_DIR")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_OBJECT_DIRECTORY")
        .env_remove("GIT_ALTERNATE_OBJECT_DIRECTORIES")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    cmd
}

fn read_git(repo: &Path, args: &[&str], limit: usize) -> Result<Vec<u8>, Error> {
    let mut child = command(repo).args(args).stdout(Stdio::piped()).spawn()?;
    let mut output = Vec::new();
    let result = child
        .stdout
        .take()
        .unwrap()
        .take(limit as u64 + 1)
        .read_to_end(&mut output);
    if result.is_err() || output.len() > limit {
        let _ = child.kill();
    }
    let status = child.wait()?;
    result?;
    if output.len() > limit {
        return Err("Git response exceeds the commit import limit".into());
    }
    if !status.success() {
        return Err(format!("Git could not read the repository with {}", args[0]).into());
    }
    Ok(output)
}

fn text(bytes: &[u8]) -> Result<&str, std::str::Utf8Error> {
    std::str::from_utf8(bytes)
}

fn git_hash(repo: &Path, bytes: &[u8]) -> Result<String, Error> {
    let mut child = command(repo)
        .args(["hash-object", "--stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let write = child.stdin.take().unwrap().write_all(bytes);
    let result = child.wait_with_output()?;
    write?;
    if !result.status.success() {
        return Err("Git could not hash the held version".into());
    }
    Ok(text(&result.stdout)?.trim().into())
}

/// Record the selected commit relative to its first parent. A corroboration links only a
/// regular file whose verified custody bytes hash to the exact blob in the commit.
pub fn import(
    repo: &Path,
    revision: &str,
    host: &HostId,
    seen: Timestamp,
    archive: &Archive,
    store: &mut Store,
) -> Result<(usize, usize), Error> {
    let root = read_git(repo, &["rev-parse", "--show-toplevel"], 16384)?;
    let root = Path::new(
        text(&root)?
            .strip_suffix('\n')
            .ok_or("Git returned no worktree root")?,
    );
    let oid = read_git(
        root,
        &[
            "rev-parse",
            "--verify",
            "--end-of-options",
            &format!("{revision}^{{commit}}"),
        ],
        100,
    )?;
    let oid = text(&oid)?.trim();
    if !matches!(oid.len(), 40 | 64) || !oid.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid Git commit identifier".into());
    }
    let head = read_git(
        root,
        &[
            "show",
            "-s",
            "--no-show-signature",
            "--format=%ct%n%T%n%P",
            oid,
        ],
        131072,
    )?;
    let mut lines = text(&head)?.lines();
    let micros = lines
        .next()
        .ok_or("missing Git timestamp")?
        .parse::<i64>()?
        .checked_mul(1_000_000)
        .ok_or("Git timestamp out of range")?;
    let at = Timestamp::from_unix_micros(micros)?;
    let tree = lines.next().ok_or("missing Git tree")?;
    let parents: Vec<_> = lines.next().unwrap_or("").split_whitespace().collect();
    let mut args = vec![
        "diff-tree",
        "--no-ext-diff",
        "--no-textconv",
        "--no-commit-id",
        "--no-renames",
        "--no-abbrev",
        "--raw",
        "-r",
        "-z",
    ];
    if let Some(p) = parents.first() {
        args.push(p);
    } else {
        args.push("--root");
    }
    args.extend([oid, "--"]);
    let raw = read_git(root, &args, MAX_DIFF)?;
    let source = root.to_str().ok_or("the Git worktree path must be UTF-8")?;
    let payload = raw.strip_suffix(&[0]).unwrap_or(&raw);
    let mut fields = payload.split(|b| *b == 0).filter(|_| !payload.is_empty());
    let mut files = Vec::new();
    while let Some(meta) = fields.next() {
        let cols: Vec<_> = text(meta)?.split_whitespace().collect();
        let [_old_mode, mode, _old, blob, status] = cols.as_slice() else {
            return Err("invalid Git change metadata".into());
        };
        let path = fields.next().ok_or("missing changed Git path")?;
        let name = text(path).map_err(|_| "changed Git path is not UTF-8")?;
        if Path::new(name)
            .components()
            .any(|p| !matches!(p, std::path::Component::Normal(_)))
        {
            return Err("invalid changed Git path".into());
        }
        files.push((*status, name, *mode, *blob));
    }
    let mut description = format!("Commit {oid}\nTree {tree}\n");
    for (status, path, _, _) in &files {
        description.push_str(&format!("{status}  {path}\n"));
    }
    let raw_diff = archive.keep(host, source, &raw[..])?.whole();
    let base = Draft {
        kind: Kind::Git,
        plane: Plane::World,
        at,
        seen,
        host: host.clone(),
        producer: Producer {
            surface: Surface::Git,
            key: None,
        },
        subject: Subject::default(),
        refs: vec![],
        body: json!({"repo":source,"commit":oid,"tree":tree,"parents":parents,"text":description,"files":files.len()}),
        grade: Grade::Held,
        raw: Some(raw_diff),
        source: None,
        receipt: None,
    };
    let commit = base.clone().seal()?;
    let mut records = vec![commit.clone()];
    let mut matches = 0;
    let mut snapshot = store.snapshot()?;
    for (_, path, mode, blob) in files {
        if !matches!(mode, "100644" | "100755") {
            continue;
        }
        let path = root.join(path);
        let path = path.to_str().ok_or("invalid Git path")?;
        let Some(scan) = snapshot.latest_file_scan(host, path)? else {
            continue;
        };
        let Some(raw) = scan.record.raw.as_ref().filter(|c| c.length <= MAX_COMPARE) else {
            continue;
        };
        if scan.record.body["secret"] == true
            || scan.record.body["post"].as_str() != Some(raw.slice.as_str())
        {
            continue;
        }
        if git_hash(root, &archive.read(raw)?)? != blob {
            continue;
        }
        matches += 1;
        let mut refs = vec![
            Ref {
                kind: RefKind::PartOf,
                to: commit.id().clone().into(),
            },
            Ref {
                kind: RefKind::Corroborates,
                to: scan.record.id().clone().into(),
            },
        ];
        refs.extend(
            scan.record
                .refs
                .iter()
                .filter(|r| r.kind == RefKind::About && r.to.as_str().starts_with("fi_"))
                .cloned(),
        );
        records.push(Draft{refs, body:json!({"commit":oid,"path":path,"blob":blob,"text":"Held file bytes match the committed blob"}), raw:None,grade:Grade::Observed, ..base.clone()}.seal()?);
    }
    drop(snapshot);
    let mut batch = store.batch()?;
    batch.append(&records)?;
    let branches = read_git(
        root,
        &[
            "for-each-ref",
            "--format=%(refname)",
            "--points-at",
            oid,
            "refs/heads/",
        ],
        256 << 10,
    )?;
    for reference in text(&branches)?.lines() {
        let branch = reference
            .strip_prefix("refs/heads/")
            .ok_or("unexpected Git reference")?;
        let prior = batch.git_tip(host, source, branch)?;
        if prior
            .as_ref()
            .is_some_and(|p| p.record.body["commit"] == oid)
        {
            continue;
        }
        let mut refs = vec![Ref {
            kind: RefKind::About,
            to: commit.id().clone().into(),
        }];
        if let Some(previous) = prior {
            refs.push(Ref {
                kind: RefKind::Supersedes,
                to: previous.record.id().clone().into(),
            });
        }
        let tip = Draft {
            at: seen, refs, raw: None, grade: Grade::Observed,
            body: json!({"repo":source,"branch":branch,"commit":oid,"text":format!("Observed branch {branch} at {oid}")}),
            ..base.clone()
        }.seal()?;
        batch.append(&[tip])?;
    }
    Ok((batch.commit()?.new, matches))
}
