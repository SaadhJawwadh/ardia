import { useEffect, useState } from "react";
import { AppState, Platform, StyleSheet, Text, View } from "react-native";
import { PASSKEYS_COPY, passkeysReadiness, passwordsCopy, passwordsLeftCopy, passwordsReadyLine, type PasskeysReadiness } from "../../lib/passwords";
import { popSettings } from "../../state/settings/nav";
import { openAutoFillSettings, refreshPasswords, removePasswordsFromPhone, setPasskeysEnabled, setPasswordsFill, usePasswords } from "../../state/settings/passwords";
import { showToast } from "../../state/toasts/store";
import { font, settingsLayout, shape, space, Symbol, useDesign, useTheme, useWarningInk, type SymbolName } from "../ui";
import { useMaterialTheme } from "../ui/materialTheme";
import { materialShape, materialSize, materialType } from "../ui/materialTokens";
import { ButtonRow, Divider, Group, SettingsPage, ToggleRow } from "./SettingsKit";

const STATUS_ICON: Record<PasskeysReadiness["tone"], SymbolName> = {
  ready: "checkmarkCircle",
  warning: "exclamationmarkTriangle",
  neutral: "info",
};

export function PasswordsPage() {
  const state = usePasswords((s) => s.state);
  const passkeys = usePasswords((s) => s.passkeys);
  const platform = Platform.OS === "ios" ? "ios" : "android";
  const copy = passwordsCopy(platform);
  const left = passwordsLeftCopy(platform);
  const readiness = passkeysReadiness(passkeys);
  const [removing, setRemoving] = useState(false);
  const [openingSettings, setOpeningSettings] = useState(false);
  const removePasswords = async () => {
    setRemoving(true);
    await removePasswordsFromPhone();
    setRemoving(false);
  };
  const openProviderSettings = async () => {
    setOpeningSettings(true);
    const opened = await openAutoFillSettings();
    setOpeningSettings(false);
    if (!opened) showToast("Couldn’t open Android settings", "warning");
  };
  useEffect(() => {
    void refreshPasswords();
    const returns = AppState.addEventListener("change", (next) => {
      if (next === "active") void refreshPasswords();
    });
    return () => returns.remove();
  }, []);
  return (
    <SettingsPage title={copy.title} onBack={popSettings}>
      {platform === "android" ? (
        <Group header={PASSKEYS_COPY.section} footer={readiness.guidance}>
          <ToggleRow title={PASSKEYS_COPY.toggle} value={passkeys?.enabled ?? true} detail={readiness.summary} divider onChange={(on) => void setPasskeysEnabled(on)} />
          <PasskeysStatusRow readiness={readiness} divider />
          <ButtonRow title={PASSKEYS_COPY.manageProviders} enabled={!openingSettings} busy={openingSettings} onPress={() => void openProviderSettings()} />
        </Group>
      ) : null}
      {state?.supported ? (
        <Group header={platform === "android" ? "Desktop Passwords" : undefined} footer={state.providerEnabled ? copy.footerOn : copy.footerOff}>
          <ToggleRow title={copy.autofill} value={state.providerEnabled} detail={passwordsReadyLine(state, platform)} onChange={(on) => void setPasswordsFill(on)} />
        </Group>
      ) : null}
      {platform === "android" && state?.leftOnPhone ? (
        <Group header={left.title} footer={left.footer}>
          <ButtonRow title={left.action} destructive enabled={!removing} busy={removing} onPress={() => void removePasswords()} />
        </Group>
      ) : null}
    </SettingsPage>
  );
}

function PasskeysStatusRow({ readiness, divider }: { readiness: PasskeysReadiness; divider?: boolean }) {
  const material = useDesign() === "material";
  const theme = useTheme();
  const warningInk = useWarningInk();
  const { scheme } = useMaterialTheme();
  const icon = STATUS_ICON[readiness.tone];
  const provider = readiness.providerLabel ? `${PASSKEYS_COPY.providerPrefix}: ${readiness.providerLabel}` : null;
  if (material) {
    const badgeFill = readiness.tone === "ready" ? scheme.primaryContainer : readiness.tone === "warning" ? scheme.errorContainer : scheme.surfaceContainerHigh;
    const badgeInk = readiness.tone === "ready" ? scheme.onPrimaryContainer : readiness.tone === "warning" ? scheme.onErrorContainer : scheme.onSurfaceVariant;
    const iconInk = readiness.tone === "ready" ? scheme.primary : readiness.tone === "warning" ? scheme.error : scheme.onSurfaceVariant;
    return (
      <View testID="passkeysStatusRow" accessible accessibilityLabel={`${PASSKEYS_COPY.statusLabel}: ${readiness.badge}`} style={styles.materialRow}>
        <View style={styles.leading}>
          <Symbol name={icon} size={materialSize.icon} color={iconInk} />
        </View>
        <View style={styles.fill}>
          <Text style={[materialType.bodyLarge, { color: scheme.onSurface }]}>{PASSKEYS_COPY.statusLabel}</Text>
          {provider ? (
            <Text numberOfLines={2} style={[materialType.bodyMedium, { color: scheme.onSurfaceVariant }]}>
              {provider}
            </Text>
          ) : null}
        </View>
        <View testID="passkeysStatusBadge" style={[styles.materialBadge, { backgroundColor: badgeFill }]}>
          <Text style={[materialType.labelMedium, { color: badgeInk }]}>{readiness.badge}</Text>
        </View>
      </View>
    );
  }
  const classicInk = readiness.tone === "ready" ? theme.switchOn : readiness.tone === "warning" ? warningInk : theme.secondaryLabel;
  return (
    <View>
      <View testID="passkeysStatusRow" accessible accessibilityLabel={`${PASSKEYS_COPY.statusLabel}: ${readiness.badge}`} style={styles.row}>
        <Symbol name={icon} size={materialSize.icon} color={classicInk} />
        <View style={styles.fill}>
          <Text style={[font.body, { color: theme.label }]}>{PASSKEYS_COPY.statusLabel}</Text>
          {provider ? (
            <Text numberOfLines={2} style={[font.footnote, { color: theme.secondaryLabel }]}>
              {provider}
            </Text>
          ) : null}
        </View>
        <View testID="passkeysStatusBadge" style={[styles.classicBadge, { backgroundColor: theme.tertiaryFill }]}>
          <Text style={[font.footnote, { color: classicInk }]}>{readiness.badge}</Text>
        </View>
      </View>
      {divider ? <Divider /> : null}
    </View>
  );
}

const styles = StyleSheet.create({
  materialRow: { flexDirection: "row", alignItems: "center", gap: materialSize.listIconGap, minHeight: materialSize.listItemTwoLine, paddingHorizontal: materialSize.listInset, paddingVertical: space.s },
  row: { flexDirection: "row", alignItems: "center", gap: settingsLayout.labelGap, minHeight: settingsLayout.rowMinHeight, paddingHorizontal: settingsLayout.rowInset, paddingVertical: space.s },
  leading: { width: materialSize.icon, height: materialSize.icon, alignItems: "center", justifyContent: "center" },
  fill: { flex: 1, gap: space.tight },
  materialBadge: { paddingHorizontal: space.s, paddingVertical: space.xs, borderRadius: materialShape.full },
  classicBadge: { paddingHorizontal: space.s, paddingVertical: space.xs, borderRadius: shape.control },
});
