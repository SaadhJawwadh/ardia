export type MaterialOnboardingActionProps = { title: string; onPress: () => void; secondary: boolean };

export type MaterialOnboardingRow = {
  title: string;
  toggle?: { checked: boolean; onChange: (checked: boolean) => void };
};

export type MaterialOnboardingListProps = { rows: readonly MaterialOnboardingRow[] };

export function MaterialOnboardingAction(_props: MaterialOnboardingActionProps) {
  return null;
}

export function MaterialOnboardingList(_props: MaterialOnboardingListProps) {
  return null;
}

export function MaterialDefaultBrowserInstructions(_props: { steps: readonly string[] }) {
  return null;
}
