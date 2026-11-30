package com.jetpackduba.gitnuro.data.repositories.configuration

import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.*
import com.jetpackduba.gitnuro.common.OS
import com.jetpackduba.gitnuro.common.currentOs
import com.jetpackduba.gitnuro.common.systemSeparator
import com.jetpackduba.gitnuro.data.UserSettingsDataStore
import com.jetpackduba.gitnuro.data.repositories.configuration.mappers.AvatarProviderMapper
import com.jetpackduba.gitnuro.data.repositories.configuration.mappers.LinesHeightMapper
import com.jetpackduba.gitnuro.data.repositories.configuration.mappers.TextDiffViewTypeMapper
import com.jetpackduba.gitnuro.data.repositories.configuration.mappers.ThemeMapper
import com.jetpackduba.gitnuro.domain.models.AppConfig
import com.jetpackduba.gitnuro.domain.models.ProxyType
import com.jetpackduba.gitnuro.domain.models.WorkspaceIndexing
import com.jetpackduba.gitnuro.domain.models.WorkspaceRoot
import com.jetpackduba.gitnuro.domain.models.ui.AppWindowPlacement
import com.jetpackduba.gitnuro.domain.repositories.AppSettingsRepository
import com.jetpackduba.gitnuro.domain.repositories.SessionState
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import javax.inject.Inject
import java.util.prefs.Preferences as LegacyPreferences

private const val PREFERENCES_NAME = "GitnuroConfig"

// Legacy java.util.prefs keys. They are only read during the one-time migration to DataStore.
private const val PREF_LATEST_REPOSITORIES_TABS_OPENED = "latestRepositoriesTabsOpened"
private const val PREF_LATEST_REPOSITORY_TAB_SELECTED = "latestRepositoryTabSelected"
private const val PREF_LAST_OPENED_REPOSITORIES_PATH = "lastOpenedRepositoriesList"
private const val PREF_WINDOW_PLACEMENT = "windowsPlacement"
private const val PREF_FIRST_PANE_WIDTH = "firstPaneWidth"
private const val PREF_THIRD_PANE_WIDTH = "thirdPaneWidth"

/** Current version of the session settings stored in DataStore. Bump it and add a branch in [runMigrations]. */
private const val SETTINGS_SCHEMA_VERSION = 2
private const val SETTINGS_SCHEMA_VERSION_LEGACY = 0
private const val SETTINGS_SCHEMA_VERSION_SESSION_STATE = 1

private val scaleUiPreference get() = floatPreferencesKey("scale_ui")
private val themePreference get() = stringPreferencesKey("theme")
private val customThemePreference get() = stringPreferencesKey("custom_theme")
private val linesHeightPreference get() = stringPreferencesKey("lines_height")
private val swapStatusPanesPreference get() = booleanPreferencesKey("swap_status_panes")
private val diffDisplayFullFilePreference get() = booleanPreferencesKey("diff_display_full_file")
private val diffTextViewTypePreference get() = stringPreferencesKey("diff_text_view")
private val showChangesAsTreePreference get() = booleanPreferencesKey("show_changes_as_tree")

private val dateFormatUseDefaultPreference get() = booleanPreferencesKey("date_format_use_default")
private val dateFormatCustomFormatPreference get() = stringPreferencesKey("date_format_custom_format")
private val dateFormatIs24hPreference get() = booleanPreferencesKey("date_format_is_24h")
private val dateFormatUseRelativePreference get() = booleanPreferencesKey("date_format_use_relative")

private val avatarProviderPreference get() = stringPreferencesKey("avatar_provider")

private val fastForwardMergePreference get() = booleanPreferencesKey("fast_forward_merge")
private val autoStashOnMergePreference get() = booleanPreferencesKey("auto_stash_on_merge")
private val autoFetchPreference get() = booleanPreferencesKey("auto_fetch")
private val pullWithRebasePreference get() = booleanPreferencesKey("pull_with_rebase")
private val pushWithLeasePreference get() = booleanPreferencesKey("push_with_lease")
private val cloneDefaultDirectoryPreference get() = stringPreferencesKey("clone_default_directory")

private val useProxyPreference get() = booleanPreferencesKey("use_proxy")
private val proxyUseAuthPreference get() = booleanPreferencesKey("proxy_use_auth")
private val proxyProxyTypePreference get() = intPreferencesKey("proxy_type")
private val proxyHostNamePreference get() = stringPreferencesKey("proxy_host_name")
private val proxyPortNumberPreference get() = intPreferencesKey("proxy_port_number")
private val proxyHostUserPreference get() = stringPreferencesKey("proxy_host_user")
private val proxyHostPasswordPreference get() = stringPreferencesKey("proxy_host_password")
private val cacheCredentialsPreference get() = booleanPreferencesKey("cache_credentials_in_memory")
private val terminalPathPreference get() = stringPreferencesKey("terminal_path")

