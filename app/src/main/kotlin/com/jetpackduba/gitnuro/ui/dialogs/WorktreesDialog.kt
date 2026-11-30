package com.jetpackduba.gitnuro.ui.dialogs

import androidx.compose.foundation.background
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
import com.jetpackduba.gitnuro.app.generated.resources.branch
import com.jetpackduba.gitnuro.app.generated.resources.close
import com.jetpackduba.gitnuro.domain.errors.AppError
import com.jetpackduba.gitnuro.domain.errors.Either
import com.jetpackduba.gitnuro.domain.errors.GenericError
import com.jetpackduba.gitnuro.domain.models.WorktreeInfo
import com.jetpackduba.gitnuro.domain.usecases.AddWorktreeUseCase
import com.jetpackduba.gitnuro.domain.usecases.ListWorktreesUseCase
import com.jetpackduba.gitnuro.domain.usecases.PruneWorktreesUseCase
import com.jetpackduba.gitnuro.domain.usecases.RemoveWorktreeUseCase
import com.jetpackduba.gitnuro.extensions.backgroundIf
import com.jetpackduba.gitnuro.extensions.handMouseClickable
import com.jetpackduba.gitnuro.extensions.handOnHover
import com.jetpackduba.gitnuro.theme.backgroundSelected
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
import java.io.File
import javax.inject.Inject

/**
 * Key used to keep [WorktreesViewModel] alive while the dialog is open. The dialog is not part of
 * the navigation back stack, so the view model is cleared as soon as it is dismissed.
 */
data object WorktreesDialogKey : NavKey

data class WorktreesUiState(
    val worktrees: List<WorktreeInfo> = emptyList(),
    val isLoading: Boolean = false,
    val error: String? = null,
)

/**
 * Thin tab-scoped view model for the worktree manager. Mutating operations run through
 * [AddWorktreeUseCase] etc., so failures are reported by the existing task notifications; the
 * dialog reloads the list once the operation finishes.
 */
