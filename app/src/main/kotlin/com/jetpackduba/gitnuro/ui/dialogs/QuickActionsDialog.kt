package com.jetpackduba.gitnuro.ui.dialogs

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.Icon
import androidx.compose.material.MaterialTheme
import androidx.compose.material.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.jetpackduba.gitnuro.LocalTab
import com.jetpackduba.gitnuro.Screen
import com.jetpackduba.gitnuro.extensions.backgroundIf
import com.jetpackduba.gitnuro.extensions.handMouseClickable
import com.jetpackduba.gitnuro.keybindings.KeybindingOption
import com.jetpackduba.gitnuro.keybindings.matchesBinding
import com.jetpackduba.gitnuro.theme.backgroundSelected
import com.jetpackduba.gitnuro.theme.onBackgroundSecondary
import com.jetpackduba.gitnuro.ui.components.AdjustableOutlinedTextField
import com.jetpackduba.gitnuro.ui.components.PrimaryButton
import com.jetpackduba.gitnuro.ui.components.SecondaryButton
import com.jetpackduba.gitnuro.ui.dialogs.base.MaterialDialog
import org.jetbrains.compose.resources.painterResource

@Composable
fun QuickActionsDialog(
    viewModel: QuickActionsViewModel,
    onDismiss: () -> Unit,
    onShowSignOff: () -> Unit,
    onShowClone: () -> Unit,
) {
    val textFieldFocusRequester = remember { FocusRequester() }
    val backStack = LocalTab.current.backStack

    val allItems by viewModel.allItems.collectAsState()
    var searchFilter by remember { mutableStateOf("") }
    val filteredItems = remember(searchFilter, allItems) { viewModel.search(searchFilter) }
    var selectedIndex by remember { mutableStateOf(0) }
    var showPopStashConfirmation by remember { mutableStateOf(false) }

    LaunchedEffect(filteredItems) {
        selectedIndex = 0
    }

    fun execute(item: QuickLaunchItem) {
        when (item.actionId) {
            QuickLaunchActionIds.REFRESH -> {
                viewModel.refreshRepository()
                onDismiss()
            }

            QuickLaunchActionIds.FETCH_ALL -> {
                viewModel.fetchAll()
                onDismiss()
            }

            QuickLaunchActionIds.PULL -> {
                viewModel.pull()
                onDismiss()
            }

            QuickLaunchActionIds.PUSH -> {
                viewModel.push()
                onDismiss()
            }

            QuickLaunchActionIds.STASH -> {
                viewModel.stash()
                onDismiss()
            }

            QuickLaunchActionIds.POP_STASH -> {
                showPopStashConfirmation = true
            }

            QuickLaunchActionIds.CREATE_BRANCH -> {
                backStack.removeLastOrNull()
                backStack.add(Screen.BranchCreate(null))
            }

            QuickLaunchActionIds.OPEN_REPOSITORY -> {
                // Dismiss first so the native picker is not shown behind the dialog.
                onDismiss()
                viewModel.pickAndOpenRepository()
            }

            QuickLaunchActionIds.OPEN_RECENT_REPOSITORY -> {
                onDismiss()
                viewModel.openRepository(item.subtitle ?: item.title)
            }

            QuickLaunchActionIds.NEW_TAB -> {
                viewModel.openNewTab()
                onDismiss()
            }

            QuickLaunchActionIds.SETTINGS -> {
                backStack.removeLastOrNull()
                backStack.add(Screen.Settings)
            }

            QuickLaunchActionIds.SIGNOFF -> onShowSignOff()

            QuickLaunchActionIds.CLONE -> onShowClone()

            QuickLaunchActionIds.OPEN_IN_FILE_MANAGER -> {
                viewModel.openProjectInFileExplorer()
                onDismiss()
            }

            QuickLaunchActionIds.CHECKOUT_BRANCH -> {
                viewModel.checkoutBranch(item.title)
                onDismiss()
            }

            QuickLaunchActionIds.CHECKOUT_TAG -> {
                viewModel.checkoutTag(item.title)
                onDismiss()
            }

            else -> onDismiss()
        }
    }

    QuickLaunchView(
        onDismiss = onDismiss,
        selectedIndex = selectedIndex,
        filteredItems = filteredItems,
        onAction = { execute(it) },
        searchFilter = searchFilter,
        textFieldFocusRequester = textFieldFocusRequester,
        onChangeSelectedIndex = { selectedIndex = it },
        onChangeSearchFilter = { searchFilter = it },
    )

    if (showPopStashConfirmation) {
        MaterialDialog(
            onCloseRequested = { showPopStashConfirmation = false },
            background = MaterialTheme.colors.surface,
        ) {
            Column(modifier = Modifier.width(420.dp).padding(24.dp)) {
                Text(
                    text = "Pop the latest stash?",
                    style = MaterialTheme.typography.h6,
                    color = MaterialTheme.colors.onBackground,
                )
                Text(
                    text = "This applies the most recent stash to the working tree and removes it from the stash list.",
                    style = MaterialTheme.typography.body2,
                    color = MaterialTheme.colors.onBackground,
                    modifier = Modifier.padding(top = 12.dp, bottom = 24.dp),
                )
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.End,
                ) {
                    SecondaryButton(
                        text = "Cancel",
                        onClick = { showPopStashConfirmation = false },
                        modifier = Modifier.padding(end = 8.dp),
                    )
                    PrimaryButton(
                        text = "Pop stash",
                        onClick = {
                            showPopStashConfirmation = false
                            viewModel.popStash()
                            onDismiss()
                        },
                    )
                }
            }
        }
    }
}

