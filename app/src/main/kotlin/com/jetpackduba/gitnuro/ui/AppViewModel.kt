package com.jetpackduba.gitnuro.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.jetpackduba.gitnuro.di.TabComponent
import com.jetpackduba.gitnuro.domain.models.RepositorySelectionState
import com.jetpackduba.gitnuro.domain.repositories.AppSettingsRepository
import com.jetpackduba.gitnuro.ui.components.TabInformation
import com.jetpackduba.gitnuro.viewmodels.RepositoryTabViewModel
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.firstOrNull
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.serialization.json.Json
import javax.inject.Inject
import javax.inject.Singleton

/**
 * Automatic background fetch timings. They match Fork's AutomaticBackgroundFetchManager: the first
 * fetch runs one minute after launch and the following ones every ten minutes.
 */
private const val AUTO_FETCH_INITIAL_DELAY_MILLIS = 60_000L
private const val AUTO_FETCH_ACTIVE_DEFER_MILLIS = 60_000L
private const val AUTO_FETCH_PERIOD_MILLIS = 10 * 60_000L

@Singleton
class AppViewModel @Inject constructor(
    private val appSettingsRepository: AppSettingsRepository,
    private val tabComponentFactory: TabComponent.Factory,
) : ViewModel() {
    val tabs: StateFlow<List<TabInformation<RepositoryTabViewModel>>>
        field = MutableStateFlow<List<TabInformation<RepositoryTabViewModel>>>(emptyList())

    val currentTab: StateFlow<TabInformation<RepositoryTabViewModel>?>
        field = MutableStateFlow<TabInformation<RepositoryTabViewModel>?>(null)

    /**
     * Focus state of the main window, reported by the Compose window in [com.jetpackduba.gitnuro.App].
     * When the window is focused a due round is deferred by a minute so it does not disturb the user.
     */
    @Volatile
    private var windowFocused = false

    private var automaticFetchJob: Job? = null

    fun setWindowFocused(focused: Boolean) {
        windowFocused = focused
    }

    /**
     * Observes the auto-fetch setting and keeps a single fetch loop alive while it is enabled.
     *
     * `collectLatest` cancels the running loop as soon as the setting changes, so turning the feature
     * off never leaves a loop behind. Cancelling `viewModelScope` (app shutdown) tears down both the
     * observer and the loop.
     */
    fun startAutomaticFetch() {
        if (automaticFetchJob != null) return

        automaticFetchJob = viewModelScope.launch {
            val fetchScope = this

            appSettingsRepository.autoFetch.collectLatest { enabled ->
                if (enabled == true) {
                    fetchScope.runAutomaticFetchLoop()
                }
            }
        }
    }

    private suspend fun CoroutineScope.runAutomaticFetchLoop() {
        delay(AUTO_FETCH_INITIAL_DELAY_MILLIS)

        while (isActive) {
            if (windowFocused) {
                delay(AUTO_FETCH_ACTIVE_DEFER_MILLIS)
            }

            fetchAllOpenRepositories()
            delay(AUTO_FETCH_PERIOD_MILLIS)
        }
    }

    private fun fetchAllOpenRepositories() {
        val fetchedPaths = mutableSetOf<String>()

        tabs.value.forEach { tab ->
            val repositoryPath = tab.data.repositoryPath.value ?: return@forEach

            // The same repository can be open in several tabs; fetch it only once per round.
            if (!fetchedPaths.add(repositoryPath)) return@forEach

            // Skip tabs that are still opening: there is no usable repository yet.
            if (tab.data.repositorySelectionState.value !is RepositorySelectionState.Open) return@forEach

            // Never compete with user-initiated work, including a manual fetch.
            if (tab.data.isTaskRunning) return@forEach

            tab.data.autoFetch()
        }
    }

    fun loadPersistedTabs() {
        val sessionState = appSettingsRepository.sessionState.value
        val repositoriesSaved = sessionState.latestTabsOpened

        val repositoriesList = if (repositoriesSaved.isNotEmpty()) {
            try {
                Json.decodeFromString<List<String>>(repositoriesSaved)
                    .filter { it.isNotBlank() }
                    .distinct()
                    .map { path ->
                        newAppTab2(
                            path = path,
                        )
                    }
            } catch (e: Exception) {
                // A corrupted value must not prevent the app from starting; fall back to a single empty tab.
                listOf()
            }
        } else {
            listOf()
        }

        tabs.value = repositoriesList.ifEmpty { listOf(newAppTab2()) }

        val latestSelectedTabIndex = sessionState.latestRepositoryTabSelected

        currentTab.value = when (latestSelectedTabIndex < 0) {
            true -> tabs.value.first()
            false -> tabs.value.getOrNull(latestSelectedTabIndex) ?: tabs.value.first()
        }
    }

    suspend fun addNewTabFromPath(path: String, selectTab: Boolean, tabToBeReplacedPath: String? = null) {
        val tabToBeReplaced = tabs
            .value
            .firstOrNull {
                it.data.repositoryPath.firstOrNull() == tabToBeReplacedPath
            }

        val newTab = newAppTab2(
            path = path,
        )

        tabs.update {
            val newTabsList = it.toMutableList()

            if (tabToBeReplaced != null) {
                val index = newTabsList.indexOf(tabToBeReplaced)
                newTabsList[index] = newTab
            } else {
                newTabsList.add(newTab)
            }

            newTabsList
        }

        if (selectTab) {
            currentTab.value = newTab
        }
    }

    fun selectTab(tab: TabInformation<RepositoryTabViewModel>) {
        currentTab.value = tab

        persistTabSelected(tab)
    }

    private fun persistTabSelected(tab: TabInformation<RepositoryTabViewModel>) {
        val selectedIndex = tabs.value.indexOf(tab)

        viewModelScope.launch {
            appSettingsRepository.setLatestRepositoryTabSelected(selectedIndex)
        }
    }

    fun closeTab(tab: TabInformation<RepositoryTabViewModel>) = viewModelScope.launch {
        val tabsList = tabs.value.toMutableList()
        var newCurrentTab: TabInformation<RepositoryTabViewModel>? = null
        tab.data.dispose()

        if (currentTab.value == tab) {
            val index = tabsList.indexOf(tab)

            if (tabsList.count() == 1) {
                newCurrentTab = newAppTab2()
            } else if (index > 0) {
                newCurrentTab = tabsList[index - 1]
            } else if (index == 0) {
                newCurrentTab = tabsList[1]
            }
        }

        tabsList.remove(tab)

        if (newCurrentTab != null) {
            if (!tabsList.contains(newCurrentTab)) {
                tabsList.add(newCurrentTab)
            }

            tabs.value = tabsList
            currentTab.value = newCurrentTab
        } else {
            tabs.value = tabsList
        }

        updatePersistedTabs()
    }

    suspend fun updatePersistedTabs() {
        val tabs = tabs
            .value
            .filter { it.data.repositorySelectionState.value is RepositorySelectionState.Open }

        val tabsPaths = tabs
            .map { it.data.repositoryPath.firstOrNull().orEmpty() }
            .filter { it.isNotBlank() }
            .distinct()

        val currentTabPath = currentTab.value?.data?.repositoryPath?.firstOrNull()

        appSettingsRepository.setLatestTabsOpened(Json.encodeToString(tabsPaths))
        appSettingsRepository.setLatestRepositoryTabSelected(
            if (currentTabPath != null) tabsPaths.indexOf(currentTabPath) else -1
        )
    }

    fun addNewEmptyTab() {
        val newTab = newAppTab2()

        tabs.update {
            it.toMutableList().apply {
                add(newTab)
            }
        }

        currentTab.value = newTab
    }

    private fun newAppTab2(path: String? = null): TabInformation<RepositoryTabViewModel> {
        val tabComponent: TabComponent = tabComponentFactory.create()
        val viewModel = tabComponent
            .repositoryTabViewModelFactory()
            .create(path)

        return TabInformation(viewModel)
    }

    fun onMoveTab(fromIndex: Int, toIndex: Int) = viewModelScope.launch {
        tabs.update {
            it.toMutableList().apply {
                add(toIndex, removeAt(fromIndex))
            }
        }

        updatePersistedTabs()
    }
}
