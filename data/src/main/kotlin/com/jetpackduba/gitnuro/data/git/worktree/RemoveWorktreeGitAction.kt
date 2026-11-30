package com.jetpackduba.gitnuro.data.git.worktree

import com.jetpackduba.gitnuro.data.git.cli.GitCliRunner
import com.jetpackduba.gitnuro.data.git.cli.toCommandResult
import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.errors.GenericError
import com.jetpackduba.gitnuro.domain.errors.GitError
import com.jetpackduba.gitnuro.domain.interfaces.IRemoveWorktreeGitAction
import java.io.File
import javax.inject.Inject

class RemoveWorktreeGitAction @Inject constructor(
    private val gitCliRunner: GitCliRunner,
) : IRemoveWorktreeGitAction {
    override suspend operator fun invoke(
        worktreePath: String,
        worktreeToRemovePath: String,
        force: Boolean,
    ): Either<Unit, GitError> {
        val trimmedTarget = worktreeToRemovePath.trim()

        if (trimmedTarget.isEmpty()) {
            return Either.Err(GenericError("The worktree path cannot be empty"))
        }

        val command = buildList {
            add("git")
            add("worktree")
            add("remove")

            if (force) {
                add("--force")
            }

            add(trimmedTarget)
        }

        return gitCliRunner.run(
            command = command,
            workingDir = File(worktreePath),
        ).toCommandResult("git worktree remove")
    }
}
