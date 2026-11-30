package com.jetpackduba.gitnuro.domain

import com.jetpackduba.gitnuro.domain.repositories.AppSettingsRepository
import com.jetpackduba.gitnuro.domain.repositories.SessionState
import io.mockk.*
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.BeforeEach
import org.junit.jupiter.api.Test

class AppStateManagerTest {
    private lateinit var appSettingsRepository: AppSettingsRepository
    private lateinit var sessionState: MutableStateFlow<SessionState>
    private lateinit var appStateManager: AppStateManager

    @BeforeEach
    fun setUp() {
        sessionState = MutableStateFlow(SessionState())
        appSettingsRepository = mockk(relaxed = true)
        every { appSettingsRepository.sessionState } returns sessionState
        coEvery { appSettingsRepository.setLatestOpenedRepositoriesPath(any()) } returns Unit
        appStateManager = AppStateManager(appSettingsRepository)
    }

    @Test
    fun `corrupted persisted repositories result in an empty list`() {
        sessionState.value = SessionState(latestOpenedRepositoriesPath = "[not valid json")

        appStateManager.loadRepositoriesTabs()

        assertTrue(appStateManager.latestOpenedRepositoriesPaths.value.isEmpty())
    }

    @Test
    fun `loading repositories drops blank and duplicated paths and keeps the order`() {
        val savedPaths = listOf("", "repo1", "repo1", "repo2", " ")

        sessionState.value = SessionState(
            latestOpenedRepositoriesPath = Json.encodeToString(savedPaths),
        )

        appStateManager.loadRepositoriesTabs()

        assertEquals(
            listOf("repo1", "repo2"),
            appStateManager.latestOpenedRepositoriesPaths.value,
        )
    }

    @Test
    fun `loading repositories limits the list to the maximum number of recent repositories`() {
        val savedPaths = (1..25).map { "repo$it" }

        sessionState.value = SessionState(
            latestOpenedRepositoriesPath = Json.encodeToString(savedPaths),
        )

        appStateManager.loadRepositoriesTabs()

        assertEquals(20, appStateManager.latestOpenedRepositoriesPaths.value.size)
        assertEquals(savedPaths.take(20), appStateManager.latestOpenedRepositoriesPaths.value)
    }

    @Test
    fun `opening a repository moves it to the front and limits the list`() = runBlocking {
        (1..25).forEach { index ->
            appStateManager.repositoryTabChanged("repo$index")
        }

        // Opening an already known repository must not duplicate it.
        appStateManager.repositoryTabChanged("repo10")

        val paths = appStateManager.latestOpenedRepositoriesPaths.value

        assertEquals(20, paths.size)
        assertEquals("repo10", paths.first())
        assertEquals(paths.size, paths.distinct().size)
    }

    @Test
    fun `removing a repository persists the remaining list`() = runBlocking {
        appStateManager.repositoryTabChanged("repo1")
        appStateManager.repositoryTabChanged("repo2")

        appStateManager.removeRepositoryFromRecent("repo1")

        assertEquals(
            listOf("repo2"),
            appStateManager.latestOpenedRepositoriesPaths.value,
        )
    }
}
