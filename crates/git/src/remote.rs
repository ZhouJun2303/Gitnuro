use std::fs;
use std::io::Write;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::cli::{check_name, run, run_output, with_read};
use crate::Error;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refspecs {
    pub fetch: Vec<String>,
    pub push: Vec<String>,
}

fn config_error(error: impl std::fmt::Display) -> Error {
    Error::Git(format!("could not edit remote refspecs: {error}"))
}

pub(crate) fn check_remote(repo: &Path, name: &str) -> Result<(), Error> {
    check_name(name)?;
    let opened = crate::open_repo(repo)?;
    if !opened
        .remote_names()
        .iter()
        .any(|remote| remote.as_ref() == name.as_bytes())
    {
        return Err(Error::Git(format!("remote {name} no longer exists")));
    }
    Ok(())
}

fn values(repo: &Path, config: &[&str], key: &str) -> Result<Vec<String>, Error> {
    let mut args = vec!["config", "--no-includes", "--null"];
    args.extend_from_slice(config);
    args.extend(["--get-all", key]);
    let output = run_output(repo, &args)?;
    match output.status.code() {
        Some(0) => {
            let text = String::from_utf8(output.stdout).map_err(config_error)?;
            Ok(text.split_terminator('\0').map(str::to_owned).collect())
        }
        Some(1) => Ok(Vec::new()),
        _ => Err(config_error(String::from_utf8_lossy(&output.stderr).trim())),
    }
}

fn read_config(repo: &Path, config: &[&str], name: &str) -> Result<Refspecs, Error> {
    Ok(Refspecs {
        fetch: values(repo, config, &format!("remote.{name}.fetch"))?,
        push: values(repo, config, &format!("remote.{name}.push"))?,
    })
}

pub fn refspecs(repo: &Path, name: &str) -> Result<Refspecs, Error> {
    with_read(|| {
        check_remote(repo, name)?;
        read_config(repo, &["--local"], name)
    })
}

pub(crate) fn set_refspecs(
    repo: &Path,
    name: &str,
    expected: Refspecs,
    next: Refspecs,
) -> Result<(), Error> {
    let config = fs::canonicalize(crate::worktree::common_dir(repo)?.join("config"))
        .map_err(config_error)?;
    let permissions = fs::metadata(&config).map_err(config_error)?.permissions();
    let mut lock = gix::lock::File::acquire_to_update_resource_with_permissions(
        &config,
        gix::lock::acquire::Fail::Immediately,
        None,
        || permissions.clone(),
    )
    .map_err(config_error)?;
    check_remote(repo, name)?;
    if read_config(repo, &["--local"], name)? != expected {
        return Err(Error::Git(
            "the remote refspecs changed on disk; reopen the editor to load the current values"
                .into(),
        ));
    }
    if next == expected {
        return Ok(());
    }

    // Git parses each edited value in a disposable configuration without contacting a remote.
    let scratch = tempfile::tempdir().map_err(config_error)?;
    let mut validation = vec![
        "-c".to_string(),
        "remote.awegit-validation.url=.".to_string(),
    ];
    for (kind, old, new) in [
        ("fetch", &expected.fetch, &next.fetch),
        ("push", &expected.push, &next.push),
    ] {
        if old != new {
            for spec in new {
                if spec.contains(['\0', '\r', '\n']) {
                    return Err(Error::Git("each refspec must be on a single line".into()));
                }
                validation.extend([
                    "-c".to_string(),
                    format!("remote.awegit-validation.{kind}={spec}"),
                ]);
            }
        }
    }
    let mut args = validation.iter().map(String::as_str).collect::<Vec<_>>();
    args.extend(["ls-remote", "--get-url", "."]);
    run(scratch.path(), &args)?;

    // Git edits a private copy while its normal config.lock protects the original.
    // Publish both lists together, including when one is being removed entirely.
    let draft = scratch.path().join("config");
    fs::copy(&config, &draft).map_err(config_error)?;
    let file = draft
        .to_str()
        .ok_or_else(|| Error::Path(draft.display().to_string()))?;
    for (kind, old, new) in [
        ("fetch", &expected.fetch, &next.fetch),
        ("push", &expected.push, &next.push),
    ] {
        if old == new {
            continue;
        }
        let key = format!("remote.{name}.{kind}");
        let prefix = ["config", "--file", file, "--no-includes"];
        if !old.is_empty() {
            run(repo, &[&prefix[..], &["--unset-all", &key]].concat())?;
        }
        for spec in new {
            run(repo, &[&prefix[..], &["--add", "--", &key, spec]].concat())?;
        }
    }
    lock.write_all(&fs::read(&draft).map_err(config_error)?)
        .map_err(config_error)?;
    crate::cli::check_cancelled()?;
    lock.commit().map_err(config_error)?;
    Ok(())
}
