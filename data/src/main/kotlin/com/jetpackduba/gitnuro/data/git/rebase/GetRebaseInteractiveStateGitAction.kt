package com.jetpackduba.gitnuro.data.git.rebase

import com.jetpackduba.gitnuro.data.git.JGit
import com.jetpackduba.gitnuro.data.mappers.JGitRebaseTodoLineMapper
import com.jetpackduba.gitnuro.domain.RebaseConstants
import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.errors.GitError
import com.jetpackduba.gitnuro.domain.interfaces.IGetRebaseInteractiveStateGitAction
import com.jetpackduba.gitnuro.domain.models.RebaseInteractiveState
import org.eclipse.jgit.api.RebaseCommand
import java.io.File
import javax.inject.Inject

/**
 * Reads the state of an interactive rebase directly from the `rebase-merge` directory.
 *
 * - No `rebase-merge` directory: there is no interactive rebase in progress.
 * - `done` or `stopped-sha` exist: the rebase has already started processing commits and is either
 *   running or stopped waiting for the user (conflict, edit, ...). The commit being amended, if
 *   any, is read from the `amend` file.
 * - Otherwise the rebase is waiting for the user to review/modify `git-rebase-todo`.
 */
class GetRebaseInteractiveStateGitAction @Inject constructor(
    private val getRebaseAmendCommitIdGitAction: GetRebaseAmendCommitIdGitAction,
    private val jgit: JGit,
    private val rebaseTodoLineMapper: JGitRebaseTodoLineMapper,
) : IGetRebaseInteractiveStateGitAction {
    override suspend operator fun invoke(
        repositoryPath: String,
    ): Either<RebaseInteractiveState, GitError> = jgit.provide(repositoryPath) { git ->
        val rebaseMergeDir = File(git.repository.directory, RebaseCommand.REBASE_MERGE)
        val doneFile = File(rebaseMergeDir, RebaseConstants.DONE)
        val stoppedShaFile = File(rebaseMergeDir, RebaseConstants.STOPPED_SHA)

        when {
            !rebaseMergeDir.exists() -> RebaseInteractiveState.None

            doneFile.exists() || stoppedShaFile.exists() ->
                RebaseInteractiveState.ProcessingCommits(getRebaseAmendCommitIdGitAction(git))

            else -> {
                val todoPath = "${RebaseCommand.REBASE_MERGE}/${RebaseConstants.GIT_REBASE_TODO}"
                val lines = git.repository.readRebaseTodo(todoPath, false)

                RebaseInteractiveState.AwaitingInteraction(
                    lines.map { line -> rebaseTodoLineMapper.toDomain(line) }
                )
            }
        }
    }
}
