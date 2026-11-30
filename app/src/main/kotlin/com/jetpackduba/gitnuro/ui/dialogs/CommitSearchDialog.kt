package com.jetpackduba.gitnuro.ui.dialogs

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.hoverable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsHoveredAsState
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.CircularProgressIndicator
import androidx.compose.material.Icon
import androidx.compose.material.IconButton
import androidx.compose.material.MaterialTheme
import androidx.compose.material.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.navigation3.runtime.NavKey
import com.jetpackduba.gitnuro.TabViewModel
import com.jetpackduba.gitnuro.app.generated.resources.Res
import com.jetpackduba.gitnuro.app.generated.resources.close
import com.jetpackduba.gitnuro.common.printError
import com.jetpackduba.gitnuro.domain.models.Commit
import com.jetpackduba.gitnuro.domain.usecases.SearchCommitsUseCase
import com.jetpackduba.gitnuro.extensions.backgroundIf
import com.jetpackduba.gitnuro.extensions.handMouseClickable
import com.jetpackduba.gitnuro.extensions.handOnHover
import com.jetpackduba.gitnuro.extensions.toSmartSystemString
import com.jetpackduba.gitnuro.keybindings.KeybindingOption
import com.jetpackduba.gitnuro.keybindings.matchesBinding
import com.jetpackduba.gitnuro.theme.backgroundSelected
import com.jetpackduba.gitnuro.theme.dialogOverlay
import com.jetpackduba.gitnuro.theme.onBackgroundSecondary
import com.jetpackduba.gitnuro.ui.components.AdjustableOutlinedTextField
import com.jetpackduba.gitnuro.ui.dialogs.base.MaterialDialog
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.collectLatest
import org.jetbrains.compose.resources.painterResource
import javax.inject.Inject

private const val TAG = "CommitSearchDialog"

private const val SEARCH_DEBOUNCE_MILLIS = 250L
private const val MAX_SEARCH_RESULTS = 1000

/**
 * Key used to keep [CommitSearchViewModel] alive while the commit search dialog is open. It is not
 * part of the navigation back stack, so the view model is cleared as soon as the dialog is dismissed.
 */
data object CommitSearchDialogKey : NavKey

/**
 * Thin tab-scoped view model that exposes the streaming commit search to [CommitSearchDialog].
 */
class CommitSearchViewModel @Inject constructor(
    private val searchCommitsUseCase: SearchCommitsUseCase,
) : TabViewModel() {
    fun search(
        query: String,
        currentBranchOnly: Boolean,
        currentBranchHash: String?,
        limit: Int = MAX_SEARCH_RESULTS,
    ): Flow<Commit> = searchCommitsUseCase(query, currentBranchOnly, currentBranchHash, limit)
}

/**
 * Searches commits across the whole repository (or the current branch only) by message, author or
 * hash prefix. Results are streamed as they are found and the search is cancelled when the query
 * changes or the dialog is closed.
 */
@Composable
fun CommitSearchDialog(
    viewModel: CommitSearchViewModel,
    currentBranchHash: String?,
    onDismiss: () -> Unit,
    onCommitSelected: (Commit) -> Unit,
) {
    val focusRequester = remember { FocusRequester() }
    val scrimInteractionSource = remember { MutableInteractionSource() }

    // Blocks interactions with the log while the dialog is open
    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(MaterialTheme.colors.dialogOverlay)
            .clickable(
                interactionSource = scrimInteractionSource,
                indication = null,
                onClick = {},
            )
            .onPreviewKeyEvent { keyEvent ->
                if (keyEvent.matchesBinding(KeybindingOption.EXIT)) {
                    onDismiss()
                    true
                } else {
                    false
                }
            },
        contentAlignment = Alignment.Center,
    ) {
        MaterialDialog(onCloseRequested = onDismiss) {
            CommitSearchDialogContent(
                viewModel = viewModel,
                currentBranchHash = currentBranchHash,
                focusRequester = focusRequester,
                onDismiss = onDismiss,
                onCommitSelected = onCommitSelected,
            )
        }
    }
}

