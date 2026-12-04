import { useCallback, useRef, type Ref } from "react";
import { Platform, type ViewInstance } from "react-native";
import { Pressable, type PressableProps } from "react-native-gesture-handler";
import { gesturePressableActionWiring } from "./gesturePressableActions";

export type GesturePressableProps = Omit<PressableProps, "ref"> & {
  ref?: Ref<ViewInstance>;
  longPressLabel?: string;
};

function useViewRef(ref: Ref<ViewInstance> | undefined) {
  const view = useRef<ViewInstance | null>(null);
  const keepView = useCallback(
    (node: ViewInstance | null) => {
      view.current = node;
      const callerCleanup = typeof ref === "function" ? ref(node) : undefined;
      if (ref && typeof ref !== "function") ref.current = node;
      return () => {
        view.current = null;
        if (typeof callerCleanup === "function") callerCleanup();
        else if (typeof ref === "function") ref(null);
        else if (ref) ref.current = null;
      };
    },
    [ref],
  );
  return { view, keepView };
}

export function GesturePressable({ ref, accessibilityActions, onAccessibilityAction, longPressLabel, ...props }: GesturePressableProps) {
  const { view, keepView } = useViewRef(ref);
  const { onPress, onLongPress, disabled } = props;
  const wiring = gesturePressableActionWiring({
    os: Platform.OS,
    disabled,
    accessibilityActions,
    onAccessibilityAction,
    onPress,
    onLongPress,
    longPressLabel,
    measureTarget: () => {
      const target = view.current;
      if (!target) return null;
      return (done) => target.measure((_x, _y, width, height, pageX, pageY) => done({ pageX, pageY, width, height }));
    },
  });
  if (!wiring.intercepts) {
    return <Pressable ref={ref} accessibilityActions={accessibilityActions} onAccessibilityAction={onAccessibilityAction} {...props} />;
  }
  return <Pressable ref={keepView} accessibilityActions={wiring.accessibilityActions} onAccessibilityAction={wiring.onAccessibilityAction} {...props} />;
}
