//! A normal clone downloads every version. Large repositories can instead keep
//! all commits and trees and fetch just the checked-out blobs in resumable packs.
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::time::Duration;

use crate::cli::{
    can_retry_with_schannel, check_cancelled, report_clone_progress, run, run_env, run_stdin, run_stream,
    with_batch_progress,
};
use crate::Error;

pub(super) const PENDING: &str = ".git/awegit-clone-pending";
const FIRST_BATCH: usize = 768;
const MAX_BATCH: usize = 4096;
const RETRIES: usize = 4;

fn interrupted(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    [
        "connection was reset",
        "connection reset by peer",
        "could not connect to server",
        "failed to connect to",
        "schannel: failed to receive handshake",
        "early eof",
        "unexpected eof while reading",
        "unexpected disconnect",
        "connection timed out",
        "operation timed out",
        "operation too slow",
        "http/2 stream",
        "empty reply from server",
        "curl 18 ",
        "curl 28 ",
        "curl 52 ",
        "curl 55 ",
        "curl 56 ",
        "curl 92 ",
    ]
    .iter()
    .any(|reason| lower.contains(reason))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clone_retries_only_transient_transfer_failures() {
        for message in [
            "RPC failed; curl 56 Recv failure: Connection was reset",
            "TLS connect error: error:0A000126:SSL routines::unexpected eof while reading",
            "Failed to connect to github.com:443 after 21523 ms: Could not connect to server",
            "fatal: early EOF",
        ] {
            assert!(interrupted(message), "{message}");
        }
        for message in [
            "awegit:cancelled:", "Authentication failed", "SSL certificate problem: self-signed certificate",
            "Remote repository not found", "could not create work tree dir", "No space left on device",
        ] {
            assert!(!interrupted(message), "{message}");
        }
        let mut calls = 0;
        let result = Transport::default().retry(Path::new("."), RETRIES, 0, || false, |_, _| {
            calls += 1;
            Err(Error::Git("early EOF".into()))
        });
        assert!(result.is_err());
        assert_eq!(calls, 1, "do not repeat a clone over files left by checkout");
    }
}

// Keep transport overrides local to this clone and its remaining batches.
#[derive(Default)]
struct Transport {
    schannel: bool,
}

impl Transport {
    fn retry<'a>(
        &mut self,
        repo: &Path,
        retries: usize,
        percent: u8,
        safe: impl Fn() -> bool,
        mut attempt: impl FnMut(usize, Vec<&'a str>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let mut n = 0;
        loop {
            check_cancelled()?;
            let mut args = Vec::new();
            if self.schannel {
                args.extend([
                    "-c",
                    "http.sslBackend=schannel",
                    "-c",
                    "http.schannelUseSSLCAInfo=true",
                ]);
            }
            match attempt(n, args) {
                Err(Error::Git(message)) if n < retries && interrupted(&message) && safe() => {
                    if message.contains("unexpected eof while reading") && can_retry_with_schannel() {
                        self.schannel = true;
                    }
                    report_clone_progress(repo, "cloneRetry", n + 1, retries, percent);
                    for _ in 0..(5 << n) {
                        check_cancelled()?;
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    n += 1;
                }
                result => return result,
            }
        }
    }
}

fn empty_or_missing(path: &Path) -> bool {
    match fs::read_dir(path) {
        Ok(mut entries) => entries.next().is_none(),
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
    }
}

/// Refuse to resume once checkout has started, a file appeared, or the
/// repository was repointed. Never store a second copy of a credentialed URL.
fn can_resume(path: &Path, url: &str) -> bool {
    let Ok(saved) = fs::read_to_string(path.join(PENDING)) else {
        return false;
    };
    if path.is_symlink()
        || path.join(".git").is_symlink()
        || path.join(".git/index").try_exists().unwrap_or(true)
        || !fs::read_dir(path).is_ok_and(|mut entries| {
            entries.all(|entry| entry.is_ok_and(|entry| entry.file_name() == ".git"))
        })
    {
        return false;
    }
    let Ok(repo) = crate::open_repo(path) else {
        return false;
    };
    let config = repo.config_snapshot();
    config
        .string("remote.origin.url")
        .is_some_and(|value| value.as_ref() == gix::bstr::BStr::new(url))
        && crate::current_head(path).as_deref() == Some(&saved)
}

pub(super) fn download(cwd: &Path, url: &str, path: &Path, large: bool) -> Result<(), Error> {
    let mut transport = Transport::default();
    let http = url.starts_with("https://") || url.starts_with("http://");
    if path.join(PENDING).is_file() {
        if !large || !can_resume(path, url) {
            return Err(Error::Git("Cannot resume. Use large repository mode with the original URL and unchanged folder, or choose an empty folder. / 无法续传。请勾选大仓库模式并使用原地址和未改动的目录，或选择空目录。".into()));
        }
    } else {
        let dest = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| Error::Path(path.display().to_string()))?;
        // A checkout or submodule error may leave a usable repository. Never
        // start another clone over it or remove its contents.
        let retries = if !http {
            0
        } else if large {
            RETRIES
        } else {
            1
        };
        transport.retry(
            path,
            retries,
            0,
            || empty_or_missing(path),
            |n, mut args| {
                if http && (large || n > 0) {
                    args.extend(["-c", "http.version=HTTP/1.1"]);
                }
                args.push("clone");
                if large {
                    args.extend(["--origin", "origin", "--filter=blob:none", "--no-checkout"]);
                } else {
                    args.push("--recurse-submodules");
                }
                args.extend(["--", url, dest]);
                run(cwd, &args).map(|_| ())
            },
        )?;
        if !large {
            return Ok(());
        }
        let Some(head) = crate::current_head(path) else {
            // Empty remote or no default branch.
            return Ok(());
        };
        fs::write(path.join(PENDING), head).map_err(|source| Error::Read {
            path: path.join(PENDING).display().to_string(),
            source,
        })?;
    }
    download_blobs(path, &mut transport)?;
    check_cancelled()?;
    if !can_resume(path, url) {
        return Err(Error::Git(
            "Clone destination changed before checkout. / 检出前克隆目录已发生变化。".into(),
        ));
    }
    // A one-tree merge populates an absent index without forcing a reset over
    // untracked files. --no-checkout suppresses clone's usual submodule step.
    // LFS pull can materialize media later, without changing repository config.
    run_env(
        path,
        &["read-tree", "-m", "-u", "HEAD"],
        &[("GIT_LFS_SKIP_SMUDGE", "1")],
    )?;
    fs::remove_file(path.join(PENDING)).map_err(|source| Error::Read {
        path: path.join(PENDING).display().to_string(),
        source,
    })?;
    if path.join(".gitmodules").is_file() {
        run(path, &["submodule", "update", "--init", "--recursive"])?;
    }
    Ok(())
}

