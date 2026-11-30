package com.jetpackduba.gitnuro.domain.usecases

import com.jetpackduba.gitnuro.common.TabScope
import com.jetpackduba.gitnuro.common.printError
import com.jetpackduba.gitnuro.domain.Pagination
import com.jetpackduba.gitnuro.domain.TabCoroutineScope
import com.jetpackduba.gitnuro.domain.UseCaseExecutor
import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.errors.mapOk
import com.jetpackduba.gitnuro.domain.interfaces.*
import com.jetpackduba.gitnuro.domain.models.RebaseInteractiveState
import com.jetpackduba.gitnuro.domain.models.RepositoryState
import com.jetpackduba.gitnuro.domain.repositories.DataState
import com.jetpackduba.gitnuro.domain.repositories.RepositoryDataRepository
import com.jetpackduba.gitnuro.domain.repositories.RepositoryStateRepository
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.launch
import javax.inject.Inject

private const val TAG = "RefreshDataUseCase"

@TabScope
class RefreshDataUseCase @Inject constructor(
    private val useCaseExecutor: UseCaseExecutor,
    private val getBranchesGitAction: IGetBranchesGitAction,
    private val getCurrentBranchGitAction: IGetCurrentBranchGitAction,
    private val repositoryDataRepository: RepositoryDataRepository,
    private val repositoryStateRepository: RepositoryStateRepository,
    private val getStashListGitAction: IGetStashListGitAction,
    private val loadAuthorGitAction: ILoadAuthorGitAction,
    private val getStatusGitAction: IGetStatusGitAction,
    private val getRemotesUseCase: GetRemotesUseCase,
    private val getSubmodulesGitAction: IGetSubmodulesGitAction,
    private val getTagsGitAction: IGetTagsGitAction,
    private val getRepositoryState: IGetRepositoryStateGitAction,
    private val getRebaseInteractiveStateGitAction: IGetRebaseInteractiveStateGitAction,
    private val getRebaseLinesFullMessageUseCase: GetRebaseLinesFullMessageUseCase,
    private val getPersistedCommitMessagesGitAction: IGetPersistedCommitMessagesGitAction,
    private val getLogUseCase: GetLogUseCase,
    private val scope: TabCoroutineScope,
) {
    /**
     * Pending refresh domains. A single consumer (see [init]) drains this channel, merging every
     * request that is already queued into one refresh pass, so concurrent callers can no longer
     * stack multiple overlapping refreshes.
     */
    private val pendingRefreshes = Channel<DataToRefresh>(Channel.UNLIMITED)

    init {
        scope.launch {
            consumeRefreshRequests()
        }
    }

    operator fun invoke(vararg dataToRefresh: DataToRefresh) {
        if (dataToRefresh.isEmpty()) return

        for (data in dataToRefresh) {
            pendingRefreshes.trySend(data)
        }
    }

    private suspend fun consumeRefreshRequests() {
        while (true) {
            val firstRequest = pendingRefreshes.receive()
            val requested = mutableSetOf(firstRequest)

            // Merge everything that arrived while the previous refresh was running.
            while (true) {
                val pendingRequest = pendingRefreshes.tryReceive().getOrNull() ?: break
                requested.add(pendingRequest)
            }

            try {
                refresh(requested)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                // Keep the consumer alive: a single failed refresh must not disable all future ones.
                printError(TAG, "Refresh failed: ${e.message}", e)
            }
        }
    }

    private suspend fun refresh(dataToRefresh: Set<DataToRefresh>) {
        val isRefreshAll = dataToRefresh.contains(DataToRefresh.ALL)

        // Emit the merged set once per refresh pass.
        repositoryStateRepository.refreshTriggered(dataToRefresh.toList())

        if (isRefreshAll || dataToRefresh.contains(DataToRefresh.BRANCHES)) {
            refreshBranches()
        }

        if (isRefreshAll || dataToRefresh.contains(DataToRefresh.STASHES)) {
            refreshStashes()
        }

        if (isRefreshAll || dataToRefresh.contains(DataToRefresh.STATUS)) {
            refreshStatus()
            refreshCommitMessages()
        }

        if (isRefreshAll || dataToRefresh.contains(DataToRefresh.GIT_CONFIG)) {
            refreshGitConfig()
        }

        if (isRefreshAll || dataToRefresh.contains(DataToRefresh.REMOTES)) {
            refreshRemotes()
        }

        if (isRefreshAll || dataToRefresh.contains(DataToRefresh.SUBMODULES)) {
            refreshSubmodules()
        }

        if (isRefreshAll || dataToRefresh.contains(DataToRefresh.TAGS)) {
            refreshTags()
        }

        if (isRefreshAll || dataToRefresh.contains(DataToRefresh.REPO_STATE)) {
            refreshRepositoryState()
        }

        if (isRefreshAll || dataToRefresh.contains(DataToRefresh.LOG)) {
            refreshLog()
        }
    }

    private suspend fun refreshCommitMessages() {
        useCaseExecutor.executeWithoutResult { repositoryPath ->
            repositoryDataRepository.updatePersistedCommitMessages {
                getPersistedCommitMessagesGitAction(repositoryPath)
            }
        }
    }

    private suspend fun refreshBranches() {
        useCaseExecutor.executeWithoutResult { repositoryPath ->
            repositoryDataRepository.updateLocalBranches {
                getBranchesGitAction(repositoryPath)
            }

            repositoryDataRepository.updateCurrentBranch {
                getCurrentBranchGitAction(repositoryPath)
            }
        }
    }

    private suspend fun refreshStashes() {
        useCaseExecutor.executeWithoutResult { repositoryPath ->
            repositoryDataRepository.updateStashes { getStashListGitAction(repositoryPath) }
        }
    }

    private suspend fun refreshLog() {
        useCaseExecutor.executeWithoutResult { repositoryPath ->
            repositoryDataRepository.updateLog {
                getLogUseCase(repositoryPath, pagination = Pagination.None)
            }
        }
    }

    private suspend fun refreshStatus() {
        useCaseExecutor.executeWithoutResult() { repositoryPath ->
            repositoryDataRepository.updateStatus {
                getStatusGitAction(repositoryPath)
            }
        }
    }

    private suspend fun refreshGitConfig() {
        useCaseExecutor.executeWithoutResult() { repositoryPath ->
            repositoryDataRepository.updateAuthor {
                loadAuthorGitAction(repositoryPath)
            }
        }
    }

    private suspend fun refreshRemotes() {
        useCaseExecutor.executeWithoutResult() { repositoryPath ->
            repositoryDataRepository.updateRemotes { getRemotesUseCase() }
        }
    }

    private suspend fun refreshSubmodules() {
        useCaseExecutor.executeWithoutResult() { repositoryPath ->
            repositoryDataRepository.updateSubmodules {
                getSubmodulesGitAction(repositoryPath)
            }
        }
    }

    private suspend fun refreshTags() {
        useCaseExecutor.executeWithoutResult() { repositoryPath ->
            repositoryDataRepository.updateTags {
                getTagsGitAction(repositoryPath)
            }
        }
    }

    private suspend fun refreshRepositoryState() {
        useCaseExecutor.executeWithoutResult() { repositoryPath ->
            repositoryDataRepository.updateRepositoryState {
                getRepositoryState(repositoryPath)
            }

            val state = (repositoryDataRepository.repositoryState.value as? DataState.Loaded<RepositoryState>)?.data

            if (state == RepositoryState.REBASING_INTERACTIVE) {
                repositoryDataRepository.updateRebaseInteractiveState {
                    when (val rebaseState = getRebaseInteractiveStateGitAction(repositoryPath)) {
                        is Either.Err -> rebaseState

                        is Either.Ok -> when (val value = rebaseState.value) {
                            is RebaseInteractiveState.AwaitingInteraction -> {
                                // The todo file only contains the abbreviated hash and the short
                                // message; load the full commit messages shown in the UI.
                                getRebaseLinesFullMessageUseCase(value.data)
                                    .mapOk { RebaseInteractiveState.AwaitingInteraction(it) }
                            }

                            is RebaseInteractiveState.None,
                            is RebaseInteractiveState.ProcessingCommits -> Either.Ok(value)
                        }
                    }
                }
            } else {
                repositoryDataRepository.updateRebaseInteractiveState {
                    Either.Ok(RebaseInteractiveState.None)
                }
            }
        }
    }
}

enum class DataToRefresh {
    ALL,
    BRANCHES,
    GIT_CONFIG,
    LOG,
    REMOTES,
    REPO_STATE,
    STASHES,
    STATUS,
    SUBMODULES,
    TAGS,
}
