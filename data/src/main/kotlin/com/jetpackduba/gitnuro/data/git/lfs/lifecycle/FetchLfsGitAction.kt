package com.jetpackduba.gitnuro.data.git.lfs.lifecycle

import com.jetpackduba.gitnuro.data.git.cli.GitCliRunner
import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.errors.GitError
import com.jetpackduba.gitnuro.domain.interfaces.IFetchLfsGitAction
import java.io.File
import javax.inject.Inject

class FetchLfsGitAction @Inject constructor(
    private val gitCliRunner: GitCliRunner,
) : IFetchLfsGitAction {
    override suspend operator fun invoke(worktreePath: String): Either<Unit, GitError> {
        return gitCliRunner.run(
            command = listOf("git", "lfs", "fetch"),
            workingDir = File(worktreePath),
            timeoutMs = LFS_TRANSFER_TIMEOUT_MS,
        ).toLfsCommandResult("git lfs fetch")
    }
}
