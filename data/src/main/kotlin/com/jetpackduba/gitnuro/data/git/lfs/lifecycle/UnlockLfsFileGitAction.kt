package com.jetpackduba.gitnuro.data.git.lfs.lifecycle

import com.jetpackduba.gitnuro.data.git.cli.GitCliRunner
import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.errors.GenericError
import com.jetpackduba.gitnuro.domain.errors.GitError
import com.jetpackduba.gitnuro.domain.interfaces.IUnlockLfsFileGitAction
import java.io.File
import javax.inject.Inject

class UnlockLfsFileGitAction @Inject constructor(
    private val gitCliRunner: GitCliRunner,
) : IUnlockLfsFileGitAction {
    override suspend operator fun invoke(
        worktreePath: String,
        filePath: String,
        force: Boolean,
    ): Either<Unit, GitError> {
        val trimmedPath = filePath.trim()

        if (trimmedPath.isEmpty()) {
            return Either.Err(GenericError("The file path to unlock cannot be empty"))
        }

        val command = buildList {
            add("git")
            add("lfs")
            add("unlock")

            if (force) {
                add("--force")
            }

            add(trimmedPath)
        }

        return gitCliRunner.run(
            command = command,
            workingDir = File(worktreePath),
        ).toLfsCommandResult("git lfs unlock")
    }
}
