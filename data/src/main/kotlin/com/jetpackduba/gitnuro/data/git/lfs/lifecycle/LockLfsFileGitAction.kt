package com.jetpackduba.gitnuro.data.git.lfs.lifecycle

import com.jetpackduba.gitnuro.data.git.cli.GitCliRunner
import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.errors.GenericError
import com.jetpackduba.gitnuro.domain.errors.GitError
import com.jetpackduba.gitnuro.domain.interfaces.ILockLfsFileGitAction
import java.io.File
import javax.inject.Inject

class LockLfsFileGitAction @Inject constructor(
    private val gitCliRunner: GitCliRunner,
) : ILockLfsFileGitAction {
    override suspend operator fun invoke(
        worktreePath: String,
        filePath: String,
    ): Either<Unit, GitError> {
        val trimmedPath = filePath.trim()

        if (trimmedPath.isEmpty()) {
            return Either.Err(GenericError("The file path to lock cannot be empty"))
        }

        return gitCliRunner.run(
            command = listOf("git", "lfs", "lock", trimmedPath),
            workingDir = File(worktreePath),
        ).toLfsCommandResult("git lfs lock")
    }
}
