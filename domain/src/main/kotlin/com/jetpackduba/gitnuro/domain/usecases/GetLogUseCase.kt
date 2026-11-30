package com.jetpackduba.gitnuro.domain.usecases

import com.jetpackduba.gitnuro.domain.GraphLogGenerator
import com.jetpackduba.gitnuro.domain.Pagination
import com.jetpackduba.gitnuro.domain.errors.AppError
import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.models.GraphCommits
import com.jetpackduba.gitnuro.domain.repositories.RepositoryDataRepository
import com.jetpackduba.gitnuro.domain.repositories.dataOrNull
import kotlinx.coroutines.flow.first
import javax.inject.Inject
import kotlin.math.max

private const val INITIAL_COMMITS_LOAD = 2000

class GetLogUseCase @Inject constructor(
    private val graphLogGenerator: GraphLogGenerator,
    private val repositoryDataRepository: RepositoryDataRepository,
) {
    suspend operator fun invoke(repository: String, pagination: Pagination): Either<GraphCommits, AppError> {
        // All these values are already loaded in the repository data repository, so generating the
        // log (including pagination) does not need to run any extra Git command. RefreshDataUseCase
        // updates branches, stashes, status, remotes and tags before the log, so they are available
        // by the time this is invoked. Missing or failed data degrades to empty values; for status
        // and current branch that only means the forced first lane is not reserved.
        val status = repositoryDataRepository.status.first().dataOrNull()
        val currentBranch = repositoryDataRepository.currentBranch.first().dataOrNull()

        val hasUncommittedChanges =
            status != null && (status.staged.isNotEmpty() || status.unstaged.isNotEmpty())

        val branches = repositoryDataRepository.localBranches.first().dataOrNull().orEmpty()
        val tags = repositoryDataRepository.tags.first().dataOrNull().orEmpty()
        val remotes = repositoryDataRepository.remotes.first().dataOrNull().orEmpty()
        val remoteBranches = remotes.flatMap { it.branchesList }
        val stashes = repositoryDataRepository.stashes.first().dataOrNull().orEmpty().map { it.hash }

        val hashes = branches.map { it.hash } +
                stashes +
                tags.map { it.commitHash } +
                remoteBranches.map { it.hash }

        val graphCommits = graphLogGenerator.generate(
            repository,
            maxCommits = max(repositoryDataRepository.maxCommitsToLoadLimit, INITIAL_COMMITS_LOAD),
            hashes,
            HashSet(stashes),
            forcedFirstLaneBranchHash = if (hasUncommittedChanges) currentBranch?.hash else null,
            pagination = pagination,
        )

        return Either.Ok(graphCommits)
    }
}
