export const densityValues = ["compact", "comfortable", "spacious"] as const;

export type Density = (typeof densityValues)[number];

export function isDensity(value: unknown): value is Density {
  return typeof value === "string" && densityValues.some((density) => density === value);
}

export function getStoredDensity(storage: Storage = window.localStorage): Density {
  const value = storage.getItem("nextq-wine.density");
  return isDensity(value) ? value : "compact";
}

export function applyDensity(density: Density, root: HTMLElement = document.documentElement) {
  root.dataset.density = density;
}
