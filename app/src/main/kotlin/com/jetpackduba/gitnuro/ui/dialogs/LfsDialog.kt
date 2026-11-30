package com.jetpackduba.gitnuro.ui.dialogs

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Popup
import androidx.compose.ui.window.PopupPositionProvider
import androidx.compose.ui.window.PopupProperties
import androidx.navigation3.runtime.NavKey
import com.jetpackduba.gitnuro.TabViewModel
import com.jetpackduba.gitnuro.app.generated.resources.Res
import com.jetpackduba.gitnuro.app.generated.resources.close
import com.jetpackduba.gitnuro.app.generated.resources.lfs
import com.jetpackduba.gitnuro.domain.errors.AppError
import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.errors.GenericError
import com.jetpackduba.gitnuro.domain.models.LfsLockInfo
import com.jetpackduba.gitnuro.domain.usecases.FetchLfsUseCase
import com.jetpackduba.gitnuro.domain.usecases.GetLfsLocksUseCase
import com.jetpackduba.gitnuro.domain.usecases.LockLfsFileUseCase
import com.jetpackduba.gitnuro.domain.usecases.PruneLfsUseCase
import com.jetpackduba.gitnuro.domain.usecases.UnlockLfsFileUseCase
import com.jetpackduba.gitnuro.extensions.handOnHover
import com.jetpackduba.gitnuro.theme.onBackgroundSecondary
import com.jetpackduba.gitnuro.ui.components.AdjustableOutlinedTextField
import com.jetpackduba.gitnuro.ui.components.PrimaryButton
import com.jetpackduba.gitnuro.ui.dialogs.base.MaterialDialog
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import org.jetbrains.compose.resources.painterResource
import javax.inject.Inject

/**
 * Key used to keep [LfsLifecycleViewModel] alive while the dialog is open. The dialog is not part of
 * the navigation back stack, so the view model is cleared as soon as it is dismissed.
 */
data object LfsDialogKey : NavKey

data class LfsUiState(
    val locks: List<LfsLockInfo> = emptyList(),
    val isLoading: Boolean = false,
    val error: String? = null,
)

/**
 * Thin tab-scoped view model for Git LFS lifecycle operations (fetch, prune and locks). Failures of
 * mutating operations are reported by the existing task notifications; the lock list is reloaded
 * once each operation finishes.
 */
class LfsLifecycleViewModel @Inject constructor(
    private val fetchLfsUseCase: FetchLfsUseCase,
    private val pruneLfsUseCase: PruneLfsUseCase,
    private val getLfsLocksUseCase: GetLfsLocksUseCase,
    private val lockLfsFileUseCase: LockLfsFileUseCase,
    private val unlockLfsFileUseCase: UnlockLfsFileUseCase,
) : TabViewModel() {
    private val _state = MutableStateFlow(LfsUiState())
    val state: StateFlow<LfsUiState> = _state.asStateFlow()

    fun refreshLocks() {
        viewModelScope.launch {
            _state.update { it.copy(isLoading = true, error = null) }

            when (val result = getLfsLocksUseCase()) {
                is Either.Ok -> {
                    val locks = result.value

                    _state.update {
                        it.copy(
                            locks = locks,
                            isLoading = false,
                            error = null,
                        )
                    }
                }

                is Either.Err -> {
                    val error = result.error.toUserMessage()

                    _state.update {
                        it.copy(
                            isLoading = false,
                            error = error,
                        )
                    }
                }
            }
        }
    }

    fun fetch() {
        _state.update { it.copy(error = null) }
        fetchLfsUseCase().invokeOnCompletion { refreshLocks() }
    }

    fun prune() {
        _state.update { it.copy(error = null) }
        pruneLfsUseCase().invokeOnCompletion { refreshLocks() }
    }

    fun lock(filePath: String) {
        val trimmedPath = filePath.trim()

        if (trimmedPath.isEmpty()) {
            _state.update { it.copy(error = "Enter the path of the file to lock.") }
            return
        }

        _state.update { it.copy(error = null) }

        lockLfsFileUseCase(trimmedPath).invokeOnCompletion { refreshLocks() }
    }

    fun unlock(lock: LfsLockInfo, force: Boolean) {
        _state.update { it.copy(error = null) }

        unlockLfsFileUseCase(lock.path, force).invokeOnCompletion { refreshLocks() }
    }
}

private fun AppError.toUserMessage(): String = when (this) {
    is GenericError -> message
    else -> "Could not load the Git LFS locks."
}

/**
 * Git LFS lifecycle dialog: fetch/prune local objects, list the server locks and lock/unlock files.
 * When Git LFS is not available, the view model surfaces the "not installed" message returned by
 * the actions.
 */