@Composable
private fun CommitSearchDialogContent(
    viewModel: CommitSearchViewModel,
    currentBranchHash: String?,
    focusRequester: FocusRequester,
    onDismiss: () -> Unit,
    onCommitSelected: (Commit) -> Unit,
) {
    var query by remember { mutableStateOf("") }
    var currentBranchOnly by remember { mutableStateOf(false) }
    var isSearching by remember { mutableStateOf(false) }
    val results = remember { mutableStateListOf<Commit>() }
    val trimmedQuery = query.trim()

    // A new query (or scope) cancels the previous LaunchedEffect coroutine, which in turn cancels
    // the running RevWalk thanks to the ensureActive checks in SearchCommitsGitAction.
    LaunchedEffect(trimmedQuery, currentBranchOnly, currentBranchHash) {
        results.clear()

        if (trimmedQuery.isEmpty()) {
            isSearching = false
            return@LaunchedEffect
        }

        isSearching = true

        try {
            delay(SEARCH_DEBOUNCE_MILLIS)

            viewModel
                .search(
                    query = trimmedQuery,
                    currentBranchOnly = currentBranchOnly,
                    currentBranchHash = currentBranchHash,
                    limit = MAX_SEARCH_RESULTS,
                )
                .collectLatest { commit -> results.add(commit) }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            printError(TAG, "Error collecting commit search results", e)
        } finally {
            isSearching = false
        }
    }

    LaunchedEffect(Unit) {
        focusRequester.requestFocus()
    }

    Column(
        modifier = Modifier
            .width(760.dp)
            .height(560.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    "Search commits",
                    style = MaterialTheme.typography.h2,
                    color = MaterialTheme.colors.onBackground,
                )

                Text(
                    "By message, author, committer or hash prefix",
                    style = MaterialTheme.typography.body2,
                    color = MaterialTheme.colors.onBackgroundSecondary,
                )
            }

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

        Spacer(modifier = Modifier.height(16.dp))

        Row(verticalAlignment = Alignment.CenterVertically) {
            AdjustableOutlinedTextField(
                value = query,
                onValueChange = { query = it },
                singleLine = true,
                hint = "Search messages, authors or commit hashes",
                modifier = Modifier
                    .weight(1f)
                    .focusRequester(focusRequester),
            )

            Spacer(modifier = Modifier.width(8.dp))

            SearchScopeSelector(
                currentBranchOnly = currentBranchOnly,
                onChange = { currentBranchOnly = it },
            )
        }

        Row(
            verticalAlignment = Alignment.CenterVertically,
            modifier = Modifier
                .fillMaxWidth()
                .padding(vertical = 8.dp),
        ) {
            if (isSearching) {
                CircularProgressIndicator(
                    modifier = Modifier.size(12.dp),
                    color = MaterialTheme.colors.primaryVariant,
                    strokeWidth = 1.5.dp,
                )

                Spacer(modifier = Modifier.width(8.dp))
            }

            Text(
                text = when {
                    trimmedQuery.isEmpty() -> ""
                    results.size >= MAX_SEARCH_RESULTS -> "$MAX_SEARCH_RESULTS+ results (limit reached)"
                    else -> "${results.size} results"
                },
                style = MaterialTheme.typography.body2,
                color = MaterialTheme.colors.onBackgroundSecondary,
            )
        }

        when {
            trimmedQuery.isEmpty() -> CenteredSearchHint("Type to search all commits")

            results.isEmpty() && !isSearching -> CenteredSearchHint("No commits found")

            results.isEmpty() -> Spacer(modifier = Modifier.fillMaxSize())

            else -> {
                LazyColumn(modifier = Modifier.fillMaxSize()) {
                    items(results, key = { it.hash }) { commit ->
                        CommitSearchResultRow(
                            commit = commit,
                            onClick = {
                                onCommitSelected(commit)
                                onDismiss()
                            },
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun SearchScopeSelector(
    currentBranchOnly: Boolean,
    onChange: (Boolean) -> Unit,
) {
    Row(
        modifier = Modifier
            .clip(RoundedCornerShape(4.dp))
            .background(MaterialTheme.colors.background),
    ) {
        SearchScopeOption(
            text = "All branches",
            selected = !currentBranchOnly,
            onClick = { onChange(false) },
        )

        SearchScopeOption(
            text = "Current branch",
            selected = currentBranchOnly,
            onClick = { onChange(true) },
        )
    }
}

@Composable
private fun SearchScopeOption(
    text: String,
    selected: Boolean,
    onClick: () -> Unit,
) {
    Text(
        text = text,
        style = MaterialTheme.typography.body2,
        color = if (selected) {
            MaterialTheme.colors.onBackground
        } else {
            MaterialTheme.colors.onBackgroundSecondary
        },
        modifier = Modifier
            .backgroundIf(selected, MaterialTheme.colors.backgroundSelected)
            .handMouseClickable { onClick() }
            .padding(horizontal = 10.dp, vertical = 8.dp),
    )
}

@Composable
private fun CommitSearchResultRow(
    commit: Commit,
    onClick: () -> Unit,
) {
    val hoverInteraction = remember { MutableInteractionSource() }
    val isHovered by hoverInteraction.collectIsHoveredAsState()

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(4.dp))
            .hoverable(hoverInteraction)
            .backgroundIf(isHovered, MaterialTheme.colors.backgroundSelected)
            .handMouseClickable { onClick() }
            .padding(horizontal = 12.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = commit.shortHash,
            style = MaterialTheme.typography.body2,
            color = MaterialTheme.colors.primaryVariant,
        )

        Spacer(modifier = Modifier.width(12.dp))

        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = commit.shortMessage,
                style = MaterialTheme.typography.body1,
                color = MaterialTheme.colors.onBackground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )

            Text(
                text = "${commit.author.name.orEmpty()} · ${commit.date.toSmartSystemString()}",
                style = MaterialTheme.typography.body2,
                color = MaterialTheme.colors.onBackgroundSecondary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
private fun CenteredSearchHint(text: String) {
    Box(
        modifier = Modifier.fillMaxSize(),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = text,
            style = MaterialTheme.typography.body1,
            color = MaterialTheme.colors.onBackgroundSecondary,
            textAlign = TextAlign.Center,
            modifier = Modifier.padding(24.dp),
        )
    }
}
