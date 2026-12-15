use std::collections::BTreeSet;
use std::io::Write;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::cli::{
    check_path, check_rev, run, run_env_committer_only, run_output, run_stdin,
    run_stdin_committer_only, with_read, with_shared_read,
};
use crate::Error;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    Text(String),
    File(String),
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FileSource {
    Staged,
    Unstaged,
    Commit(String),
}

fn resolve_commit(repo: &Path, rev: &str) -> Result<String, Error> {
    let revision = format!("{}^{{commit}}", check_rev(rev)?);
    let output = run(
        repo,
        &["rev-parse", "--verify", "--end-of-options", &revision],
    )?;
    Ok(String::from_utf8_lossy(&output.stdout).trim().into())
}

/// Save an inclusive range as a single mailbox file. Git skips merge commits.
pub fn export(repo: &Path, first: &str, last: &str, destination: &Path) -> Result<(), Error> {
    with_read(|| export_range(repo, first, last, destination))
}

fn export_range(repo: &Path, first: &str, last: &str, destination: &Path) -> Result<(), Error> {
    let first = resolve_commit(repo, first)?;
    let last = resolve_commit(repo, last)?;
    let mut args = vec![
        "format-patch",
        "--stdout",
        "--binary",
        "--full-index",
        "--no-cover-letter",
        "--no-thread",
        "--no-signature",
        "--no-notes",
        "--no-base",
        "--no-ext-diff",
        "--no-textconv",
        "--no-color",
        "--src-prefix=a/",
        "--dst-prefix=b/",
    ];
    let range;
    if first == last {
        args.extend(["-1", &last]);
    } else {
        let ancestry = run_output(repo, &["merge-base", "--is-ancestor", &first, &last])?;
        match ancestry.status.code() {
            Some(0) => {}
            Some(1) => {
                return Err(Error::Git(
                    "the first commit must be an ancestor of the last commit".into(),
                ))
            }
            _ => {
                return Err(Error::Git(
                    String::from_utf8_lossy(&ancestry.stderr).trim().into(),
                ))
            }
        }
        let parents = run(repo, &["show", "-s", "--format=%P", &first, "--"])?;
        let parents = String::from_utf8_lossy(&parents.stdout);
        if let Some(parent) = parents.split_whitespace().next() {
            range = format!("{parent}..{last}");
            args.push(&range);
        } else {
            args.extend(["--root", &last]);
        }
    }
    args.push("--");
    let output = run(repo, &args)?;
    if output.stdout.is_empty() {
        return Err(Error::Git(
            "this range contains no patches to export".into(),
        ));
    }
    save_patch(destination, |write| write(&output.stdout))
}

const DIFF_FLAGS: &[&str] = &[
    "--patch",
    "--binary",
    "--full-index",
    "--unified=3",
    "--no-color",
    "--no-ext-diff",
    "--no-textconv",
    "--no-relative",
    "--src-prefix=a/",
    "--dst-prefix=b/",
];

/// Export the selected side only. Keep raw Git bytes, including binary patches
/// and content beyond the preview limits, out of the webview.
pub fn export_files(
    repo: &Path,
    source: FileSource,
    files: &[String],
    destination: &Path,
) -> Result<(), Error> {
    with_shared_read(|| {
        let mut paths = files.iter().cloned().collect::<BTreeSet<_>>();
        for path in &paths {
            check_path(path)?;
        }
        let mut args = vec!["--literal-pathspecs"];
        let revision;
        match &source {
            FileSource::Commit(rev) => {
                revision = resolve_commit(repo, rev)?;
                // Path-limiting a rename to its destination turns it into an addition.
                for change in crate::commit_files(repo, &revision)? {
                    if paths.contains(&change.path) {
                        if let Some(old) = change.previous_path {
                            check_path(&old)?;
                            paths.insert(old);
                        }
                    }
                }
                args.extend([
                    "diff-tree",
                    "--root",
                    "--no-commit-id",
                    "--diff-merges=first-parent",
                    "-r",
                    "-M",
                    &revision,
                ]);
            }
            FileSource::Staged => args.extend(["diff", "--cached"]),
            FileSource::Unstaged => args.push("diff"),
        }
        args.extend_from_slice(DIFF_FLAGS);
        args.push("--");
        let paths = paths.iter().map(String::as_str).collect::<Vec<_>>();
        save_patch(destination, |write| {
            // git diff does not support --pathspec-from-file. Bound the command
            // line on Windows and write each batch directly to the temporary file.
            for group in paths.chunks(32) {
                if !matches!(source, FileSource::Commit(_)) {
                    check_workspace(repo, group, matches!(source, FileSource::Unstaged), write)?;
                }
                let mut diff = args.clone();
                diff.extend_from_slice(group);
                write(&run(repo, &diff)?.stdout)?;
            }
            Ok(())
        })
    })
}

