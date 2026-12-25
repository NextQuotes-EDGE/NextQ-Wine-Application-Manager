import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";
import App from "./App";

describe("desktop foundation", () => {
  afterEach(() => {
    cleanup();
    localStorage.clear();
  });

  it("renders the compact overview and labels unsupported workflows honestly", () => {
    render(<App />);
    expect(screen.getByRole("heading", { name: "Overview" })).toBeTruthy();
    expect(screen.getByText("Application registration will be available in a later phase.")).toBeTruthy();
    expect(document.querySelector(".app-shell")?.getAttribute("data-density")).toBe("compact");
    expect(screen.getByText("Runtime unverified")).toBeTruthy();
    expect(screen.getByText("DESIGN POLICY")).toBeTruthy();
    expect(screen.queryByText("BASELINE")).toBeNull();
  });

  it("persists a selected density and applies it to the layout", async () => {
    const user = userEvent.setup();
    render(<App />);
    await user.click(screen.getByRole("button", { name: "Settings" }));
    await user.click(screen.getByRole("button", { name: /Comfortable/ }));

    expect(localStorage.getItem("nextq-wine.density")).toBe("comfortable");
    expect(document.querySelector(".app-shell")?.getAttribute("data-density")).toBe("comfortable");
    expect(screen.getByRole("button", { name: /Comfortable/ }).getAttribute("aria-pressed")).toBe("true");
  });
});