@Composable
private fun QuickLaunchView(
    onDismiss: () -> Unit,
    selectedIndex: Int,
    filteredItems: List<QuickLaunchItem>,
    onAction: (QuickLaunchItem) -> Unit,
    searchFilter: String,
    textFieldFocusRequester: FocusRequester,
    onChangeSelectedIndex: (Int) -> Unit,
    onChangeSearchFilter: (String) -> Unit,
) {
    val selectedItem = filteredItems.getOrNull(selectedIndex)
    val listState = rememberLazyListState()

    val rows = remember(filteredItems) {
        val itemsByCategory = filteredItems.groupBy { it.category }

        QuickLaunchCategory.values().flatMap { category ->
            val categoryItems = itemsByCategory[category].orEmpty()

            if (categoryItems.isEmpty()) {
                emptyList()
            } else {
                listOf<QuickLaunchRow>(QuickLaunchRow.Header(category)) +
                        categoryItems.map { QuickLaunchRow.Entry(it) }
            }
        }
    }

    LaunchedEffect(selectedItem, rows) {
        if (selectedItem != null) {
            val lazyIndex = rows.indexOfFirst {
                it is QuickLaunchRow.Entry && it.item == selectedItem
            }

            if (lazyIndex >= 0) {
                listState.animateScrollToItem(lazyIndex)
            }
        }
    }

    MaterialDialog(
        onCloseRequested = onDismiss,
        background = MaterialTheme.colors.surface,
    ) {
        Column(
            modifier = Modifier.width(680.dp)
                .height(480.dp)
                .onPreviewKeyEvent { keyEvent ->
                    when {
                        keyEvent.matchesBinding(KeybindingOption.DOWN) -> {
                            if (selectedIndex < filteredItems.lastIndex) {
                                onChangeSelectedIndex(selectedIndex + 1)
                            }

                            true
                        }

                        keyEvent.matchesBinding(KeybindingOption.UP) -> {
                            if (selectedIndex > 0) {
                                onChangeSelectedIndex(selectedIndex - 1)
                            }

                            true
                        }

                        keyEvent.matchesBinding(KeybindingOption.SIMPLE_ACCEPT) -> {
                            selectedItem?.let { onAction(it) }
                            true
                        }

                        else -> false
                    }
                }
        ) {
            AdjustableOutlinedTextField(
                value = searchFilter,
                hint = "Search commands, branches, tags or repositories. Press ESC to close",
                onValueChange = { onChangeSearchFilter(it) },
                maxLines = 1,
                modifier = Modifier.fillMaxWidth()
                    .padding(bottom = 8.dp)
                    .focusRequester(textFieldFocusRequester),
            )

            if (filteredItems.isEmpty()) {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .weight(1f),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        text = "No matches",
                        color = MaterialTheme.colors.onBackground,
                        style = MaterialTheme.typography.body1,
                    )
                }
            } else {
                LazyColumn(
                    state = listState,
                    modifier = Modifier
                        .fillMaxWidth()
                        .weight(1f),
                ) {
                    rows.forEach { row ->
                        when (row) {
                            is QuickLaunchRow.Header -> item {
                                QuickLaunchCategoryHeader(row.category)
                            }

                            is QuickLaunchRow.Entry -> item {
                                QuickLaunchItemRow(
                                    item = row.item,
                                    isSelected = row.item == selectedItem,
                                    onClick = onAction,
                                )
                            }
                        }
                    }
                }
            }

            LaunchedEffect(Unit) {
                textFieldFocusRequester.requestFocus()
            }
        }
    }
}

@Composable
private fun QuickLaunchCategoryHeader(category: QuickLaunchCategory) {
    Text(
        text = category.title,
        color = MaterialTheme.colors.onBackgroundSecondary,
        style = MaterialTheme.typography.caption,
        modifier = Modifier.padding(start = 12.dp, top = 12.dp, bottom = 4.dp),
    )
}

@Composable
private fun QuickLaunchItemRow(
    item: QuickLaunchItem,
    isSelected: Boolean,
    onClick: (QuickLaunchItem) -> Unit,
) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(4.dp))
            .backgroundIf(isSelected, MaterialTheme.colors.backgroundSelected)
            .handMouseClickable { onClick(item) }
            .padding(vertical = 8.dp, horizontal = 12.dp),
    ) {
        Icon(
            painterResource(item.icon),
            contentDescription = null,
            modifier = Modifier.size(18.dp),
            tint = MaterialTheme.colors.onBackground,
        )

        Spacer(Modifier.width(12.dp))

        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = item.title,
                color = MaterialTheme.colors.onBackground,
                style = MaterialTheme.typography.body1,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )

            val subtitle = item.subtitle
            if (subtitle != null) {
                Text(
                    text = subtitle,
                    color = MaterialTheme.colors.onBackgroundSecondary,
                    style = MaterialTheme.typography.body2,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

private sealed interface QuickLaunchRow {
    data class Header(val category: QuickLaunchCategory) : QuickLaunchRow
    data class Entry(val item: QuickLaunchItem) : QuickLaunchRow
}
