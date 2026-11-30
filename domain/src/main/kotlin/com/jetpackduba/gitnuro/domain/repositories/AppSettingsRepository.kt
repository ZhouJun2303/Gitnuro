package com.jetpackduba.gitnuro.domain.repositories

import com.jetpackduba.gitnuro.domain.models.AppConfig
import com.jetpackduba.gitnuro.domain.models.AvatarProviderType
import com.jetpackduba.gitnuro.domain.models.DiffTextViewType
import com.jetpackduba.gitnuro.domain.models.ProxyType
import com.jetpackduba.gitnuro.domain.models.WorkspaceRoot
import com.jetpackduba.gitnuro.domain.models.ui.AppWindowPlacement
import com.jetpackduba.gitnuro.domain.models.ui.LinesHeightType
import com.jetpackduba.gitnuro.domain.models.ui.Theme
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.StateFlow

/**
 * Session-related settings persisted between app launches.
 *
 * JSON fields keep the exact same representation (a JSON array of strings) that was previously stored in
 * `java.util.prefs` so that existing user data can be migrated without changing its meaning.
 */
data class SessionState(
    val latestTabsOpened: String = "",
    val latestRepositoryTabSelected: Int = -1,
    val latestOpenedRepositoriesPath: String = "",
    val firstPaneWidth: Float = DEFAULT_FIRST_PANE_WIDTH,
    val thirdPaneWidth: Float = DEFAULT_THIRD_PANE_WIDTH,
    val windowPlacement: AppWindowPlacement = AppWindowPlacement.MAXIMIZED,
) {
    companion object {
        const val DEFAULT_FIRST_PANE_WIDTH = 220f
        const val DEFAULT_THIRD_PANE_WIDTH = 330f
    }
}

interface AppSettingsRepository {
    // UI
    val scaleUi: Flow<Float?>
    val theme: Flow<Theme?>
    val customTheme: Flow<String?>
    val linesHeightType: Flow<LinesHeightType?>
    val dateFormatUseDefault: Flow<Boolean?>
    val dateFormatCustomFormat: Flow<String?>
    val dateFormatIs24h: Flow<Boolean?>
    val dateFormatUseRelative: Flow<Boolean?>
    val avatarProvider: Flow<AvatarProviderType?>
    val swapStatusPanes: Flow<Boolean?>
    val showChangesAsTree: Flow<Boolean?>
    val diffDisplayFullFile: Flow<Boolean?>
    val diffTextViewType: Flow<DiffTextViewType?>

    // Git
    val pullWithRebase: Flow<Boolean?>
    val pushWithLease: Flow<Boolean?>
    val fastForwardMerge: Flow<Boolean?>
    val autoStashOnMerge: Flow<Boolean?>
    val autoFetch: Flow<Boolean?>
    val cloneDefaultDirectory: Flow<String?>

    // Network
    val useProxy: Flow<Boolean?>
    val proxyUseAuth: Flow<Boolean?>
    val proxyType: Flow<ProxyType?>
    val proxyHostName: Flow<String?>
    val proxyPortNumber: Flow<Int?>
    val proxyHostUser: Flow<String?>
    val proxyHostPassword: Flow<String?>
    val verifySsl: Flow<Boolean?>
    val cacheCredentialsInMemory: Flow<Boolean?>

    // Tools
    val terminalPath: Flow<String?>

    // Workspaces
    /** Named folders scanned for Git repositories, in the order the user added them. Empty when never configured. */
    val workspaceRoots: Flow<List<WorkspaceRoot>>

    suspend fun setWorkspaceRoots(roots: List<WorkspaceRoot>)

    suspend fun setConfiguration(appConfig: AppConfig)

    /**
     * In-memory snapshot of the persisted session settings. It is populated by [initializeSession] and kept up to date
     * by the setters below, so call sites that run during composition or outside a coroutine can read it synchronously.
     */
    val sessionState: StateFlow<SessionState>

    /**
     * Loads the session settings from persistent storage exactly once, migrating legacy preferences if needed.
     * Must be called (and awaited) before [sessionState] is read for the first time.
     */
    suspend fun initializeSession()

    suspend fun setLatestTabsOpened(value: String)
    suspend fun setLatestRepositoryTabSelected(value: Int)
    suspend fun setLatestOpenedRepositoriesPath(value: String)
    suspend fun setFirstPaneWidth(value: Float)
    suspend fun setThirdPaneWidth(value: Float)
    suspend fun setWindowPlacement(value: AppWindowPlacement)
}