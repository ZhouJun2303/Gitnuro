package com.jetpackduba.gitnuro.ui.dialogs

import com.jetpackduba.gitnuro.TabViewModel
import com.jetpackduba.gitnuro.app.generated.resources.*
import com.jetpackduba.gitnuro.domain.AppStateManager
import com.jetpackduba.gitnuro.domain.FuzzyMatch
import com.jetpackduba.gitnuro.domain.models.Branch
import com.jetpackduba.gitnuro.domain.models.PullType
import com.jetpackduba.gitnuro.domain.models.Tag
import com.jetpackduba.gitnuro.domain.repositories.RepositoryDataRepository
import com.jetpackduba.gitnuro.domain.repositories.dataOrNull
import com.jetpackduba.gitnuro.domain.usecases.CheckoutBranchUseCase
import com.jetpackduba.gitnuro.domain.usecases.CheckoutCommitUseCase
import com.jetpackduba.gitnuro.domain.usecases.DataToRefresh
import com.jetpackduba.gitnuro.domain.usecases.FetchAllBranchUseCase
import com.jetpackduba.gitnuro.domain.usecases.OpenPathInSystemUseCase
import com.jetpackduba.gitnuro.domain.usecases.PopStashUseCase
import com.jetpackduba.gitnuro.domain.usecases.PullBranchUseCase
import com.jetpackduba.gitnuro.domain.usecases.PushBranchUseCase
import com.jetpackduba.gitnuro.domain.usecases.RefreshDataUseCase
import com.jetpackduba.gitnuro.domain.usecases.StashChangesUseCase
import com.jetpackduba.gitnuro.system.OpenFilePickerUseCase
import com.jetpackduba.gitnuro.system.PickerType
import com.jetpackduba.gitnuro.ui.AppViewModel
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch
import org.jetbrains.compose.resources.DrawableResource
import java.io.File
import javax.inject.Inject

/**
 * Identifiers used by [QuickLaunchItem.actionId]. The target of an action (a branch name, a tag
 * name or a repository path) is carried by the item title/subtitle instead of the identifier so a
 * single id can describe how to execute a whole category of items.
 */
object QuickLaunchActionIds {
    const val REFRESH = "refresh"
    const val FETCH_ALL = "fetch_all"
    const val PULL = "pull"
    const val PUSH = "push"
    const val STASH = "stash"
    const val POP_STASH = "pop_stash"
    const val CREATE_BRANCH = "create_branch"
    const val OPEN_REPOSITORY = "open_repository"
    const val OPEN_RECENT_REPOSITORY = "open_recent_repository"
    const val NEW_TAB = "new_tab"
    const val SETTINGS = "settings"
    const val SIGNOFF = "signoff"
    const val CLONE = "clone"
    const val OPEN_IN_FILE_MANAGER = "open_in_file_manager"
    const val CHECKOUT_BRANCH = "checkout_branch"
    const val CHECKOUT_TAG = "checkout_tag"
}

enum class QuickLaunchCategory(val title: String) {
    COMMANDS("Commands"),
    BRANCHES("Branches"),
    TAGS("Tags"),
    REPOSITORIES("Repositories"),
}

data class QuickLaunchItem(
    val title: String,
    val subtitle: String?,
    val icon: DrawableResource,
    val category: QuickLaunchCategory,
    val actionId: String,
)

private const val MAX_RESULTS_PER_CATEGORY = 12
private const val MAX_TOTAL_RESULTS = 50

