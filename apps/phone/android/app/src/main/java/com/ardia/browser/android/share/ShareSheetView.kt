package com.ardia.browser.android.share

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.ardia.browser.android.R
import com.ardia.browser.android.system.SystemDevice
import com.ardia.browser.android.system.SystemSpace
import com.ardia.browser.android.system.SystemTab
import com.ardia.design.ArdiaLogoMark
import com.ardia.design.ArdiaSymbols
import com.ardia.design.ArdiaThemeState
import com.ardia.design.ArdiaType
import com.ardia.design.BrowsePalette
import com.ardia.design.LocalReduceMotion
import com.ardia.design.Motion
import com.ardia.design.Palette
import com.ardia.design.Radius
import com.ardia.design.Spacing
import com.ardia.design.adaptive
import com.ardia.design.ardiaColor
import com.ardia.design.semibold

object SharePalette {
    val group = adaptive(Color.White, ardiaColor(0x2C2C2E))
    val scrim = Color.Black.copy(alpha = 0.32f)
    val rowPressed = adaptive(Color.Black.copy(alpha = 0.05f), Color.White.copy(alpha = 0.08f))
    val chipBorder = adaptive(Color.Black.copy(alpha = 0.12f), Color.White.copy(alpha = 0.16f))
}

object ShareTags {
    const val CARD = "share.card"
    const val OPEN = "share.open"
    const val SAVE_LATER = "share.saveLater"
    const val CLOSE = "share.close"
    const val TARGET = "share.target"
    const val DONE = "share.done"
    const val LINK_PICKER = "share.linkPicker"
    const val LINK_ALL = "share.linkAll"
    const val LINK_ITEM = "share.linkItem"
    const val PHONE_SPACES = "share.phoneSpaces"
    const val MAC_SPACES = "share.macSpaces"
}

@Composable
fun ShareSheetView(model: ShareSheetModel) {
    val reduceMotion = LocalReduceMotion.current
    val presented = remember { MutableTransitionState(false).apply { targetState = true } }
    val haptics = LocalHapticFeedback.current
    LaunchedEffect(model.completions) { if (model.completions > 0) haptics.performHapticFeedback(HapticFeedbackType.Confirm) }
    LaunchedEffect(model.failures) { if (model.failures > 0) haptics.performHapticFeedback(HapticFeedbackType.Reject) }
    BackHandler(onBack = model.cancel)
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.BottomCenter) {
        AnimatedVisibility(presented, enter = fadeIn(Motion.smooth.spec()), exit = fadeOut()) {
            Box(
                Modifier
                    .fillMaxSize()
                    .background(SharePalette.scrim)
                    .clickable(interactionSource = remember { MutableInteractionSource() }, indication = null, onClick = model.cancel),
            )
        }
        AnimatedVisibility(
            presented,
            enter = if (reduceMotion) fadeIn(Motion.reducedFade.spec()) else slideInVertically(Motion.smooth.spec()) { it },
            exit = fadeOut(),
        ) {
            Column(
                Modifier
                    .fillMaxWidth()
                    .windowInsetsPadding(WindowInsets.statusBars)
                    .padding(top = Spacing.section * 2)
                    .clip(RoundedCornerShape(topStart = Radius.sheet, topEnd = Radius.sheet))
                    .background(ArdiaThemeState.look.surface.current)
                    .clickable(interactionSource = remember { MutableInteractionSource() }, indication = null) {}
                    .verticalScroll(rememberScrollState())
                    .windowInsetsPadding(WindowInsets.navigationBars)
                    .padding(horizontal = Spacing.page, vertical = Spacing.medium)
                    .testTag(ShareTags.CARD),
                verticalArrangement = Arrangement.spacedBy(Spacing.medium),
            ) {
                ShareHeader(model)
                AnimatedContent(
                    targetState = model.phase,
                    contentKey = { it::class },
                    transitionSpec = {
                        if (reduceMotion) fadeIn() togetherWith fadeOut() else (fadeIn(Motion.snappy.spec()) + scaleIn(Motion.snappy.spec(), 0.92f)) togetherWith fadeOut()
                    },
                    label = "share-phase",
                ) { phase ->
                    when (phase) {
                        ShareSheetModel.Phase.Ready -> if (model.hasContent) ShareActions(model) else NothingToShare()
                        is ShareSheetModel.Phase.Sending, ShareSheetModel.Phase.Saving -> Box(
                            Modifier.fillMaxWidth().heightIn(min = 160.dp),
                            contentAlignment = Alignment.Center,
                        ) { CircularProgressIndicator() }
                        is ShareSheetModel.Phase.Done -> Confirmation(phase)
                    }
                }
            }
        }
    }
}

