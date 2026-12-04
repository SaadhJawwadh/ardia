import assert from "node:assert/strict";
import test from "node:test";
import type { AccessibilityActionEvent } from "react-native";
import type { PressableEvent } from "react-native-gesture-handler";
import { gesturePressableActionWiring } from "./gesturePressableActions.ts";

const actionEvent = (actionName: string): AccessibilityActionEvent => ({ nativeEvent: { actionName } }) as AccessibilityActionEvent;

const measuredAt = (pageX: number, pageY: number, width: number, height: number) => () => (done: (box: { pageX: number; pageY: number; width: number; height: number }) => void) =>
  done({ pageX, pageY, width, height });

test("Android gesture buttons register both activate and longpress actions and dispatch at the view center", () => {
  const pressed: PressableEvent[] = [];
  const held: PressableEvent[] = [];
  const wiring = gesturePressableActionWiring({
    os: "android",
    onPress: (event) => pressed.push(event),
    onLongPress: (event) => held.push(event),
    longPressLabel: "Close Incognito Tabs",
    measureTarget: measuredAt(20, 100, 48, 48),
  });
  assert.equal(wiring.intercepts, true);
  assert.deepEqual(wiring.accessibilityActions, [{ name: "activate" }, { name: "longpress", label: "Close Incognito Tabs" }]);
  wiring.onAccessibilityAction?.(actionEvent("activate"));
  wiring.onAccessibilityAction?.(actionEvent("longpress"));
  assert.equal(pressed.length, 1);
  assert.equal(held.length, 1);
  assert.deepEqual(
    { x: held[0]!.nativeEvent.pageX, y: held[0]!.nativeEvent.pageY, lx: held[0]!.nativeEvent.locationX, ly: held[0]!.nativeEvent.locationY },
    { x: 44, y: 124, lx: 24, ly: 24 },
  );
});

test("caller-supplied activate actions still gain longpress when onLongPress is present, while caller-owned longpress is preserved", () => {
  const customRan: string[] = [];
  const held: PressableEvent[] = [];
  const tabsButton = gesturePressableActionWiring({
    os: "android",
    accessibilityActions: [
      { name: "activate" },
      { name: "previousTab", label: "Previous Tab" },
      { name: "nextTab", label: "Next Tab" },
    ],
    onAccessibilityAction: (event) => customRan.push(event.nativeEvent.actionName),
    onPress: () => customRan.push("pressProp"),
    onLongPress: (event) => held.push(event),
    longPressLabel: "Recent Tabs",
    measureTarget: () => null,
  });
  assert.equal(tabsButton.intercepts, true);
  assert.deepEqual(tabsButton.accessibilityActions, [
    { name: "activate" },
    { name: "previousTab", label: "Previous Tab" },
    { name: "nextTab", label: "Next Tab" },
    { name: "longpress", label: "Recent Tabs" },
  ]);
  tabsButton.onAccessibilityAction?.(actionEvent("activate"));
  tabsButton.onAccessibilityAction?.(actionEvent("previousTab"));
  tabsButton.onAccessibilityAction?.(actionEvent("longpress"));
  assert.deepEqual(customRan, ["activate", "previousTab"]);
  assert.equal(held.length, 1);

  const addressField = gesturePressableActionWiring({
    os: "android",
    accessibilityActions: [{ name: "activate" }, { name: "longpress", label: "Page Menu" }],
    onAccessibilityAction: (event) => customRan.push(`owned:${event.nativeEvent.actionName}`),
    onPress: () => customRan.push("unusedPress"),
    onLongPress: () => customRan.push("unusedHold"),
    measureTarget: () => null,
  });
  assert.equal(addressField.intercepts, false);
});

test("long-press-only rows register longpress alongside custom actions, and disabled or non-Android controls add nothing", () => {
  const calls: string[] = [];
  const failedRow = gesturePressableActionWiring({
    os: "android",
    accessibilityActions: [{ name: "remove", label: "Remove archive.zip" }],
    onAccessibilityAction: (event) => calls.push(event.nativeEvent.actionName),
    onLongPress: () => calls.push("menu"),
    measureTarget: measuredAt(0, 200, 320, 56),
  });
  assert.equal(failedRow.intercepts, true);
  assert.deepEqual(failedRow.accessibilityActions, [{ name: "remove", label: "Remove archive.zip" }, { name: "longpress" }]);
  failedRow.onAccessibilityAction?.(actionEvent("remove"));
  failedRow.onAccessibilityAction?.(actionEvent("longpress"));
  assert.deepEqual(calls, ["remove", "menu"]);

  const disabled = gesturePressableActionWiring({
    os: "android",
    disabled: true,
    accessibilityActions: [{ name: "custom", label: "Custom" }],
    onPress: () => calls.push("disabledPress"),
    onLongPress: () => calls.push("disabledHold"),
    measureTarget: () => null,
  });
  assert.deepEqual(disabled.accessibilityActions, [{ name: "custom", label: "Custom" }]);
  disabled.onAccessibilityAction?.(actionEvent("activate"));
  disabled.onAccessibilityAction?.(actionEvent("longpress"));
  assert.deepEqual(calls, ["remove", "menu"]);

  const ios = gesturePressableActionWiring({
    os: "ios",
    onPress: () => calls.push("iosPress"),
    onLongPress: () => calls.push("iosHold"),
    measureTarget: () => null,
  });
  assert.equal(ios.intercepts, false);
});