private val verifySslPreference get() = booleanPreferencesKey("verify_ssl")

// Session settings. The values keep the same representation the legacy java.util.prefs entries had.
private val latestTabsOpenedPreference get() = stringPreferencesKey("latest_tabs_opened")
private val latestRepositoryTabSelectedPreference get() = intPreferencesKey("latest_repository_tab_selected")
private val latestOpenedRepositoriesPathPreference get() = stringPreferencesKey("latest_opened_repositories_path")
private val firstPaneWidthPreference get() = floatPreferencesKey("first_pane_width")
private val thirdPaneWidthPreference get() = floatPreferencesKey("third_pane_width")
private val windowPlacementPreference get() = intPreferencesKey("window_placement")
private val settingsSchemaVersionPreference get() = intPreferencesKey("settings_schema_version")

// Workspaces. Stored as a JSON array so that roots keep their order and identity between launches.
private val workspaceRootsPreference get() = stringPreferencesKey("workspace_roots")

operator fun <T> Flow<Preferences>.get(key: Preferences.Key<T>): Flow<T?> {
    return this.map { it[key] }
}

suspend fun <T> DataStore<Preferences>.setValue(key: Preferences.Key<T>, value: T?) {
    this.updateData {
        it.toMutablePreferences().also { preferences ->
            if (value == null) {
                preferences.remove(key)
            } else {
                preferences[key] = value
            }
        }
    }
}