type WritePatch<'a> = dyn FnMut(&[u8]) -> Result<(), Error> + 'a;

/// Reject unmerged entries and include untracked files without touching the index.
fn check_workspace(
    repo: &Path,
    paths: &[&str],
    unstaged: bool,
    write: &mut WritePatch<'_>,
) -> Result<(), Error> {
    let mut list = vec!["--literal-pathspecs", "ls-files", "-t", "-z", "--unmerged"];
    if unstaged {
        list.extend(["--others", "--exclude-standard"]);
    }
    list.push("--");
    list.extend_from_slice(paths);
    let entries = run(repo, &list)?;
    for entry in entries.stdout.split(|&b| b == 0).filter(|s| !s.is_empty()) {
        let Some(name) = entry.strip_prefix(b"? ") else {
            return Err(Error::Git(
                "resolve conflicts before exporting a patch".into(),
            ));
        };
        let name = String::from_utf8_lossy(name);
        if !paths.contains(&name.as_ref()) {
            return Err(Error::Path(name.into_owned()));
        }
        let mut add = vec!["diff", "--no-index"];
        add.extend_from_slice(DIFF_FLAGS);
        add.extend(["--", "/dev/null", if name == "-" { "./-" } else { &name }]);
        let output = run_output(repo, &add)?;
        // --no-index returns 1 for a successful diff with changes.
        if output.status.code() != Some(1) || output.stdout.is_empty() {
            return Err(Error::Git(format!(
                "could not export {name}: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        write(&output.stdout)?;
    }
    Ok(())
}

fn save_patch(
    destination: &Path,
    generate: impl FnOnce(&mut WritePatch<'_>) -> Result<(), Error>,
) -> Result<(), Error> {
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .ok_or_else(|| Error::Path(destination.display().to_string()))?;
    let write_error =
        |error| Error::Git(format!("could not save {}: {error}", destination.display()));
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(write_error)?;
    let mut empty = true;
    generate(&mut |bytes| {
        empty &= bytes.is_empty();
        file.write_all(bytes).map_err(write_error)
    })?;
    if empty {
        return Err(Error::Git(
            "no changes to export for the selected files".into(),
        ));
    }
    file.persist(destination)
        .map_err(|error| write_error(error.error))?;
    Ok(())
}

pub(crate) fn import(repo: &Path, source: Source, create_commits: bool) -> Result<(), Error> {
    let args = if create_commits {
        ["am", "--3way"]
    } else {
        ["apply", "--index"]
    };
    match source {
        Source::Text(text) if text.trim().is_empty() => {
            return Err(Error::Git("the patch is empty".into()))
        }
        Source::Text(text) if create_commits => {
            run_stdin_committer_only(repo, &args, text.as_bytes())?
        }
        Source::Text(text) => run_stdin(repo, &args, text.as_bytes())?,
        Source::File(path) => {
            let file = Path::new(&path);
            if !file.is_absolute() || !file.is_file() {
                return Err(Error::Git(format!("patch file does not exist: {path}")));
            }
            let args = [args[0], args[1], "--", &path];
            if create_commits {
                run_env_committer_only(repo, &args, &[])?
            } else {
                run(repo, &args)?
            }
        }
    };
    Ok(())
}
