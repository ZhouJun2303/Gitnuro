package com.jetpackduba.gitnuro.data.git.lfs.lifecycle

import com.jetpackduba.gitnuro.data.git.cli.CliResult
import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.errors.GenericError
import com.jetpackduba.gitnuro.domain.errors.GitError

internal const val LFS_NOT_INSTALLED_MESSAGE = "Git LFS is not installed or not available in PATH."

/**
 * `git lfs fetch` and `git lfs prune` move large amounts of data, so they get a more generous
 * timeout than the default one used for local, fast commands.
 */
internal const val LFS_TRANSFER_TIMEOUT_MS = 10 * 60 * 1000L

/**
 * Builds an error for a failed `git lfs` invocation. When the output indicates that Git LFS is not
 * installed, a stable, user friendly message is returned so the LFS dialog can show it verbatim.
 */
internal fun lfsCliError(cliResult: CliResult, operation: String): GenericError {
    val details = cliResult.stderr.trim().ifBlank { cliResult.stdout.trim() }.lowercase()

    val isLfsMissing = details.contains("not a git command") ||
            details.contains("git-lfs: not found") ||
            details.contains("git-lfs is not installed") ||
            details.contains("lfs: command not found")

    return if (isLfsMissing) {
        GenericError(LFS_NOT_INSTALLED_MESSAGE)
    } else {
        GenericError(cliResult.failureMessage(operation))
    }
}

internal fun Either<CliResult, GitError>.toLfsCommandResult(operation: String): Either<Unit, GitError> =
    when (this) {
        is Either.Err -> Either.Err(error)
        is Either.Ok -> if (value.isSuccess) {
            Either.Ok(Unit)
        } else {
            Either.Err(lfsCliError(value, operation))
        }
    }