class DataStoreAppSettingsRepository @Inject constructor(
    private val userSettingsDataStore: UserSettingsDataStore,
    private val themeMapper: ThemeMapper,
    private val linesHeightMapper: LinesHeightMapper,
    private val avatarProviderMapper: AvatarProviderMapper,
    private val textDiffViewTypeMapper: TextDiffViewTypeMapper,
) : AppSettingsRepository {
    private val preferences = userSettingsDataStore.preferences

    // UI
    override val scaleUi = preferences.data[scaleUiPreference]

    override val theme = preferences.data[themePreference].map { themeMapper.toDomain(it) }
    override val customTheme = preferences.data[customThemePreference]

    override val linesHeightType =
        preferences.data[linesHeightPreference].map { linesHeightMapper.toDomain(it) }

    override val dateFormatUseDefault get() = preferences.data[dateFormatUseDefaultPreference]
    override val dateFormatCustomFormat get() = preferences.data[dateFormatCustomFormatPreference]
    override val dateFormatIs24h get() = preferences.data[dateFormatIs24hPreference]
    override val dateFormatUseRelative get() = preferences.data[dateFormatUseRelativePreference]

    override val avatarProvider get() = preferences.data[avatarProviderPreference].map { avatarProviderMapper.toDomain(it) }
    override val swapStatusPanes get() = preferences.data[swapStatusPanesPreference]
    override val showChangesAsTree get() = preferences.data[showChangesAsTreePreference]
    override val diffDisplayFullFile get() = preferences.data[diffDisplayFullFilePreference]
    override val diffTextViewType get() = preferences.data[diffTextViewTypePreference].map { textDiffViewTypeMapper.toDomain(it) }

    // Git
    override val pullWithRebase get() = preferences.data[pullWithRebasePreference]
    override val pushWithLease get() = preferences.data[pushWithLeasePreference]
    override val fastForwardMerge get() = preferences.data[fastForwardMergePreference]
    override val autoStashOnMerge get() = preferences.data[autoStashOnMergePreference]
    override val autoFetch get() = preferences.data[autoFetchPreference]
    override val cloneDefaultDirectory get() = preferences.data[cloneDefaultDirectoryPreference]


    // Network
    override val useProxy get() = preferences.data[useProxyPreference]
    override val proxyUseAuth get() = preferences.data[proxyUseAuthPreference]
    override val proxyType get() = preferences.data[proxyProxyTypePreference].map { ProxyType.fromValue(it) }
    override val proxyHostName get() = preferences.data[proxyHostNamePreference]
    override val proxyPortNumber get() = preferences.data[proxyPortNumberPreference]
    override val proxyHostUser get() = preferences.data[proxyHostUserPreference]
    override val proxyHostPassword get() = preferences.data[proxyHostPasswordPreference]

    override val verifySsl get() = preferences.data[verifySslPreference]
    override val cacheCredentialsInMemory get() = preferences.data[cacheCredentialsPreference]

    // Tools
    override val terminalPath get() = preferences.data[terminalPathPreference]

    // Workspaces
    override val workspaceRoots: Flow<List<WorkspaceRoot>> =
        preferences.data[workspaceRootsPreference].map { WorkspaceIndexing.decodeRoots(it) }

    override suspend fun setWorkspaceRoots(roots: List<WorkspaceRoot>) {
        preferences.setValue(workspaceRootsPreference, WorkspaceIndexing.encodeRoots(roots))
    }

    override suspend fun setConfiguration(appConfig: AppConfig) {
        preferences.apply {
            when (appConfig) {
                is AppConfig.AutoStashOnMerge -> setValue(autoStashOnMergePreference, appConfig.value)
                is AppConfig.AutoFetch -> setValue(autoFetchPreference, appConfig.value)
                is AppConfig.CloneDefaultDirectory -> setValue(cloneDefaultDirectoryPreference, appConfig.value)
                is AppConfig.DateFormatCustomFormat -> setValue(dateFormatCustomFormatPreference, appConfig.value)
                is AppConfig.DateFormatIs24h -> setValue(dateFormatIs24hPreference, appConfig.value)
                is AppConfig.DateFormatUseDefault -> setValue(dateFormatUseDefaultPreference, appConfig.value)
                is AppConfig.DateFormatUseRelative -> setValue(dateFormatUseRelativePreference, appConfig.value)
                is AppConfig.FastForwardMerge -> setValue(fastForwardMergePreference, appConfig.value)
                is AppConfig.LinesHeight -> setValue(linesHeightPreference, linesHeightMapper.toData(appConfig.value))
                is AppConfig.UseProxy -> setValue(useProxyPreference, appConfig.value)
                is AppConfig.ProxyHostName -> setValue(proxyHostNamePreference, appConfig.value)
                is AppConfig.ProxyHostPassword -> setValue(proxyHostPasswordPreference, appConfig.value)
                is AppConfig.ProxyHostUser -> setValue(proxyHostUserPreference, appConfig.value)
                is AppConfig.ProxyPortNumber -> setValue(proxyPortNumberPreference, appConfig.value)
                is AppConfig.ProxyProxyType -> setValue(proxyProxyTypePreference, appConfig.value.value)
                is AppConfig.ProxyUseAuth -> setValue(proxyUseAuthPreference, appConfig.value)
                is AppConfig.PullWithRebase -> setValue(pullWithRebasePreference, appConfig.value)
                is AppConfig.PushWithLease -> setValue(pushWithLeasePreference, appConfig.value)
                is AppConfig.ScaleUi -> setValue(scaleUiPreference, appConfig.value)
                is AppConfig.CacheCredentialsInMemory -> setValue(cacheCredentialsPreference, appConfig.value)
                is AppConfig.AvatarProvider -> setValue(
                    avatarProviderPreference,
                    avatarProviderMapper.toData(appConfig.value)
                )

                is AppConfig.Theme -> setValue(themePreference, themeMapper.toData(appConfig.value))
                is AppConfig.CustomTheme -> setValue(customThemePreference, appConfig.value)
                is AppConfig.SwapStatusPanes -> setValue(swapStatusPanesPreference, appConfig.value)
                is AppConfig.DiffDisplayFullFile -> setValue(diffDisplayFullFilePreference, appConfig.value)
                is AppConfig.DiffTextViewType -> setValue(diffTextViewTypePreference, textDiffViewTypeMapper.toData(appConfig.value))
                is AppConfig.ShowChangesAsTree -> setValue(showChangesAsTreePreference, appConfig.value)
                is AppConfig.TerminalPath -> setValue(terminalPathPreference, appConfig.value)
            }
        }
    }

    // Session settings. DataStore is the single source of truth; the legacy java.util.prefs node is only read once
    // during the migration performed by initializeSession().
    private val _sessionState = MutableStateFlow(SessionState())
    override val sessionState: StateFlow<SessionState> = _sessionState.asStateFlow()

    private val sessionInitializationMutex = Mutex()

    @Volatile
    private var sessionInitialized = false

    override suspend fun initializeSession() {
        if (sessionInitialized) return

        sessionInitializationMutex.withLock {
            if (sessionInitialized) return

            var preferencesSnapshot = preferences.data.first()

            val storedVersion = preferencesSnapshot[settingsSchemaVersionPreference] ?: SETTINGS_SCHEMA_VERSION_LEGACY
            if (storedVersion < SETTINGS_SCHEMA_VERSION) {
                preferencesSnapshot = runMigrations(preferencesSnapshot)
            }

            _sessionState.value = preferencesSnapshot.toSessionState()
            sessionInitialized = true
        }
    }

    /**
     * Applies every migration pending for the stored schema version. Each branch must be idempotent and must persist
     * the version it migrates to, so the loop can never run forever.
     */
    private suspend fun runMigrations(snapshot: Preferences): Preferences {
        var currentPreferences = snapshot
        var currentVersion = currentPreferences[settingsSchemaVersionPreference] ?: SETTINGS_SCHEMA_VERSION_LEGACY

        while (currentVersion < SETTINGS_SCHEMA_VERSION) {
            currentPreferences = when (currentVersion) {
                SETTINGS_SCHEMA_VERSION_LEGACY -> migrateFromLegacyPreferences()
                SETTINGS_SCHEMA_VERSION_SESSION_STATE -> migrateToWorkspaces()
                else -> return currentPreferences
            }

            val migratedVersion = currentPreferences[settingsSchemaVersionPreference] ?: SETTINGS_SCHEMA_VERSION_LEGACY
            if (migratedVersion <= currentVersion) {
                // The migration did not persist a new version; stop instead of looping forever.
                return currentPreferences
            }

            currentVersion = migratedVersion
        }

        return currentPreferences
    }

    /**
     * Version 0 -> 1: import the session values that used to live in java.util.prefs into DataStore.
     *
     * Values already present in DataStore always win, and the legacy preferences are not deleted, so a downgrade to
     * an older build does not lose data.
     */
    private suspend fun migrateFromLegacyPreferences(): Preferences {
        val legacy = readLegacySessionData()

        return preferences.updateData { data ->
            val updated = data.toMutablePreferences()

            if (updated[latestTabsOpenedPreference] == null) {
                updated[latestTabsOpenedPreference] = legacy.latestTabsOpened
            }
            if (updated[latestRepositoryTabSelectedPreference] == null) {
                updated[latestRepositoryTabSelectedPreference] = legacy.latestRepositoryTabSelected
            }
            if (updated[latestOpenedRepositoriesPathPreference] == null) {
                updated[latestOpenedRepositoriesPathPreference] = legacy.latestOpenedRepositoriesPath
            }
            if (updated[firstPaneWidthPreference] == null) {
                updated[firstPaneWidthPreference] = legacy.firstPaneWidth
            }
            if (updated[thirdPaneWidthPreference] == null) {
                updated[thirdPaneWidthPreference] = legacy.thirdPaneWidth
            }
            if (updated[windowPlacementPreference] == null) {
                updated[windowPlacementPreference] = legacy.windowPlacement.value
            }

            updated[settingsSchemaVersionPreference] = SETTINGS_SCHEMA_VERSION_SESSION_STATE
            updated
        }
    }

    /**
     * Version 1 -> 2: introduce the workspace roots key.
     *
     * The repository already treats an absent or malformed value as an empty list, so the only persisted change is
     * the default value. Existing data (including roots written by newer builds) is never overwritten.
     */
    private suspend fun migrateToWorkspaces(): Preferences {
        return preferences.updateData { data ->
            val updated = data.toMutablePreferences()

            if (updated[workspaceRootsPreference] == null) {
                updated[workspaceRootsPreference] = WorkspaceIndexing.encodeRoots(emptyList())
            }

            updated[settingsSchemaVersionPreference] = SETTINGS_SCHEMA_VERSION
            updated
        }
    }

    private fun readLegacySessionData(): LegacySessionData {
        val defaults = SessionState()

        return try {
            val userRoot = LegacyPreferences.userRoot()

            if (!userRoot.nodeExists(PREFERENCES_NAME)) {
                // Nothing to migrate. Do not create the legacy node on fresh installs.
                defaults.toLegacySessionData()
            } else {
                val legacy = userRoot.node(PREFERENCES_NAME)

                LegacySessionData(
                    latestTabsOpened = legacy.get(PREF_LATEST_REPOSITORIES_TABS_OPENED, defaults.latestTabsOpened),
                    latestRepositoryTabSelected = legacy.getInt(
                        PREF_LATEST_REPOSITORY_TAB_SELECTED,
                        defaults.latestRepositoryTabSelected,
                    ),
                    latestOpenedRepositoriesPath = legacy.get(
                        PREF_LAST_OPENED_REPOSITORIES_PATH,
                        defaults.latestOpenedRepositoriesPath,
                    ),
                    firstPaneWidth = legacy.getFloat(PREF_FIRST_PANE_WIDTH, defaults.firstPaneWidth),
                    thirdPaneWidth = legacy.getFloat(PREF_THIRD_PANE_WIDTH, defaults.thirdPaneWidth),
                    windowPlacement = AppWindowPlacement.fromValue(
                        legacy.getInt(PREF_WINDOW_PLACEMENT, defaults.windowPlacement.value)
                    ),
                )
            }
        } catch (e: Exception) {
            // A broken/unsupported preferences store must not prevent the app from starting.
            defaults.toLegacySessionData()
        }
    }

    private fun SessionState.toLegacySessionData() = LegacySessionData(
        latestTabsOpened = latestTabsOpened,
        latestRepositoryTabSelected = latestRepositoryTabSelected,
        latestOpenedRepositoriesPath = latestOpenedRepositoriesPath,
        firstPaneWidth = firstPaneWidth,
        thirdPaneWidth = thirdPaneWidth,
        windowPlacement = windowPlacement,
    )

    private fun Preferences.toSessionState(): SessionState = SessionState(
        latestTabsOpened = this[latestTabsOpenedPreference] ?: "",
        latestRepositoryTabSelected = this[latestRepositoryTabSelectedPreference] ?: -1,
        latestOpenedRepositoriesPath = this[latestOpenedRepositoriesPathPreference] ?: "",
        firstPaneWidth = this[firstPaneWidthPreference] ?: SessionState.DEFAULT_FIRST_PANE_WIDTH,
        thirdPaneWidth = this[thirdPaneWidthPreference] ?: SessionState.DEFAULT_THIRD_PANE_WIDTH,
        windowPlacement = AppWindowPlacement.fromValue(
            this[windowPlacementPreference] ?: AppWindowPlacement.MAXIMIZED.value
        ),
    )

    override suspend fun setLatestTabsOpened(value: String) {
        preferences.setValue(latestTabsOpenedPreference, value)
        _sessionState.update { it.copy(latestTabsOpened = value) }
    }

    override suspend fun setLatestRepositoryTabSelected(value: Int) {
        preferences.setValue(latestRepositoryTabSelectedPreference, value)
        _sessionState.update { it.copy(latestRepositoryTabSelected = value) }
    }

    override suspend fun setLatestOpenedRepositoriesPath(value: String) {
        preferences.setValue(latestOpenedRepositoriesPathPreference, value)
        _sessionState.update { it.copy(latestOpenedRepositoriesPath = value) }
    }

    override suspend fun setFirstPaneWidth(value: Float) {
        preferences.setValue(firstPaneWidthPreference, value)
        _sessionState.update { it.copy(firstPaneWidth = value) }
    }

    override suspend fun setThirdPaneWidth(value: Float) {
        preferences.setValue(thirdPaneWidthPreference, value)
        _sessionState.update { it.copy(thirdPaneWidth = value) }
    }

    override suspend fun setWindowPlacement(value: AppWindowPlacement) {
        preferences.setValue(windowPlacementPreference, value.value)
        _sessionState.update { it.copy(windowPlacement = value) }
    }

    private data class LegacySessionData(
        val latestTabsOpened: String,
        val latestRepositoryTabSelected: Int,
        val latestOpenedRepositoriesPath: String,
        val firstPaneWidth: Float,
        val thirdPaneWidth: Float,
        val windowPlacement: AppWindowPlacement,
    )
}

fun initPreferencesPath() {
    if (currentOs == OS.LINUX) {
        val xdgConfigHome: String? = System.getenv("XDG_CONFIG_HOME")

        val settingsPath = if (xdgConfigHome.isNullOrBlank()) {
            val home = System.getProperty("user.home").orEmpty()
            "$home/.config/gitnuro"
        } else {
            "$xdgConfigHome/gitnuro"
        }

        System.setProperty("java.util.prefs.userRoot", settingsPath)
    }
}

// TODO verify this after refactor. Are the paths for mac and windows correct?
fun getPreferencesPath(): String {
    val home = System.getProperty("user.home").orEmpty()

    return when (currentOs) {
        OS.LINUX -> {
            val xdgConfigHome: String? = System.getenv("XDG_CONFIG_HOME")

            val settingsPath = if (xdgConfigHome.isNullOrBlank()) {
                "$home/.config/gitnuro"
            } else {
                "$xdgConfigHome/gitnuro"
            }

            settingsPath
        }

        OS.MAC -> {
            "$home/Library/Application Support/gitnuro"
        }

        else -> {
            System.getProperty("java.util.prefs.userRoot") ?: "$home${systemSeparator}gitnuro"
        }
    } + systemSeparator + "user_prefs.preferences_pb"
}