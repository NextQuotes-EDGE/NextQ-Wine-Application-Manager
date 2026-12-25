import { afterEach, describe, expect, it } from "vitest";
import { applyDensity, getStoredDensity, isDensity } from "./density";

describe("display density", () => {
  afterEach(() => localStorage.clear());

  it("defaults to compact and ignores invalid saved values", () => {
    expect(getStoredDensity()).toBe("compact");
    localStorage.setItem("nextq-wine.density", "tiny");
    expect(getStoredDensity()).toBe("compact");
  });

  it("accepts and applies each supported density", () => {
    for (const density of ["compact", "comfortable", "spacious"] as const) {
      expect(isDensity(density)).toBe(true);
      applyDensity(density, document.documentElement);
      expect(document.documentElement.dataset.density).toBe(density);
    }
    expect(isDensity("zoomed")).toBe(false);
  });
});