fn download_blobs(path: &Path, transport: &mut Transport) -> Result<(), Error> {
    let missing = missing_blobs(path)?;
    if !missing.is_empty() {
        report_clone_progress(path, "receiving", 0, missing.len(), 0);
    }
    let mut done = 0;
    let mut batch = FIRST_BATCH;
    while done < missing.len() {
        let mut len = batch.min(missing.len() - done);
        transport.retry(
            path,
            RETRIES,
            (done * 100 / missing.len()) as u8,
            || true,
            |_, mut args| {
                let mut input = Vec::with_capacity(len * 41);
                for id in &missing[done..done + len] {
                    input.extend_from_slice(id);
                    input.push(b'\n');
                }
                let result = with_batch_progress(path, done, len, missing.len(), || {
                    args.extend([
                        "-c",
                        "http.version=HTTP/1.1",
                        "-c",
                        "fetch.negotiationAlgorithm=noop",
                        "fetch",
                        "--no-tags",
                        "--no-write-fetch-head",
                        "--no-recurse-submodules",
                        "--no-auto-maintenance",
                        "--filter=blob:none",
                        "--stdin",
                        "origin",
                    ]);
                    run_stdin(path, &args, &input).map(|_| ())
                });
                // A TLS handshake fails before any data arrives. Only shrink
                // packs after an interruption during the actual transfer.
                if let Err(Error::Git(message)) = &result {
                    if message.contains("early EOF") || message.contains("RPC failed") {
                        len = len.div_ceil(2);
                    }
                }
                result
            },
        )?;
        done += len;
        batch = (len * 2).min(MAX_BATCH);
    }
    Ok(())
}

fn missing_blobs(path: &Path) -> Result<Vec<Vec<u8>>, Error> {
    let mut ids = Vec::new();
    // Walk the tree, not the commit: older versions stay on the promisor remote.
    // Streaming also keeps the full object list out of the UI command log.
    run_stream(
        path,
        &[
            "rev-list",
            "--objects",
            "--no-object-names",
            "--missing=print",
            "HEAD^{tree}",
        ],
        None,
        |out| {
            for line in BufReader::new(out).split(b'\n') {
                let line = line?;
                if let Some(id) = line.strip_prefix(b"?") {
                    if !matches!(id.len(), 40 | 64) || !id.iter().all(u8::is_ascii_hexdigit) {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            "invalid Git object ID",
                        ));
                    }
                    ids.push(id.to_vec());
                }
            }
            Ok(())
        },
    )?;
    Ok(ids)
}
