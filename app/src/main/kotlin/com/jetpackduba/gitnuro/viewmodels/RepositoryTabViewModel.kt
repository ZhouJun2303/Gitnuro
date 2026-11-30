package com.jetpackduba.gitnuro.viewmodels

import androidx.navigation3.runtime.NavBackStack
import androidx.navigation3.runtime.NavKey
import com.jetpackduba.gitnuro.Screen
import com.jetpackduba.gitnuro.TabViewModel
import com.jetpackduba.gitnuro.common.currentOs
import com.jetpackduba.gitnuro.common.printError
import com.jetpackduba.gitnuro.common.printLog
import com.jetpackduba.gitnuro.common.systemSeparator
import com.jetpackduba.gitnuro.di.TabComponent
import com.jetpackduba.gitnuro.domain.MAX_COMPLETED_TASKS_KEPT
import com.jetpackduba.gitnuro.domain.TabCoroutineScope
import com.jetpackduba.gitnuro.domain.UseCaseExecutor
import com.jetpackduba.gitnuro.domain.credentials.CredentialsState
import com.jetpackduba.gitnuro.domain.credentials.CredentialsStateManager
import com.jetpackduba.gitnuro.domain.extensions.removeGitSuffix
import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.errors.GenericError
import com.jetpackduba.gitnuro.domain.interfaces.ICloseRepositoryGitAction
import com.jetpackduba.gitnuro.domain.interfaces.IFileChangesWatcher
import com.jetpackduba.gitnuro.domain.interfaces.IInitLocalRepositoryGitAction
import com.jetpackduba.gitnuro.domain.models.RepositoryIndexEntry
import com.jetpackduba.gitnuro.domain.models.RepositorySelectionState
import com.jetpackduba.gitnuro.domain.models.WorkspaceIndexState
import com.jetpackduba.gitnuro.domain.models.WorkspaceIndexing
import com.jetpackduba.gitnuro.domain.models.WorkspaceRoot
import com.jetpackduba.gitnuro.domain.models.WorkspaceScanResult
import com.jetpackduba.gitnuro.domain.repositories.CompletedTask
import com.jetpackduba.gitnuro.domain.repositories.FailureSeverity
import com.jetpackduba.gitnuro.domain.repositories.AppSettingsRepository
import com.jetpackduba.gitnuro.domain.repositories.RepositoryDataRepository
import com.jetpackduba.gitnuro.domain.repositories.RepositoryStateRepository
import com.jetpackduba.gitnuro.domain.usecases.FetchAllBranchUseCase
import com.jetpackduba.gitnuro.domain.usecases.OpenRepositoryUseCase
import com.jetpackduba.gitnuro.domain.usecases.ScanRepositoriesUseCase
import com.jetpackduba.gitnuro.domain.usecases.SetRepositorySelectionStateToNoneUseCase
import com.jetpackduba.gitnuro.extensions.stateIn
import com.jetpackduba.gitnuro.domain.AppStateManager
import com.jetpackduba.gitnuro.system.OpenFilePickerUseCase
import com.jetpackduba.gitnuro.system.OpenUrlInBrowserUseCase
import com.jetpackduba.gitnuro.system.PickerType
import com.jetpackduba.gitnuro.ui.AppViewModel
import com.jetpackduba.gitnuro.ui.IVerticalSplitPaneConfig
import com.jetpackduba.gitnuro.ui.VerticalSplitPaneConfig
import com.jetpackduba.gitnuro.ui.components.TabInformationProvider
import com.jetpackduba.gitnuro.updates.Update
import com.jetpackduba.gitnuro.updates.UpdatesRepository
import dagger.assisted.Assisted
import dagger.assisted.AssistedFactory
import dagger.assisted.AssistedInject
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.cancel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.*
import kotlinx.coroutines.launch
import java.io.File
import java.util.UUID
import java.util.concurrent.atomic.AtomicInteger
import kotlin.coroutines.cancellation.CancellationException
import kotlin.time.Duration.Companion.milliseconds

private const val MIN_TIME_AFTER_GIT_OPERATION = 2000L

