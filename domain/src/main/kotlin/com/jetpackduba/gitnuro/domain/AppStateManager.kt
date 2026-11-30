package com.jetpackduba.gitnuro.domain

import com.jetpackduba.gitnuro.domain.repositories.AppSettingsRepository
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import javax.inject.Inject
import javax.inject.Singleton

private const val MAX_RECENT_REPOSITORIES = 20

// TODO Split this class into individual use cases
@Singleton
class AppStateManager @Inject constructor(
    private val appSettingsRepository: AppSettingsRepository,
) {
    private val mutex = Mutex()

    private val _latestOpenedRepositoriesPaths = MutableStateFlow<List<String>>(emptyList())
    val latestOpenedRepositoriesPaths = _latestOpenedRepositoriesPaths.asStateFlow()

    val latestOpenedRepositoryPath: String
        get() = _latestOpenedRepositoriesPaths.value.firstOrNull() ?: ""

    suspend fun repositoryTabChanged(path: String) = withContext(Dispatchers.IO) {
        if (path.isBlank()) return@withContext

        mutex.lock()
        try {
            val repoPaths = _latestOpenedRepositoriesPaths.value
                .filterNot { it == path }
                .toMutableList()

            // Add the latest one to the beginning
            repoPaths.add(0, path)

            val limitedPaths = repoPaths
                .distinct()
                .take(MAX_RECENT_REPOSITORIES)

            appSettingsRepository.setLatestOpenedRepositoriesPath(Json.encodeToString(limitedPaths))
            _latestOpenedRepositoriesPaths.value = limitedPaths
        } finally {
            mutex.unlock()
        }
    }

    fun loadRepositoriesTabs() {
        val repositoriesPathsSaved = appSettingsRepository.sessionState.value.latestOpenedRepositoriesPath
        if (repositoriesPathsSaved.isEmpty()) return

        val repositories = try {
            Json.decodeFromString<List<String>>(repositoriesPathsSaved)
        } catch (e: Exception) {
            // A corrupted value must not prevent the app from starting; fall back to an empty list.
            emptyList()
        }

        val repoPaths = (repositories + _latestOpenedRepositoriesPaths.value)
            .filter { it.isNotBlank() }
            .distinct()
            .take(MAX_RECENT_REPOSITORIES)

        _latestOpenedRepositoriesPaths.value = repoPaths
    }

    suspend fun removeRepositoryFromRecent(path: String) {
        mutex.lock()
        try {
            val repoPaths = _latestOpenedRepositoriesPaths.value.filterNot { it == path }

            appSettingsRepository.setLatestOpenedRepositoriesPath(Json.encodeToString(repoPaths))
            _latestOpenedRepositoriesPaths.value = repoPaths
        } finally {
            mutex.unlock()
        }
    }
}
