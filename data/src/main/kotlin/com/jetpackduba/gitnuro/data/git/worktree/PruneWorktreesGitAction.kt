package com.jetpackduba.gitnuro.data.git.worktree

import com.jetpackduba.gitnuro.data.git.cli.GitCliRunner
import com.jetpackduba.gitnuro.data.git.cli.toCommandResult
import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.errors.GitError
import com.jetpackduba.gitnuro.domain.interfaces.IPruneWorktreesGitAction
import java.io.File
import javax.inject.Inject

class PruneWorktreesGitAction @Inject constructor(
    private val gitCliRunner: GitCliRunner,
) : IPruneWorktreesGitAction {
    override suspend operator fun invoke(worktreePath: String): Either<Unit, GitError> {
        return gitCliRunner.run(
            command = listOf("git", "worktree", "prune"),
            workingDir = File(worktreePath),
        ).toCommandResult("git worktree prune")
    }
}
