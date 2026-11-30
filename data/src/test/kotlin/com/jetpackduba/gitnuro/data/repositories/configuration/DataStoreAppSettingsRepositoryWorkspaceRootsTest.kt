package com.jetpackduba.gitnuro.data.repositories.configuration

import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.PreferenceDataStoreFactory
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.intPreferencesKey
import androidx.datastore.preferences.core.stringPreferencesKey
import com.jetpackduba.gitnuro.data.UserSettingsDataStore
import com.jetpackduba.gitnuro.data.repositories.configuration.mappers.AvatarProviderMapper
import com.jetpackduba.gitnuro.data.repositories.configuration.mappers.LinesHeightMapper
import com.jetpackduba.gitnuro.data.repositories.configuration.mappers.TextDiffViewTypeMapper
import com.jetpackduba.gitnuro.data.repositories.configuration.mappers.ThemeMapper
import com.jetpackduba.gitnuro.domain.models.WorkspaceRoot
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import org.junit.jupiter.api.AfterEach
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.BeforeEach
import org.junit.jupiter.api.Test
import java.nio.file.Files
import java.nio.file.Path

class DataStoreAppSettingsRepositoryWorkspaceRootsTest {

    private lateinit var tempDir: Path
    private lateinit var scope: CoroutineScope
    private lateinit var dataStore: DataStore<Preferences>
    private lateinit var repository: DataStoreAppSettingsRepository

    private val schemaVersionKey = intPreferencesKey("settings_schema_version")
    private val workspaceRootsKey = stringPreferencesKey("workspace_roots")

    @BeforeEach
    fun setUp() {
        tempDir = Files.createTempDirectory("gitnuro-settings-test")
        scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
        dataStore = PreferenceDataStoreFactory.create(
            scope = scope,
            produceFile = { tempDir.resolve("settings.preferences_pb").toFile() },
        )
        repository = DataStoreAppSettingsRepository(
            userSettingsDataStore = UserSettingsDataStore(dataStore),
            themeMapper = ThemeMapper(),
            linesHeightMapper = LinesHeightMapper(),
            avatarProviderMapper = AvatarProviderMapper(),
            textDiffViewTypeMapper = TextDiffViewTypeMapper(),
        )
    }

    @AfterEach
    fun tearDown() {
        scope.cancel()
        tempDir.toFile().deleteRecursively()
    }

    @Test
    fun `workspace roots round trip through DataStore`() {
        val roots = listOf(
            WorkspaceRoot(id = "one", name = "Work", path = "C:\\work"),
            WorkspaceRoot(id = "two", name = "Personal", path = "/home/user/personal"),
        )

        runBlocking {
            repository.setWorkspaceRoots(roots)

            assertEquals(roots, repository.workspaceRoots.first())
        }
    }

    @Test
    fun `corrupted workspace roots are exposed as an empty list`() {
        runBlocking {
            dataStore.edit { preferences ->
                preferences[workspaceRootsKey] = "{ definitely not json"
            }

            assertEquals(emptyList<WorkspaceRoot>(), repository.workspaceRoots.first())
        }
    }

    @Test
    fun `version 1 data migrates to version 2 and keeps existing settings and roots`() {
        val existingRoot = WorkspaceRoot(id = "kept", name = "Kept", path = "/kept")

        runBlocking {
            dataStore.edit { preferences ->
                preferences[schemaVersionKey] = 1
                preferences[stringPreferencesKey("latest_tabs_opened")] = "persisted-tabs"
                preferences[workspaceRootsKey] = """[{"id":"kept","name":"Kept","path":"/kept"}]"""
            }

            repository.initializeSession()

            assertEquals("persisted-tabs", repository.sessionState.value.latestTabsOpened)
            assertEquals(2, dataStore.data.first()[schemaVersionKey])
            assertEquals(listOf(existingRoot), repository.workspaceRoots.first())
        }
    }
}