class WorktreesViewModel @Inject constructor(
    private val listWorktreesUseCase: ListWorktreesUseCase,
    private val addWorktreeUseCase: AddWorktreeUseCase,
    private val removeWorktreeUseCase: RemoveWorktreeUseCase,
    private val pruneWorktreesUseCase: PruneWorktreesUseCase,
) : TabViewModel() {
    private val _state = MutableStateFlow(WorktreesUiState())
    val state: StateFlow<WorktreesUiState> = _state.asStateFlow()

    fun refresh() {
        viewModelScope.launch {
            _state.update { it.copy(isLoading = true, error = null) }

            when (val result = listWorktreesUseCase()) {
                is Either.Ok -> {
                    val worktrees = result.value

                    _state.update {
                        it.copy(
                            worktrees = worktrees,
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

    fun add(newWorktreePath: String, branchName: String?) {
        val trimmedPath = newWorktreePath.trim()

        if (trimmedPath.isEmpty()) {
            _state.update { it.copy(error = "Enter a path for the new worktree.") }
            return
        }

        val target = File(trimmedPath)

        // Only pre-validate absolute paths here; relative paths are resolved by Git against the
        // worktree directory, which this view model does not know synchronously.
        if (target.isAbsolute && target.exists()) {
            if (!target.isDirectory) {
                _state.update { it.copy(error = "The selected path already exists and is not a directory.") }
                return
            }

            if (target.list()?.isNotEmpty() == true) {
                _state.update { it.copy(error = "The selected directory is not empty.") }
                return
            }
        }

        _state.update { it.copy(error = null) }

        addWorktreeUseCase(trimmedPath, branchName?.trim()?.takeIf { it.isNotEmpty() })
            .invokeOnCompletion { refresh() }
    }

    fun remove(worktree: WorktreeInfo, force: Boolean) {
        _state.update { it.copy(error = null) }

        removeWorktreeUseCase(worktree.path, force)
            .invokeOnCompletion { refresh() }
    }

    fun prune() {
        _state.update { it.copy(error = null) }

        pruneWorktreesUseCase()
            .invokeOnCompletion { refresh() }
    }
}

private fun AppError.toUserMessage(): String = when (this) {
    is GenericError -> message
    else -> "Could not load the worktrees."
}

/**
 * Lists the worktrees of the current repository. New worktrees are created from a picked directory
 * (optionally creating a new branch), and existing ones can be opened in a new tab or removed.
 */
@Composable
fun WorktreesDialog(
    viewModel: WorktreesViewModel,
    onPickDirectory: () -> String?,
    onOpenWorktree: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    val state by viewModel.state.collectAsState()
    var newPath by remember { mutableStateOf("") }
    var branchName by remember { mutableStateOf("") }
    var selectedPath by remember { mutableStateOf<String?>(null) }
    var worktreeToRemove by remember { mutableStateOf<WorktreeInfo?>(null) }
    var forceRemoval by remember { mutableStateOf(false) }

    LaunchedEffect(viewModel) {
        viewModel.refresh()
    }

    Popup(
        popupPositionProvider = CenteredPopupPositionProvider,
        onDismissRequest = onDismiss,
        properties = PopupProperties(focusable = true),
    ) {
        MaterialDialog(onCloseRequested = onDismiss) {
            Column(
                modifier = Modifier
                    .width(760.dp)
                    .height(560.dp),
            ) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Icon(
                        painterResource(Res.drawable.branch),
                        contentDescription = null,
                        tint = MaterialTheme.colors.primaryVariant,
                        modifier = Modifier
                            .padding(end = 12.dp)
                            .size(28.dp),
                    )

                    Text(
                        "Worktrees",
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
                        onClick = { viewModel.refresh() },
                    )

                    PrimaryButton(
                        text = "Prune",
                        onClick = {
                            worktreeToRemove = null
                            viewModel.prune()
                        },
                    )

                    Spacer(modifier = Modifier.weight(1f))

                    Text(
                        text = "${state.worktrees.size} worktree(s)",
                        style = MaterialTheme.typography.body2,
                        color = MaterialTheme.colors.onBackgroundSecondary,
                    )
                }

                Spacer(modifier = Modifier.height(12.dp))

                Text(
                    "Add worktree",
                    style = MaterialTheme.typography.body1,
                    fontWeight = FontWeight.Medium,
                    modifier = Modifier.padding(bottom = 6.dp),
                )

                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    AdjustableOutlinedTextField(
                        value = newPath,
                        hint = "Path for the new worktree",
                        onValueChange = { newPath = it },
                        singleLine = true,
                        modifier = Modifier.weight(1f),
                    )

                    PrimaryButton(
                        text = "Browse…",
                        onClick = {
                            val pickedDirectory = onPickDirectory()

                            if (pickedDirectory != null) {
                                newPath = pickedDirectory
                            }
                        },
                    )
                }

                Spacer(modifier = Modifier.height(6.dp))

                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    AdjustableOutlinedTextField(
                        value = branchName,
                        hint = "Optional new branch name",
                        onValueChange = { branchName = it },
                        singleLine = true,
                        modifier = Modifier.weight(1f),
                    )

                    PrimaryButton(
                        text = "Create",
                        enabled = newPath.isNotBlank(),
                        onClick = {
                            viewModel.add(newPath, branchName)
                            newPath = ""
                            branchName = ""
                        },
                    )
                }

                Spacer(modifier = Modifier.height(12.dp))

                Box(modifier = Modifier.weight(1f)) {
                    when {
                        state.isLoading && state.worktrees.isEmpty() -> Box(
                            modifier = Modifier.fillMaxSize(),
                            contentAlignment = Alignment.Center,
                        ) {
                            CircularProgressIndicator(color = MaterialTheme.colors.primaryVariant)
                        }

                        state.worktrees.isEmpty() && state.error == null -> Box(
                            modifier = Modifier.fillMaxSize(),
                            contentAlignment = Alignment.Center,
                        ) {
                            Text(
                                "No worktrees found.",
                                style = MaterialTheme.typography.body1,
                                color = MaterialTheme.colors.onBackgroundSecondary,
                            )
                        }

                        else -> LazyColumn(modifier = Modifier.fillMaxSize()) {
                            items(state.worktrees, key = { it.path }) { worktree ->
                                WorktreeRow(
                                    worktree = worktree,
                                    isSelected = worktree.path == selectedPath,
                                    onClick = { selectedPath = worktree.path },
                                    onOpen = { onOpenWorktree(worktree.path) },
                                    onRemove = {
                                        worktreeToRemove = worktree
                                        forceRemoval = false
                                    },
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

                worktreeToRemove?.let { target ->
                    RemovalConfirmation(
                        worktree = target,
                        force = forceRemoval,
                        onForceChange = { forceRemoval = it },
                        onCancel = { worktreeToRemove = null },
                        onConfirm = {
                            viewModel.remove(target, forceRemoval)
                            worktreeToRemove = null
                            selectedPath = null
                        },
                    )
                }
            }
        }
    }
}

@Composable
private fun WorktreeRow(
    worktree: WorktreeInfo,
    isSelected: Boolean,
    onClick: () -> Unit,
    onOpen: () -> Unit,
    onRemove: () -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(vertical = 2.dp)
            .clip(RoundedCornerShape(4.dp))
            .backgroundIf(isSelected, MaterialTheme.colors.backgroundSelected)
            .handMouseClickable { onClick() }
            .padding(horizontal = 8.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = worktree.path,
                style = MaterialTheme.typography.body2,
                fontWeight = FontWeight.Medium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )

            val details = buildList {
                worktree.branch?.let { add("Branch: $it") }
                worktree.shortHead?.let { add("HEAD: $it") }

                if (worktree.isDetached) add("detached")
                if (worktree.isBare) add("bare")
            }.joinToString(" • ")

            if (details.isNotEmpty()) {
                Text(
                    text = details,
                    style = MaterialTheme.typography.body2,
                    color = MaterialTheme.colors.onBackgroundSecondary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }

            if (worktree.isLocked || worktree.isPrunable) {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (worktree.isLocked) {
                        Text(
                            "locked",
                            style = MaterialTheme.typography.caption,
                            color = MaterialTheme.colors.onBackgroundSecondary,
                        )
                    }

                    if (worktree.isPrunable) {
                        Text(
                            "prunable",
                            style = MaterialTheme.typography.caption,
                            color = MaterialTheme.colors.error,
                        )
                    }
                }
            }
        }

        PrimaryButton(
            text = "Open",
            backgroundColor = Color.Transparent,
            textColor = MaterialTheme.colors.primaryVariant,
            onClick = onOpen,
        )

        PrimaryButton(
            text = "Remove",
            backgroundColor = Color.Transparent,
            textColor = MaterialTheme.colors.error,
            onClick = onRemove,
        )
    }
}

@Composable
private fun RemovalConfirmation(
    worktree: WorktreeInfo,
    force: Boolean,
    onForceChange: (Boolean) -> Unit,
    onCancel: () -> Unit,
    onConfirm: () -> Unit,
) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .padding(top = 8.dp)
            .clip(RoundedCornerShape(4.dp))
            .background(MaterialTheme.colors.error.copy(alpha = 0.12f))
            .padding(12.dp),
    ) {
        Text(
            text = "Remove worktree '${worktree.path}'?",
            style = MaterialTheme.typography.body1,
            fontWeight = FontWeight.Medium,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )

        Row(verticalAlignment = Alignment.CenterVertically) {
            Checkbox(
                checked = force,
                onCheckedChange = onForceChange,
            )

            Text(
                text = "Force removal (discards uncommitted changes)",
                style = MaterialTheme.typography.body2,
            )
        }

        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.End,
        ) {
            PrimaryButton(
                text = "Cancel",
                backgroundColor = Color.Transparent,
                textColor = MaterialTheme.colors.onBackground,
                onClick = onCancel,
            )

            Spacer(modifier = Modifier.width(8.dp))

            PrimaryButton(
                text = "Remove",
                backgroundColor = MaterialTheme.colors.error,
                textColor = MaterialTheme.colors.onError,
                onClick = onConfirm,
            )
        }
    }
}

/**
 * Centers the dialog content in the window regardless of the anchor position.
 */
private object CenteredPopupPositionProvider : PopupPositionProvider {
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
