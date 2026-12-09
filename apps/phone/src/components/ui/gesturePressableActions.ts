import type { AccessibilityActionEvent, AccessibilityActionInfo } from "react-native";
import type { PressableEvent } from "react-native-gesture-handler";

const ACTIVATE = "activate";
const LONG_PRESS = "longpress";

let accessibilityLongPressed: () => void = () => undefined;

export const onGestureAccessibilityLongPress = (handler: () => void) => {
  accessibilityLongPressed = handler;
};

export type MeasuredBox = { pageX: number; pageY: number; width: number; height: number };

export type MeasureTarget = () => ((done: (box: MeasuredBox) => void) => void) | null;

export type GesturePressableActionInput = {
  os: string;
  disabled?: boolean | null;
  accessibilityActions?: readonly AccessibilityActionInfo[];
  onAccessibilityAction?: (event: AccessibilityActionEvent) => void;
  onPress?: ((event: PressableEvent) => void) | null;
  onLongPress?: ((event: PressableEvent) => void) | null;
  longPressLabel?: string;
  measureTarget: MeasureTarget;
};

export type GesturePressableActionWiring = {
  intercepts: boolean;
  accessibilityActions: readonly AccessibilityActionInfo[] | undefined;
  onAccessibilityAction: ((event: AccessibilityActionEvent) => void) | undefined;
};

export function pressAtCenter(pageX: number, pageY: number, width: number, height: number): PressableEvent {
  const touch = { identifier: 0, locationX: width / 2, locationY: height / 2, pageX: pageX + width / 2, pageY: pageY + height / 2, target: 0, timestamp: 0 };
  return { nativeEvent: { ...touch, changedTouches: [], touches: [] } };
}

function invokeAtCenter(handler: (event: PressableEvent) => void, measureTarget: MeasureTarget) {
  const measure = measureTarget();
  if (!measure) {
    handler(pressAtCenter(0, 0, 0, 0));
    return;
  }
  measure(({ pageX, pageY, width, height }) => handler(pressAtCenter(pageX, pageY, width, height)));
}

export function gesturePressableActionWiring({
  os,
  disabled,
  accessibilityActions,
  onAccessibilityAction,
  onPress,
  onLongPress,
  longPressLabel,
  measureTarget,
}: GesturePressableActionInput): GesturePressableActionWiring {
  const ownsActivate = accessibilityActions?.some((action) => action.name === ACTIVATE) ?? false;
  const ownsLongPress = accessibilityActions?.some((action) => action.name === LONG_PRESS) ?? false;
  const addsActivate = Boolean(onPress) && !ownsActivate;
  const addsLongPress = Boolean(onLongPress) && !ownsLongPress;
  if (os !== "android" || (!addsActivate && !addsLongPress)) {
    return { intercepts: false, accessibilityActions, onAccessibilityAction };
  }
  const added: AccessibilityActionInfo[] = [];
  if (!disabled) {
    if (addsActivate) added.push({ name: ACTIVATE });
    if (addsLongPress) added.push(longPressLabel ? { name: LONG_PRESS, label: longPressLabel } : { name: LONG_PRESS });
  }
  const actions = disabled ? accessibilityActions : [...(accessibilityActions ?? []), ...added];
  const onAction = (event: AccessibilityActionEvent) => {
    const actionName = event.nativeEvent.actionName;
    if (actionName === ACTIVATE && addsActivate) {
      if (!disabled && onPress) invokeAtCenter(onPress, measureTarget);
      return;
    }
    if (actionName === LONG_PRESS && addsLongPress) {
      if (!disabled && onLongPress) {
        accessibilityLongPressed();
        invokeAtCenter(onLongPress, measureTarget);
      }
      return;
    }
    onAccessibilityAction?.(event);
  };
  return { intercepts: true, accessibilityActions: actions, onAccessibilityAction: onAction };
}