class QuickActionsViewModel @Inject constructor(
    private val refreshDataUseCase: RefreshDataUseCase,
    private val openPathInSystemUseCase: OpenPathInSystemUseCase,
    private val repositoryDataRepository: RepositoryDataRepository,
    private val checkoutBranchUseCase: CheckoutBranchUseCase,
    private val checkoutCommitUseCase: CheckoutCommitUseCase,
    private val fetchAllBranchUseCase: FetchAllBranchUseCase,
    private val pullBranchUseCase: PullBranchUseCase,
    private val pushBranchUseCase: PushBranchUseCase,
    private val stashChangesUseCase: StashChangesUseCase,
    private val popStashUseCase: PopStashUseCase,
    private val appStateManager: AppStateManager,
    private val openFilePickerUseCase: OpenFilePickerUseCase,
    private val appViewModel: AppViewModel,
) : TabViewModel() {

    private val commands = listOf(
        QuickLaunchItem(
            title = "Refresh repository",
            subtitle = "Reload all repository data",
            icon = Res.drawable.refresh,
            category = QuickLaunchCategory.COMMANDS,
            actionId = QuickLaunchActionIds.REFRESH,
        ),
        QuickLaunchItem(
            title = "Fetch all",
            subtitle = "Fetch from every remote",
            icon = Res.drawable.fetch,
            category = QuickLaunchCategory.COMMANDS,
            actionId = QuickLaunchActionIds.FETCH_ALL,
        ),
        QuickLaunchItem(
            title = "Pull",
            subtitle = "Pull the current branch",
            icon = Res.drawable.download,
            category = QuickLaunchCategory.COMMANDS,
            actionId = QuickLaunchActionIds.PULL,
        ),
        QuickLaunchItem(
            title = "Push",
            subtitle = "Push the current branch",
            icon = Res.drawable.upload,
            category = QuickLaunchCategory.COMMANDS,
            actionId = QuickLaunchActionIds.PUSH,
        ),
        QuickLaunchItem(
            title = "Stash changes",
            subtitle = "Stash all local changes",
            icon = Res.drawable.stash,
            category = QuickLaunchCategory.COMMANDS,
            actionId = QuickLaunchActionIds.STASH,
        ),
        QuickLaunchItem(
            title = "Pop stash",
            subtitle = "Apply and drop the latest stash",
            icon = Res.drawable.apply_stash,
            category = QuickLaunchCategory.COMMANDS,
            actionId = QuickLaunchActionIds.POP_STASH,
        ),
        QuickLaunchItem(
            title = "Create branch",
            subtitle = "Open the new branch dialog",
            icon = Res.drawable.branch,
            category = QuickLaunchCategory.COMMANDS,
            actionId = QuickLaunchActionIds.CREATE_BRANCH,
        ),
        QuickLaunchItem(
            title = "Open repository",
            subtitle = "Pick a repository to open in this tab",
            icon = Res.drawable.folder_open,
            category = QuickLaunchCategory.COMMANDS,
            actionId = QuickLaunchActionIds.OPEN_REPOSITORY,
        ),
        QuickLaunchItem(
            title = "New tab",
            subtitle = "Open a new empty tab",
            icon = Res.drawable.add,
            category = QuickLaunchCategory.COMMANDS,
            actionId = QuickLaunchActionIds.NEW_TAB,
        ),
        QuickLaunchItem(
            title = "Settings",
            subtitle = "Open the application settings",
            icon = Res.drawable.settings,
            category = QuickLaunchCategory.COMMANDS,
            actionId = QuickLaunchActionIds.SETTINGS,
        ),
        QuickLaunchItem(
            title = "Signoff config",
            subtitle = "Configure the commit sign-off",
            icon = Res.drawable.sign,
            category = QuickLaunchCategory.COMMANDS,
            actionId = QuickLaunchActionIds.SIGNOFF,
        ),
        QuickLaunchItem(
            title = "Open in file manager",
            subtitle = "Show the repository in the system file manager",
            icon = Res.drawable.code,
            category = QuickLaunchCategory.COMMANDS,
            actionId = QuickLaunchActionIds.OPEN_IN_FILE_MANAGER,
        ),
        QuickLaunchItem(
            title = "Clone repository",
            subtitle = "Clone a new repository",
            icon = Res.drawable.download,
            category = QuickLaunchCategory.COMMANDS,
            actionId = QuickLaunchActionIds.CLONE,
        ),
    )

    @Volatile
    private var branches: List<Branch> = emptyList()

    @Volatile
    private var tags: List<Tag> = emptyList()

    @Volatile
    private var currentBranchName: String = ""

    /**
     * Every item that can be searched, in category order (commands, branches, tags, repositories).
     */
    val allItems: StateFlow<List<QuickLaunchItem>> = combine(
        repositoryDataRepository.localBranches,
        repositoryDataRepository.currentBranch,
        repositoryDataRepository.tags,
        appStateManager.latestOpenedRepositoriesPaths,
    ) { branchesState, currentBranchState, tagsState, repositories ->
        val loadedBranches = branchesState.dataOrNull().orEmpty()
        val currentBranch = currentBranchState.dataOrNull()
        val loadedTags = tagsState.dataOrNull().orEmpty()

        branches = loadedBranches
        tags = loadedTags
        currentBranchName = currentBranch?.simpleName.orEmpty()

        buildList {
            addAll(commands)

            loadedBranches
                .filterNot { it.name == currentBranch?.name }
                .forEach { branch ->
                    add(
                        QuickLaunchItem(
                            title = branch.simpleName,
                            subtitle = null,
                            icon = Res.drawable.branch,
                            category = QuickLaunchCategory.BRANCHES,
                            actionId = QuickLaunchActionIds.CHECKOUT_BRANCH,
                        )
                    )
                }

            loadedTags.forEach { tag ->
                add(
                    QuickLaunchItem(
                        title = tag.simpleName,
                        subtitle = null,
                        icon = Res.drawable.tag,
                        category = QuickLaunchCategory.TAGS,
                        actionId = QuickLaunchActionIds.CHECKOUT_TAG,
                    )
                )
            }

            repositories.forEach { path ->
                add(
                    QuickLaunchItem(
                        title = File(path).name.ifBlank { path },
                        subtitle = path,
                        icon = Res.drawable.folder,
                        category = QuickLaunchCategory.REPOSITORIES,
                        actionId = QuickLaunchActionIds.OPEN_RECENT_REPOSITORY,
                    )
                )
            }
        }
    }.stateIn(
        scope = viewModelScope,
        started = SharingStarted.Eagerly,
        initialValue = commands,
    )

    /**
     * Returns the items that match [query], grouped by category and sorted by fuzzy score inside
     * each category. The work is small (the sources are capped), so it can run on the UI thread.
     */
    fun search(query: String): List<QuickLaunchItem> {
        val trimmedQuery = query.trim()
        val items = allItems.value

        val scoredItems = if (trimmedQuery.isEmpty()) {
            items.map { ScoredQuickLaunchItem(it, 0) }
        } else {
            items.mapNotNull { item ->
                val titleScore = FuzzyMatch.fuzzyScore(trimmedQuery, item.title)
                val subtitleScore = item.subtitle?.let { FuzzyMatch.fuzzyScore(trimmedQuery, it) }
                val bestScore = listOfNotNull(titleScore, subtitleScore).maxOrNull()

                if (bestScore == null) {
                    null
                } else {
                    ScoredQuickLaunchItem(item, bestScore)
                }
            }
        }

        val itemsByCategory = scoredItems.groupBy { it.item.category }

        return QuickLaunchCategory.values()
            .flatMap { category ->
                // Never truncate command items: there are few of them and all of them must stay
                // reachable from the palette.
                val categoryLimit = if (category == QuickLaunchCategory.COMMANDS) {
                    Int.MAX_VALUE
                } else {
                    MAX_RESULTS_PER_CATEGORY
                }

                itemsByCategory[category]
                    .orEmpty()
                    .sortedByDescending { it.score }
                    .take(categoryLimit)
                    .map { it.item }
            }
            .take(MAX_TOTAL_RESULTS)
    }

    fun refreshRepository() = refreshDataUseCase(DataToRefresh.ALL)

    fun fetchAll() = fetchAllBranchUseCase()

    fun pull() {
        pullBranchUseCase(
            pullType = PullType.DEFAULT,
            automaticStashDescription = "Pull from Quick Launch (branch: $currentBranchName)",
        )
    }

    fun push() = pushBranchUseCase(force = false, pushTags = false)

    fun stash() = stashChangesUseCase(null)

    fun popStash() = popStashUseCase(null)

    fun checkoutBranch(branchName: String) {
        val branch = branches.firstOrNull { it.simpleName == branchName } ?: return
        checkoutBranchUseCase(branch)
    }

    fun checkoutTag(tagName: String) {
        val tag = tags.firstOrNull { it.simpleName == tagName } ?: return
        checkoutCommitUseCase(tag.commitHash)
    }

    fun openProjectInFileExplorer() {
        val path = repositoryDataRepository.repositoryPath ?: return
        openPathInSystemUseCase(path)
    }

    /**
     * Opens [path] as a new tab. The coroutine starts undispatched because `addNewTabFromPath` has
     * no suspension points: the tab is added before the Quick Launch dialog is removed and its
     * view model is cleared.
     */
    fun openRepository(path: String) {
        viewModelScope.launch(start = CoroutineStart.UNDISPATCHED) {
            appViewModel.addNewTabFromPath(path, selectTab = true)
        }
    }

    /**
     * Opens the native directory picker. This call is synchronous, like the one used by the
     * repository menu, and does nothing when the user cancels.
     */
    fun pickAndOpenRepository() {
        val basePath = repositoryDataRepository.repositoryPath ?: appStateManager.latestOpenedRepositoryPath
        val path = openFilePickerUseCase(PickerType.DIRECTORIES, basePath) ?: return
        openRepository(path)
    }

    fun openNewTab() = appViewModel.addNewEmptyTab()

    private data class ScoredQuickLaunchItem(val item: QuickLaunchItem, val score: Int)
}
