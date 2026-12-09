import { Button, Column, Host, ListItem, Switch, Text, TextButton } from "@expo/ui/jetpack-compose";
import { clip, defaultMinSize, fillMaxWidth, Shapes, testID, toggleable } from "@expo/ui/jetpack-compose/modifiers";
import { useState, type ReactNode } from "react";
import { useMaterialTheme } from "../ui/materialTheme";
import { MATERIAL_SEGMENT_GAP, materialSegmentCorners, materialSize } from "../ui/materialTokens";
import { actionLayout } from "../ui/tokens";
import type { MaterialOnboardingActionProps, MaterialOnboardingListProps } from "./MaterialOnboarding";

function MaterialHost({ children, minHeight }: { children: ReactNode; minHeight: number }) {
  const { dark, scheme } = useMaterialTheme();
  const [contentHeight, setContentHeight] = useState(0);
  return (
    <Host
      matchContents={{ vertical: true }}
      style={{ minHeight: Math.max(minHeight, contentHeight), flexShrink: 0 }}
      onLayoutContent={({ nativeEvent: { height } }) => setContentHeight(height)}
      colorScheme={dark ? "dark" : "light"}
      colorOverrides={scheme as Record<keyof typeof scheme, `#${string}`>}
      ignoreSafeAreaKeyboardInsets
    >
      {children}
    </Host>
  );
}

export function MaterialOnboardingAction({ title, onPress, secondary }: MaterialOnboardingActionProps) {
  const Action = secondary ? TextButton : Button;
  const minHeight = secondary ? actionLayout.height.regular : actionLayout.height.hero;
  return (
    <MaterialHost minHeight={minHeight}>
      <Action
        onClick={onPress}
        modifiers={[
          fillMaxWidth(),
          defaultMinSize({ minHeight }),
          testID(secondary ? "materialOnboardingSecondary" : "materialOnboardingPrimary"),
        ]}
      >
        <Text style={{ typography: secondary ? "labelLarge" : "titleMedium", textAlign: "center" }}>{title}</Text>
      </Action>
    </MaterialHost>
  );
}

export function MaterialOnboardingList({ rows }: MaterialOnboardingListProps) {
  const { scheme } = useMaterialTheme();
  return (
    <MaterialHost minHeight={rows.length * materialSize.listItemOneLine + Math.max(0, rows.length - 1) * MATERIAL_SEGMENT_GAP}>
      <Column modifiers={[fillMaxWidth()]} verticalArrangement={{ spacedBy: MATERIAL_SEGMENT_GAP }}>
        {rows.map(({ title, toggle }, index) => {
          const corners = materialSegmentCorners(index, rows.length);
          const shape = Shapes.RoundedCorner({
            topStart: corners.borderTopLeftRadius,
            topEnd: corners.borderTopRightRadius,
            bottomStart: corners.borderBottomLeftRadius,
            bottomEnd: corners.borderBottomRightRadius,
          });
          return (
            <ListItem
              key={title}
              colors={{ containerColor: scheme.surfaceContainerHigh }}
              modifiers={[
                clip(shape),
                ...(toggle ? [toggleable(toggle.checked, () => toggle.onChange(!toggle.checked), { role: "switch" })] : []),
              ]}
            >
              <ListItem.HeadlineContent>
                <Text>{title}</Text>
              </ListItem.HeadlineContent>
              {toggle ? (
                <ListItem.TrailingContent>
                  <Switch value={toggle.checked} />
                </ListItem.TrailingContent>
              ) : null}
            </ListItem>
          );
        })}
      </Column>
    </MaterialHost>
  );
}

export function MaterialDefaultBrowserInstructions({ steps }: { steps: readonly string[] }) {
  return <MaterialOnboardingList rows={steps.map((title, index) => ({ title: `${index + 1}. ${title}` }))} />;
}