@Composable
private fun ShareHeader(model: ShareSheetModel) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Spacing.small)) {
        ArdiaLogoMark(Modifier.size(width = 40.dp, height = 32.dp))
        Column(Modifier.weight(1f)) {
            val headingText = when {
                model.page.title.isNotBlank() -> model.page.title
                model.hasMultipleLinks -> "${model.links.size} Links"
                else -> model.page.displayTitle.ifEmpty { stringResource(R.string.app_name) }
            }
            Text(
                headingText,
                style = ArdiaType.headline,
                color = BrowsePalette.foregroundPrimary.current,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            val subtitleText = when {
                model.hasMultipleLinks -> "${model.links.size} links extracted"
                else -> model.page.host
            }
            subtitleText?.let {
                Text(it, style = ArdiaType.subheadline, color = BrowsePalette.foregroundSecondary.current, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        val close = stringResource(R.string.share_close)
        Box(
            Modifier
                .size(30.dp)
                .clip(CircleShape)
                .background(BrowsePalette.fieldFill.current)
                .clickable(onClickLabel = close, role = Role.Button, onClick = model.cancel)
                .testTag(ShareTags.CLOSE),
            contentAlignment = Alignment.Center,
        ) {
            Icon(ArdiaSymbols.xmark, contentDescription = close, modifier = Modifier.size(14.dp), tint = BrowsePalette.foregroundSecondary.current)
        }
    }
}

@Composable
private fun ShareActions(model: ShareSheetModel) {
    Column(verticalArrangement = Arrangement.spacedBy(Spacing.medium)) {
        if (model.hasMultipleLinks) {
            LinkPickerSection(model)
        }
        if (model.phoneSpaces.isNotEmpty()) {
            SpacePickerSection(
                title = "Phone Space",
                spaces = model.phoneSpaces,
                selected = model.selectedPhoneSpace,
                tag = ShareTags.PHONE_SPACES,
                onSelect = model::selectPhoneSpace,
            )
        }
        ShareGroup {
            val openTitle = when {
                !model.opensPage -> stringResource(R.string.share_search_in_ardia)
                model.activeUrls.size > 1 -> "Open ${model.activeUrls.size} Links in Ardia"
                else -> stringResource(R.string.share_open_in_ardia)
            }
            ShareRow(
                title = openTitle,
                subtitle = model.selectedPhoneSpace?.name,
                icon = if (model.opensPage) ArdiaSymbols.arrowUpForwardAppFill else ArdiaSymbols.magnifyingglass,
                modifier = Modifier.testTag(ShareTags.OPEN),
                onClick = model::openInArdia,
            )
            if (model.opensPage) {
                HorizontalDivider(Modifier.padding(start = ShareRowLayout.dividerInset))
                val saveSubtitle = buildList {
                    if (model.activeUrls.size > 1) add("${model.activeUrls.size} links")
                    model.selectedPhoneSpace?.let { add(it.name) }
                }.joinToString(" · ").ifEmpty { null }
                ShareRow(
                    title = "Save for Later",
                    subtitle = saveSubtitle,
                    icon = ArdiaSymbols.archiveboxFill,
                    modifier = Modifier.testTag(ShareTags.SAVE_LATER),
                    onClick = model::saveForLater,
                )
            }
        }
        val targets = model.sendTargets
        if (targets.isNotEmpty() || model.macSpaces.isNotEmpty()) {
            Column(verticalArrangement = Arrangement.spacedBy(Spacing.tight)) {
                Text(
                    stringResource(if (model.sendsOnlyToMacs) R.string.share_send_to_your_mac else R.string.share_send_to_your_devices),
                    style = ArdiaType.footnote.semibold,
                    color = BrowsePalette.foregroundSecondary.current,
                    modifier = Modifier.padding(start = Spacing.page).semantics { heading() },
                )
                if (model.macSpaces.isNotEmpty()) {
                    SpacePickerRow(
                        spaces = model.macSpaces,
                        selected = model.selectedMacSpace,
                        tag = ShareTags.MAC_SPACES,
                        onSelect = model::selectMacSpace,
                    )
                }
                if (targets.isNotEmpty()) {
                    ShareGroup {
                        targets.forEachIndexed { index, device ->
                            if (index > 0) HorizontalDivider(Modifier.padding(start = ShareRowLayout.dividerInset))
                            ShareRow(
                                title = device.name,
                                subtitle = model.selectedMacSpace?.name,
                                icon = deviceIcon(device),
                                modifier = Modifier.testTag(ShareTags.TARGET),
                                onClick = { model.send(device) },
                            )
                        }
                    }
                }
            }
        } else if (model.offersSyncHint) {
            Text(
                stringResource(R.string.share_sync_hint),
                style = ArdiaType.footnote,
                color = BrowsePalette.foregroundSecondary.current,
                modifier = Modifier.padding(horizontal = Spacing.page),
            )
        }
    }
}

@Composable
private fun LinkPickerSection(model: ShareSheetModel) {
    Column(Modifier.testTag(ShareTags.LINK_PICKER), verticalArrangement = Arrangement.spacedBy(Spacing.tight)) {
        Text(
            "Links (${model.links.size})",
            style = ArdiaType.footnote.semibold,
            color = BrowsePalette.foregroundSecondary.current,
            modifier = Modifier.padding(start = Spacing.page).semantics { heading() },
        )
        ShareGroup {
            SelectableLinkRow(
                title = "All ${model.links.size} links",
                subtitle = null,
                selected = model.selectAllLinks,
                modifier = Modifier.testTag(ShareTags.LINK_ALL),
                onClick = model::pickAllLinks,
            )
            model.links.forEach { url ->
                HorizontalDivider(Modifier.padding(start = ShareRowLayout.dividerInset))
                val host = SystemTab("", url).host ?: url
                SelectableLinkRow(
                    title = host,
                    subtitle = url,
                    selected = !model.selectAllLinks && model.chosenUrl == url,
                    modifier = Modifier.testTag(ShareTags.LINK_ITEM),
                    onClick = { model.pickLink(url) },
                )
            }
        }
    }
}

@Composable
private fun SelectableLinkRow(title: String, subtitle: String?, selected: Boolean, modifier: Modifier = Modifier, onClick: () -> Unit) {
    Row(
        modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .clickable(role = Role.RadioButton, onClick = onClick)
            .padding(horizontal = Spacing.page, vertical = Spacing.small),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(
            ArdiaSymbols.link,
            contentDescription = null,
            modifier = Modifier.size(18.dp),
            tint = if (selected) Palette.formAccent.current else BrowsePalette.foregroundSecondary.current,
        )
        Spacer(Modifier.width(Spacing.small))
        Column(Modifier.weight(1f)) {
            Text(title, style = ArdiaType.body, color = BrowsePalette.foregroundPrimary.current, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (subtitle != null) {
                Text(subtitle, style = ArdiaType.footnote, color = BrowsePalette.foregroundSecondary.current, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        if (selected) {
            Spacer(Modifier.width(Spacing.small))
            Icon(ArdiaSymbols.checkmark, contentDescription = null, modifier = Modifier.size(16.dp), tint = Palette.formAccent.current)
        }
    }
}

@Composable
private fun SpacePickerSection(title: String, spaces: List<SystemSpace>, selected: SystemSpace?, tag: String, onSelect: (SystemSpace) -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(Spacing.tight)) {
        Text(
            title,
            style = ArdiaType.footnote.semibold,
            color = BrowsePalette.foregroundSecondary.current,
            modifier = Modifier.padding(start = Spacing.page).semantics { heading() },
        )
        SpacePickerRow(spaces = spaces, selected = selected, tag = tag, onSelect = onSelect)
    }
}

@Composable
private fun SpacePickerRow(spaces: List<SystemSpace>, selected: SystemSpace?, tag: String, onSelect: (SystemSpace) -> Unit) {
    Row(
        Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).testTag(tag),
        horizontalArrangement = Arrangement.spacedBy(Spacing.tight),
    ) {
        spaces.forEach { space ->
            val isSelected = selected?.id == space.id
            Row(
                Modifier
                    .clip(RoundedCornerShape(percent = 50))
                    .background(if (isSelected) Palette.formAccent.current else SharePalette.group.current)
                    .border(1.dp, if (isSelected) Palette.formAccent.current else SharePalette.chipBorder.current, RoundedCornerShape(percent = 50))
                    .clickable(role = Role.Tab) { onSelect(space) }
                    .padding(horizontal = 12.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                if (isSelected) {
                    Icon(ArdiaSymbols.checkmark, contentDescription = null, modifier = Modifier.size(13.dp), tint = Color.White)
                }
                Text(
                    space.name,
                    style = ArdiaType.subheadline.semibold,
                    color = if (isSelected) Color.White else BrowsePalette.foregroundPrimary.current,
                    maxLines = 1,
                )
            }
        }
    }
}

private fun deviceIcon(device: SystemDevice): ImageVector = if (device.isMac) ArdiaSymbols.laptopcomputer else ArdiaSymbols.iphone

object ShareRowLayout {
    val tile = 30.dp
    val dividerInset = Spacing.page + tile + Spacing.small
}

@Composable
private fun ShareGroup(content: @Composable () -> Unit) {
    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(Radius.card)).background(SharePalette.group.current)) { content() }
}

@Composable
private fun ShareRow(title: String, icon: ImageVector, modifier: Modifier = Modifier, subtitle: String? = null, onClick: () -> Unit) {
    Row(
        modifier
            .fillMaxWidth()
            .heightIn(min = 56.dp)
            .clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = Spacing.page, vertical = Spacing.small),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            Modifier.size(ShareRowLayout.tile).clip(RoundedCornerShape(Radius.concentric(Radius.card, Spacing.page))).background(Palette.formAccent.current),
            contentAlignment = Alignment.Center,
        ) {
            Icon(icon, contentDescription = null, modifier = Modifier.size(15.dp), tint = Color.White)
        }
        Spacer(Modifier.width(Spacing.small))
        Column(Modifier.weight(1f)) {
            Text(title, style = ArdiaType.body, color = BrowsePalette.foregroundPrimary.current, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (!subtitle.isNullOrBlank()) {
                Text(subtitle, style = ArdiaType.footnote, color = BrowsePalette.foregroundSecondary.current, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
    }
}

@Composable
private fun NothingToShare() {
    Box(Modifier.fillMaxWidth().heightIn(min = 120.dp), contentAlignment = Alignment.Center) {
        Text(stringResource(R.string.share_nothing), style = ArdiaType.body, color = BrowsePalette.foregroundSecondary.current, textAlign = TextAlign.Center)
    }
}

@Composable
private fun Confirmation(phase: ShareSheetModel.Phase.Done) {
    val message = when (val text = phase.message) {
        is ShareSheetModel.Message.Sent -> when {
            text.count > 1 && text.spaceName != null -> "Sent ${text.count} links to ${text.deviceName} (${text.spaceName})"
            text.count > 1 -> "Sent ${text.count} links to ${text.deviceName}"
            text.spaceName != null -> "${stringResource(R.string.share_sent_to, text.deviceName)} (${text.spaceName})"
            else -> stringResource(R.string.share_sent_to, text.deviceName)
        }
        is ShareSheetModel.Message.CouldNotSend -> stringResource(R.string.share_could_not_send, text.deviceName)
        is ShareSheetModel.Message.Saved -> when {
            text.count > 1 && text.spaceName != null -> "Saved ${text.count} links for later in ${text.spaceName}"
            text.count > 1 -> "Saved ${text.count} links for later"
            text.spaceName != null -> "Saved for later in ${text.spaceName}"
            else -> "Saved for later"
        }
        ShareSheetModel.Message.CouldNotSave -> "Couldn’t save for later."
        ShareSheetModel.Message.CouldNotOpen -> stringResource(R.string.share_could_not_open)
    }
    Column(
        Modifier.fillMaxWidth().heightIn(min = 160.dp).testTag(ShareTags.DONE),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(Spacing.small, Alignment.CenterVertically),
    ) {
        Icon(
            if (phase.succeeded) ArdiaSymbols.checkmarkCircleFill else ArdiaSymbols.exclamationmarkTriangleFill,
            contentDescription = null,
            modifier = Modifier.size(44.dp),
            tint = if (phase.succeeded) Palette.success.current else BrowsePalette.findError,
        )
        Text(message, style = ArdiaType.headline, color = BrowsePalette.foregroundPrimary.current, textAlign = TextAlign.Center)
    }
}