/** How old a workspace index may be before opening the dialog triggers a rescan. */
private const val WORKSPACE_INDEX_REFRESH_INTERVAL_MS = 60_000L

private const val TAG = "RepositoryTabViewModel"

/**
 * Contains all the information related to a tab and its subcomponents (smaller composables like the log, branches,
 * commit changes, etc.). It holds a reference to every view model because this class lives as long as the tab is open (survives
 * across full app recompositions), therefore, tab's content can be recreated with these view models.
 */
class RepositoryTabViewModel @AssistedInject constructor(
    private val initLocalRepositoryGitAction: IInitLocalRepositoryGitAction,
    val appStateManager: AppStateManager,
    private val fileChangesWatcher: IFileChangesWatcher,
    private val closeRepositoryGitAction: ICloseRepositoryGitAction,
    private val credentialsStateManager: CredentialsStateManager,
    private val openFilePickerUseCase: OpenFilePickerUseCase,
    private val openUrlInBrowserUseCase: OpenUrlInBrowserUseCase,
    private val tabScope: TabCoroutineScope,
    private val verticalSplitPaneConfig: VerticalSplitPaneConfig,
    private val openRepositoryUseCase: OpenRepositoryUseCase,
    private val scanRepositoriesUseCase: ScanRepositoriesUseCase,
    private val appSettingsRepository: AppSettingsRepository,
    private val appViewModel: AppViewModel,
    private val repositoryDataRepository: RepositoryDataRepository,
    private val repositoryStateRepository: RepositoryStateRepository,
    private val setRepositorySelectionStateToNoneUseCase: SetRepositorySelectionStateToNoneUseCase,
    private val useCaseExecutor: UseCaseExecutor,
    private val fetchAllBranchUseCase: FetchAllBranchUseCase,
    private val tabComponent: TabComponent,
    @Assisted private val initialPath: String?,
    updatesRepository: UpdatesRepository,
) : IVerticalSplitPaneConfig by verticalSplitPaneConfig,
    TabViewModel(),
    TabInformationProvider {
    @AssistedFactory
    interface Factory {
        fun create(initialPath: String?): RepositoryTabViewModel
    }

    private var alreadyLoaded = false

    val savedStates = mutableMapOf<String, Pair<Any?, Any?>>()

    val viewModelsMap = mutableMapOf<NavKey, TabViewModel>()

    fun <T : TabViewModel> getViewModel(key: NavKey, provideVM: (TabComponent) -> T): T {
        if (!viewModelsMap.contains(key)) {
            viewModelsMap[key] = provideVM(tabComponent)
        }

        return viewModelsMap.getValue(key) as T
    }

    fun removeViewModel(key: NavKey) {
        if (!backStack.contains(key)) {
            printLog(TAG, "TAB ${tabName.value} - Removing view model for key $key")
            viewModelsMap[key]?.onClear()
            viewModelsMap.remove(key)
        } else {
            printLog(TAG, "TAB ${tabName.value} - Keeping view model for key $key")
        }
    }


    private val allErrors = repositoryStateRepository
        .completedTasks
        .map { it.filterIsInstance<CompletedTask.Failure>() }
        .distinctUntilChanged()

    private val alreadyDisplayedCompletedTasks = MutableStateFlow<List<CompletedTask>>(emptyList())

    val severeErrors = combine(
        allErrors,
        alreadyDisplayedCompletedTasks.filterIsInstance<List<CompletedTask.Failure>>()
    ) { allErrors, alreadyDisplayedErrors ->
        allErrors - alreadyDisplayedErrors
    }
        .map { it.filter { it.severity == FailureSeverity.HIGH } }
        .distinctUntilChanged()
        .stateIn(emptyList())

    val notifications = combine(
        repositoryStateRepository.completedTasks,
        alreadyDisplayedCompletedTasks,
    ) { tasks, alreadyDisplayedTasks ->
        tasks - alreadyDisplayedTasks
    }
        .map { tasks ->
            tasks.filter { task ->
                when (task) {
                    is CompletedTask.Failure if task.severity == FailureSeverity.HIGH -> false
                    else -> true
                }
            }
        }
        .stateIn(emptyList())

    val repositorySelectionState: StateFlow<RepositorySelectionState> =
        repositoryDataRepository.repositorySelectionState


    val repositoryPath = repositoryDataRepository
        .repositorySelectionState
        .map { state ->
            ((state as? RepositorySelectionState.Open)?.path ?: initialPath)?.removeGitSuffix()
        }
        .stateIn(null)

    override val tabName: StateFlow<String?> = repositoryDataRepository
        .repositorySelectionState
        .map { state ->
            val path = ((state as? RepositorySelectionState.Open)?.path ?: initialPath)?.removeGitSuffix()

            path?.split(systemSeparator)?.lastOrNull()
        }
        .stateIn(null)

    override val extraInfo: StateFlow<String?> = repositoryPath

    val backStack = NavBackStack<Screen>(
        if (initialPath == null) {
            Screen.Welcome
        } else {
            Screen.RepositoryLoading
        }
    )

    val processingTask = repositoryStateRepository.currentTask
        .debounce(300L.milliseconds)
        .stateIn(initialValue = null)

    val credentialsState: StateFlow<CredentialsState> = credentialsStateManager.credentialsState


    fun openRepository(directory: String) {
        viewModelScope.launch {
            printLog(TAG, "Trying to open repository ${directory}")

            openRepositoryUseCase(directory)
        }
    }

    fun completedTaskAlreadyShown(task: CompletedTask) {
        alreadyDisplayedCompletedTasks.update {
            it
                .toMutableList()
                .apply { add(task) }
                .takeLast(MAX_COMPLETED_TASKS_KEPT)
        }
    }

    fun credentialsDenied() {
        credentialsStateManager.credentialsDenied()
    }

    fun httpCredentialsAccepted(user: String, password: String) {
        credentialsStateManager.httpCredentialsAccepted(user, password)
    }

    fun sshCredentialsAccepted(password: String) {
        credentialsStateManager.sshCredentialsAccepted(password)
    }

    fun gpgCredentialsAccepted(password: String) {
        credentialsStateManager.gpgCredentialsAccepted(password)
    }

    fun lfsCredentialsAccepted(user: String, password: String) {
        credentialsStateManager.lfsCredentialsAccepted(user, password)
    }

    override fun dispose() {
        cancelWorkspaceIndexJob()
        fileChangesWatcher.close()
        tabScope.cancel()

        val repositoryPath = repositoryDataRepository.repositoryPath

        if (repositoryPath != null) {
            runCatching { closeRepositoryGitAction(repositoryPath) }
                .onFailure {
                    printError(TAG, "Could not release the Git repository at $repositoryPath", it as? Exception)
                }
        }

        repositoryDataRepository.clearAll()
    }

    fun openDirectoryPicker(): String? {
        val latestDirectoryOpened = appStateManager.latestOpenedRepositoryPath

        return openFilePickerUseCase(PickerType.DIRECTORIES, latestDirectoryOpened)
    }

    /**
     * Workspace roots configured by the user. Backed by the persisted settings flow, so every tab sees the same
     * roots as soon as they are added or removed. The flow is collected while the welcome page observes it.
     */
    val workspaceRoots: StateFlow<List<WorkspaceRoot>> = appSettingsRepository.workspaceRoots
        .stateIn(viewModelScope, SharingStarted.Lazily, emptyList())

    private val _workspaceIndexState = MutableStateFlow<WorkspaceIndexState>(WorkspaceIndexState.Idle)
    val workspaceIndexState: StateFlow<WorkspaceIndexState> = _workspaceIndexState.asStateFlow()

    @Volatile
    private var workspaceIndexJob: Job? = null

    /**
     * Incremented every time the current index becomes obsolete. A scan only publishes its result when its
     * generation is still the latest one, so a cancelled scan can never overwrite a newer state.
     */
    private val workspaceIndexGeneration = AtomicInteger(0)

    @Volatile
    private var lastWorkspaceScanAtMillis: Long = 0L

    @Volatile
    private var lastLoadedWorkspaceIndex: WorkspaceIndexState.Loaded? = null

    /**
     * Opens the repositories & workspaces dialog. When no workspace root is configured yet, the folder picker is
     * shown straight away; otherwise the index is rebuilt if it was never scanned or is older than
     * [WORKSPACE_INDEX_REFRESH_INTERVAL_MS].
     */
    fun showRepositoryIndex() {
        _workspaceIndexState.value = lastLoadedWorkspaceIndex ?: WorkspaceIndexState.Loaded(emptyList())

        if (workspaceRoots.value.isEmpty()) {
            addWorkspaceRootFromPicker()
        } else if (isWorkspaceIndexStale()) {
            refreshWorkspaceIndex()
        }
    }

    /** Asks the user for a folder and adds it as a workspace root (no-op if it is already present). */
    fun addWorkspaceRootFromPicker() {
        val path = openDirectoryPicker() ?: return
        addWorkspaceRoot(path)
    }

    /**
     * Persists a new workspace root and rebuilds the index. The path is canonicalized and duplicates are ignored, so
     * adding the same folder twice (or through different junctions/symlinks) keeps a single root.
     */
    fun addWorkspaceRoot(path: String, name: String? = null) {
        viewModelScope.launch {
            val canonicalPath = canonicalWorkspacePath(path)
            val existingRoots = appSettingsRepository.workspaceRoots.first()

            if (WorkspaceIndexing.containsRootPath(existingRoots, canonicalPath, ignoreCase = currentOs.isWindows())) {
                return@launch
            }

            val displayName = name?.trim().orEmpty().ifEmpty {
                File(canonicalPath).name.ifBlank { canonicalPath }
            }

            val root = WorkspaceRoot(
                id = UUID.randomUUID().toString(),
                name = displayName,
                path = canonicalPath,
            )

            appSettingsRepository.setWorkspaceRoots(existingRoots + root)
            refreshWorkspaceIndex()
        }
    }

    /** Removes a workspace root from the settings and from the current results without rescanning the other roots. */
    fun removeWorkspaceRoot(id: String) {
        viewModelScope.launch {
            val existingRoots = appSettingsRepository.workspaceRoots.first()
            val remainingRoots = existingRoots.filterNot { it.id == id }

            if (remainingRoots.size == existingRoots.size) return@launch

            appSettingsRepository.setWorkspaceRoots(remainingRoots)

            val wasScanning = workspaceIndexJob?.isActive == true
            cancelWorkspaceIndexJob()

            if (wasScanning) {
                // The cancelled scan still included the removed root, so rebuild the index from the remaining ones.
                refreshWorkspaceIndex()
            } else {
                _workspaceIndexState.update { state ->
                    if (state is WorkspaceIndexState.Loaded) {
                        state.copy(results = state.results.filterNot { it.root.id == id })
                    } else {
                        state
                    }
                }
                lastLoadedWorkspaceIndex = _workspaceIndexState.value as? WorkspaceIndexState.Loaded
            }
        }
    }

    /**
     * Scans every workspace root in parallel. Roots are independent: a failure under one of them is reported in its
     * group without discarding the repositories found under the others. Any previous scan is cancelled first, so
     * repeated calls never stack up.
     */
    fun refreshWorkspaceIndex() {
        val generation = workspaceIndexGeneration.incrementAndGet()
        workspaceIndexJob?.cancel()

        workspaceIndexJob = viewModelScope.launch {
            val roots = appSettingsRepository.workspaceRoots.first()
            val startedAtNanos = System.nanoTime()

            if (roots.isEmpty()) {
                if (workspaceIndexGeneration.get() != generation) return@launch

                val loaded = WorkspaceIndexState.Loaded(emptyList(), elapsedMillis = 0L)
                _workspaceIndexState.value = loaded
                lastLoadedWorkspaceIndex = loaded
                lastWorkspaceScanAtMillis = System.currentTimeMillis()
                return@launch
            }

            if (workspaceIndexGeneration.get() != generation) return@launch

            _workspaceIndexState.value = WorkspaceIndexState.Scanning

            try {
                val results = coroutineScope {
                    roots.map { root -> async { scanWorkspaceRoot(root) } }.awaitAll()
                }
                val elapsedMillis = (System.nanoTime() - startedAtNanos) / 1_000_000

                if (workspaceIndexGeneration.get() != generation) return@launch

                val loaded = WorkspaceIndexState.Loaded(
                    results = WorkspaceIndexing.sortResults(results),
                    elapsedMillis = elapsedMillis,
                )

                _workspaceIndexState.value = loaded
                lastLoadedWorkspaceIndex = loaded
                lastWorkspaceScanAtMillis = System.currentTimeMillis()
                printLog(
                    TAG,
                    "Workspace index scanned ${roots.size} root(s) and found " +
                        "${loaded.results.sumOf { it.entries.size }} repositories in ${elapsedMillis}ms",
                )
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                if (workspaceIndexGeneration.get() == generation) {
                    _workspaceIndexState.value =
                        WorkspaceIndexState.Failed(e.message ?: "Could not scan the workspace roots")
                }
            }
        }
    }

    private suspend fun scanWorkspaceRoot(root: WorkspaceRoot): WorkspaceScanResult {
        return when (val result = scanRepositoriesUseCase(File(root.path))) {
            is Either.Ok -> WorkspaceScanResult(
                root = root,
                entries = result.value.map { entry ->
                    entry.copy(rootId = root.id, rootPath = root.path)
                },
            )

            is Either.Err -> WorkspaceScanResult(
                root = root,
                entries = emptyList(),
                errorMessage = (result.error as? GenericError)?.message ?: "Could not scan ${root.path}",
            )
        }
    }

    private fun isWorkspaceIndexStale(): Boolean =
        System.currentTimeMillis() - lastWorkspaceScanAtMillis > WORKSPACE_INDEX_REFRESH_INTERVAL_MS

    private fun canonicalWorkspacePath(path: String): String {
        return runCatching { File(path).canonicalPath }.getOrElse {
            File(path).absoluteFile.normalize().path
        }
    }

    private fun cancelWorkspaceIndexJob() {
        workspaceIndexGeneration.incrementAndGet()
        workspaceIndexJob?.cancel()
        workspaceIndexJob = null
    }

    fun dismissRepositoryIndex() {
        cancelWorkspaceIndexJob()
        _workspaceIndexState.value = WorkspaceIndexState.Idle
    }

    /**
     * Opens a repository found by [refreshWorkspaceIndex] in a new tab and closes the results dialog.
     */
    fun openIndexedRepository(entry: RepositoryIndexEntry) {
        dismissRepositoryIndex()
        viewModelScope.launch {
            appViewModel.addNewTabFromPath(entry.path, selectTab = true)
        }
    }

    fun initLocalRepository(dir: String) = viewModelScope.launch {
        val repoDir = File(dir)
        initLocalRepositoryGitAction(repoDir)
        openRepository(dir)
    }

    val update: StateFlow<Update?> = updatesRepository.hasUpdatesFlow.stateIn(null)

    fun cancelOngoingTask() {
        useCaseExecutor.cancelActiveTasks()
    }

    /**
     * Whether this tab is currently running a Git task (a manual fetch included). The automatic
     * background fetch uses this to avoid competing with user-initiated work.
     */
    val isTaskRunning: Boolean
        get() = repositoryStateRepository.currentTask.value != null

    /**
     * Fetches all remotes/tags for this tab. Only meant to be called by the automatic background
     * fetch scheduler after checking [isTaskRunning].
     */
    fun autoFetch() {
        fetchAllBranchUseCase(isForegroundTask = false, notifySuccess = false)
    }

    fun openUrlInBrowser(url: String) {
        openUrlInBrowserUseCase(url)
    }

    fun removeRepositoryFromRecent(repository: String) = viewModelScope.launch {
        appStateManager.removeRepositoryFromRecent(repository)
    }

    fun loadTab() {
        if (!alreadyLoaded) {
            alreadyLoaded = true
            if (initialPath != null) {
                openRepository(initialPath)
            } else {
                setRepositorySelectionStateToNoneUseCase()
            }
        }
    }
}
