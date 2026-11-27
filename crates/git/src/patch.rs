use std::io::Write;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::cli::{
    check_rev, run, run_env_committer_only, run_output, run_stdin, run_stdin_committer_only,
    with_read,
};
use crate::Error;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    Text(String),
    File(String),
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
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .ok_or_else(|| Error::Path(destination.display().to_string()))?;
    let write_error =
        |error| Error::Git(format!("could not save {}: {error}", destination.display()));
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(write_error)?;
    file.write_all(&output.stdout).map_err(write_error)?;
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
