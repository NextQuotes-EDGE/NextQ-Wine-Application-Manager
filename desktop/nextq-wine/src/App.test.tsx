import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";
import App, { ExternalWineApplications } from "./App";

describe("desktop foundation", () => {
  afterEach(() => {
    cleanup();
    localStorage.clear();
  });

  it("renders the compact overview and labels unsupported workflows honestly", () => {
    render(<App />);
    expect(screen.getByRole("heading", { name: "Overview" })).toBeTruthy();
    expect(screen.getByText("Register existing applications from My Applications.")).toBeTruthy();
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

  it("opens the application registry page", async () => {
    const user = userEvent.setup();
    render(<App />);

    await user.click(screen.getByRole("button", { name: "My applications" }));
    expect(screen.getByRole("heading", { name: "My Applications" })).toBeTruthy();
    expect(screen.getByText("Register existing application")).toBeTruthy();
  });

  it("explains the per-app permission defaults on the security page", async () => {
    const user = userEvent.setup();
    render(<App />);

    await user.click(screen.getByRole("button", { name: "Security & permissions" }));
    expect(screen.getByRole("heading", { name: "Security & permissions" })).toBeTruthy();
    expect(screen.getByText(/Network and clipboard start denied/)).toBeTruthy();
    expect(screen.getByText("No applications to configure")).toBeTruthy();
  });

  it("opens the isolated installer workflow and keeps native file access unavailable in web preview", async () => {
    const user = userEvent.setup();
    render(<App />);

    await user.click(screen.getAllByRole("button", { name: "Install application" })[0]);
    expect(screen.getByRole("heading", { name: "Install application" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Choose installer file…" }).hasAttribute("disabled")).toBe(true);
    expect(screen.getByText(/A compatible local runtime is required/)).toBeTruthy();
  });

  it("opens the offline catalogue and backup recovery surfaces", async () => {
    const user = userEvent.setup();
    render(<App />);

    await user.click(screen.getByRole("button", { name: "Local catalogue" }));
    expect(screen.getAllByRole("heading", { name: "Local catalogue" }).length).toBeGreaterThan(0);
    expect(screen.getByText("No matching catalogue entries")).toBeTruthy();

    await user.click(screen.getByRole("button", { name: "Backups & recovery" }));
    expect(screen.getByRole("heading", { name: "Backups & recovery" })).toBeTruthy();
    expect(screen.getAllByText("Create backup").length).toBeGreaterThan(0);
  });

  it("opens runtime and diagnostics snapshots honestly", async () => {
    const user = userEvent.setup();
    render(<App />);

    await user.click(screen.getByRole("button", { name: "Runtimes & prefixes" }));
    expect(screen.getByRole("heading", { name: "Runtimes & prefixes" })).toBeTruthy();
    expect(screen.getByText("No managed prefixes")).toBeTruthy();

    await user.click(screen.getByRole("button", { name: "Diagnostics & logs" }));
    expect(screen.getByRole("heading", { name: "Diagnostics & logs" })).toBeTruthy();
    expect(screen.getByText(/Open the native desktop app/)).toBeTruthy();
  });

  it("shows external Wine applications as read-only and without launch controls", () => {
    render(
      <ExternalWineApplications
        report={{
          scannedPrefixes: 1,
          applications: [{
            id: "wine-hfm:registry:example",
            name: "HFM MetaTrader 5",
            publisher: "MetaQuotes Ltd.",
            version: "5.00",
            architecture: "win64",
            prefixName: "wine-hfm",
          }],
          warnings: [],
        }}
      />,
    );

    expect(screen.getByText("HFM MetaTrader 5")).toBeTruthy();
    expect(screen.getByText("wine-hfm · read-only")).toBeTruthy();
    expect(screen.getByText(/NextQ cannot launch or change their prefixes/)).toBeTruthy();
    expect(screen.queryByRole("button")).toBeNull();
  });
});