@Composable
fun LfsDialog(
    viewModel: LfsLifecycleViewModel,
    onDismiss: () -> Unit,
) {
    val state by viewModel.state.collectAsState()
    var lockPath by remember { mutableStateOf("") }
    var forceUnlock by remember { mutableStateOf(false) }

    LaunchedEffect(viewModel) {
        viewModel.refreshLocks()
    }

    Popup(
        popupPositionProvider = LfsCenteredPopupPositionProvider,
        onDismissRequest = onDismiss,
        properties = PopupProperties(focusable = true),
    ) {
        MaterialDialog(onCloseRequested = onDismiss) {
            Column(
                modifier = Modifier
                    .width(720.dp)
                    .height(540.dp),
            ) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Icon(
                        painterResource(Res.drawable.lfs),
                        contentDescription = null,
                        tint = MaterialTheme.colors.primaryVariant,
                        modifier = Modifier
                            .padding(end = 12.dp)
                            .size(28.dp),
                    )

                    Text(
                        "Git LFS",
                        style = MaterialTheme.typography.h2,
                        modifier = Modifier.weight(1f),
                    )

                    IconButton(
                        onClick = onDismiss,
                        modifier = Modifier
                            .size(24.dp)
                            .handOnHover(),
                    ) {
                        Icon(
                            painterResource(Res.drawable.close),
                            contentDescription = "Close",
                            tint = MaterialTheme.colors.onBackgroundSecondary,
                        )
                    }
                }

                Spacer(modifier = Modifier.height(12.dp))

                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    PrimaryButton(
                        text = "Refresh",
                        onClick = { viewModel.refreshLocks() },
                    )

                    PrimaryButton(
                        text = "Fetch",
                        onClick = { viewModel.fetch() },
                    )

                    PrimaryButton(
                        text = "Prune",
                        onClick = { viewModel.prune() },
                    )

                    Spacer(modifier = Modifier.weight(1f))

                    Text(
                        text = "${state.locks.size} lock(s)",
                        style = MaterialTheme.typography.body2,
                        color = MaterialTheme.colors.onBackgroundSecondary,
                    )
                }

                Spacer(modifier = Modifier.height(12.dp))

                Text(
                    "Lock a file",
                    style = MaterialTheme.typography.body1,
                    fontWeight = FontWeight.Medium,
                    modifier = Modifier.padding(bottom = 6.dp),
                )

                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    AdjustableOutlinedTextField(
                        value = lockPath,
                        hint = "Repository-relative path, e.g. assets/image.png",
                        onValueChange = { lockPath = it },
                        singleLine = true,
                        modifier = Modifier.weight(1f),
                    )

                    PrimaryButton(
                        text = "Lock",
                        enabled = lockPath.isNotBlank(),
                        onClick = {
                            viewModel.lock(lockPath)
                            lockPath = ""
                        },
                    )
                }

                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    modifier = Modifier.padding(top = 4.dp),
                ) {
                    Checkbox(
                        checked = forceUnlock,
                        onCheckedChange = { forceUnlock = it },
                    )

                    Text(
                        text = "Force unlock locks owned by other users",
                        style = MaterialTheme.typography.body2,
                    )
                }

                Spacer(modifier = Modifier.height(8.dp))

                Box(modifier = Modifier.weight(1f)) {
                    when {
                        state.isLoading && state.locks.isEmpty() -> Box(
                            modifier = Modifier.fillMaxSize(),
                            contentAlignment = Alignment.Center,
                        ) {
                            CircularProgressIndicator(color = MaterialTheme.colors.primaryVariant)
                        }

                        state.locks.isEmpty() && state.error == null -> Box(
                            modifier = Modifier.fillMaxSize(),
                            contentAlignment = Alignment.Center,
                        ) {
                            Text(
                                "No locks",
                                style = MaterialTheme.typography.body1,
                                color = MaterialTheme.colors.onBackgroundSecondary,
                            )
                        }

                        else -> LazyColumn(modifier = Modifier.fillMaxSize()) {
                            items(state.locks, key = { it.id.ifEmpty { it.path } }) { lock ->
                                LfsLockRow(
                                    lock = lock,
                                    onUnlock = { viewModel.unlock(lock, forceUnlock) },
                                )
                            }
                        }
                    }
                }

                state.error?.let { error ->
                    Text(
                        text = error,
                        style = MaterialTheme.typography.body2,
                        color = MaterialTheme.colors.error,
                        modifier = Modifier.padding(top = 8.dp),
                    )
                }
            }
        }
    }
}

@Composable
private fun LfsLockRow(
    lock: LfsLockInfo,
    onUnlock: () -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(vertical = 2.dp)
            .clip(RoundedCornerShape(4.dp))
            .padding(horizontal = 8.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = lock.path,
                style = MaterialTheme.typography.body2,
                fontWeight = FontWeight.Medium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )

            lock.ownerName?.let { ownerName ->
                Text(
                    text = "Owner: $ownerName",
                    style = MaterialTheme.typography.body2,
                    color = MaterialTheme.colors.onBackgroundSecondary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }

        PrimaryButton(
            text = "Unlock",
            backgroundColor = Color.Transparent,
            textColor = MaterialTheme.colors.primaryVariant,
            onClick = onUnlock,
        )
    }
}

/**
 * Centers the dialog content in the window regardless of the anchor position.
 */
private object LfsCenteredPopupPositionProvider : PopupPositionProvider {
    override fun calculatePosition(
        anchorBounds: IntRect,
        windowSize: IntSize,
        layoutDirection: LayoutDirection,
        popupContentSize: IntSize,
    ): IntOffset {
        return IntOffset(
            x = ((windowSize.width - popupContentSize.width) / 2).coerceAtLeast(0),
            y = ((windowSize.height - popupContentSize.height) / 2).coerceAtLeast(0),
        )
    }
}
