import { useEffect, useState } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import {
  applyDensity,
  getStoredDensity,
  type Density,
} from "./lib/density";
import type { RuntimeStatus } from "./types/runtime";
import "./App.css";

type PageId =
  | "overview"
  | "applications"
  | "catalogue"
  | "install"
  | "runtimes"
  | "security"
  | "backups"
  | "diagnostics"
  | "settings";

const navigation: Array<{ id: PageId; label: string; icon: string }> = [
  { id: "overview", label: "Overview", icon: "grid" },
  { id: "applications", label: "My applications", icon: "apps" },
  { id: "catalogue", label: "Application catalogue", icon: "catalogue" },
  { id: "install", label: "Install application", icon: "plus" },
  { id: "runtimes", label: "Runtimes & prefixes", icon: "layers" },
  { id: "security", label: "Security & permissions", icon: "shield" },
  { id: "backups", label: "Backups & recovery", icon: "backup" },
  { id: "diagnostics", label: "Diagnostics & logs", icon: "activity" },
];

const plannedPages: Record<Exclude<PageId, "overview" | "settings">, string> = {
  applications: "Application registration and per-application prefixes are not available yet.",
  catalogue: "Catalogue browsing is not available yet. No installer is downloaded or run.",
  install: "Installer inspection and execution are not available yet.",
  runtimes: "Only read-only discovery of the existing local runtime is available.",
  security: "Per-application permission management is not available yet.",
  backups: "Backup and recovery are currently handled by the parrot-wine32 scripts.",
  diagnostics: "Structured application diagnostics are not available yet.",
};

function Icon({ name, size = 17 }: { name: string; size?: number }) {
  const common = {
    width: size,
    height: size,
    viewBox: "0 0 24 24",
    fill: "none",
    stroke: "currentColor",
    strokeWidth: 1.8,
    strokeLinecap: "round" as const,
    strokeLinejoin: "round" as const,
    "aria-hidden": true as const,
  };

  switch (name) {
    case "grid":
      return <svg {...common}><rect x="3.5" y="3.5" width="7" height="7" rx="1.2" /><rect x="13.5" y="3.5" width="7" height="7" rx="1.2" /><rect x="3.5" y="13.5" width="7" height="7" rx="1.2" /><rect x="13.5" y="13.5" width="7" height="7" rx="1.2" /></svg>;
    case "apps":
      return <svg {...common}><rect x="4" y="4" width="6" height="6" rx="1" /><rect x="14" y="4" width="6" height="6" rx="1" /><rect x="4" y="14" width="6" height="6" rx="1" /><path d="M17 14v6m-3-3h6" /></svg>;
    case "catalogue":
      return <svg {...common}><path d="M4 5.5A2.5 2.5 0 0 1 6.5 3H20v16H6.5A2.5 2.5 0 0 1 4 16.5z" /><path d="M4 16.5A2.5 2.5 0 0 1 6.5 14H20M8 7h8M8 10h6" /></svg>;
    case "plus":
      return <svg {...common}><path d="M12 5v14M5 12h14" /></svg>;
    case "layers":
      return <svg {...common}><path d="m12 3 9 5-9 5-9-5 9-5Z" /><path d="m3 12 9 5 9-5M3 16l9 5 9-5" /></svg>;
    case "shield":
      return <svg {...common}><path d="M12 3 20 6v5c0 5-3.4 8.3-8 10-4.6-1.7-8-5-8-10V6z" /><path d="m9 12 2 2 4-4" /></svg>;
    case "backup":
      return <svg {...common}><path d="M4 7h16v13H4zM8 7V4h8v3M8 12h8M8 16h5" /><path d="m16 3 3 3-3 3" /></svg>;
    case "activity":
      return <svg {...common}><path d="M3 12h4l3-8 4 16 3-8h4" /></svg>;
    case "settings":
      return <svg {...common}><circle cx="12" cy="12" r="3" /><path d="m19.4 15 .1.1 1.2 1-1.4 2.4-1.5-.5a7.9 7.9 0 0 1-1.6.9L16 20.5h-2.8l-.3-1.6a7.9 7.9 0 0 1-1.7-.7l-1.4.8-2-2 .8-1.4a7.9 7.9 0 0 1-.6-1.6l-1.7-.3v-2.8l1.6-.3a7.9 7.9 0 0 1 .7-1.7L7.8 7.5l2-2 1.4.8a7.9 7.9 0 0 1 1.6-.6l.4-1.7H16l.3 1.6a7.9 7.9 0 0 1 1.7.7l1.4-.8 2 2-.8 1.4a7.9 7.9 0 0 1 .6 1.6l1.7.4v2.8l-1.6.3a7.9 7.9 0 0 1-.7 1.7Z" transform="translate(-1 -1) scale(.92)" /></svg>;
    case "chevron":
      return <svg {...common}><path d="m9 18 6-6-6-6" /></svg>;
    case "refresh":
      return <svg {...common}><path d="M20 7v5h-5M4 17v-5h5" /><path d="M5.6 9a7 7 0 0 1 11.8-2L20 12M4 12l2.6 5a7 7 0 0 0 11.8-2" /></svg>;
    case "check":
      return <svg {...common}><path d="m5 12 4 4L19 6" /></svg>;
    case "alert":
      return <svg {...common}><path d="M10.3 4.2 2.8 17.4A1.8 1.8 0 0 0 4.4 20h15.2a1.8 1.8 0 0 0 1.6-2.6L13.7 4.2a2 2 0 0 0-3.4 0Z" /><path d="M12 9v4m0 3h.01" /></svg>;
    default:
      return <svg {...common}><circle cx="12" cy="12" r="8" /></svg>;
  }
}

function RuntimeCard({
  runtime,
  loading,
  error,
  onRefresh,
}: {
  runtime: RuntimeStatus | null;
  loading: boolean;
  error: string | null;
  onRefresh: () => void;
}) {
  let statusTitle = "Checking runtime";
  let statusDescription = "Read-only local inspection in progress.";
  let statusClass = "pending";

  if (!isTauri()) {
    statusTitle = "Desktop check unavailable";
    statusDescription = "Open the native desktop app to inspect local Podman.";
    statusClass = "muted";
  } else if (error) {
    statusTitle = "Runtime check failed";
    statusDescription = error;
    statusClass = "warning";
  } else if (!loading && runtime) {
    statusTitle = runtime.title;
    statusDescription = runtime.detail;
    statusClass = runtime.status === "compatible" ? "success" : "warning";
  }

  return (
    <section className="panel runtime-panel" aria-labelledby="runtime-heading">
      <div className="panel-heading">
        <div>
          <span className="eyebrow">LOCAL ENVIRONMENT</span>
          <h2 id="runtime-heading">Wine runtime</h2>
        </div>
        <button
          className="icon-button"
          type="button"
          onClick={onRefresh}
          aria-label="Refresh runtime status"
          disabled={loading || !isTauri()}
        >
          <Icon name="refresh" size={16} />
        </button>
      </div>
      <div className={`runtime-status ${statusClass}`} role="status" aria-live="polite">
        <span className="status-indicator" aria-hidden="true" />
        <div>
          <strong>{statusTitle}</strong>
          <p>{statusDescription}</p>
        </div>
      </div>
      <div className="runtime-facts">
        <div><span>Runtime target</span><strong>parrot-wine32</strong></div>
        <div><span>Wine target</span><strong>10.0~repack-6</strong></div>
        <div><span>Architectures</span><strong>32-bit · 64-bit</strong></div>
        <div><span>Network policy</span><strong>Disabled by default</strong></div>
      </div>
      {runtime?.status === "compatible" && (
        <p className="subtle-note">
          Image labels match this runtime. Package authenticity and runnable
          health are not verified by this read-only check.
        </p>
      )}
    </section>
  );
}

function DensitySettings({
  density,
  onChange,
}: {
  density: Density;
  onChange: (value: Density) => void;
}) {
  const options: Array<{ value: Density; label: string; description: string }> = [
    { value: "compact", label: "Compact", description: "More information in less space" },
    { value: "comfortable", label: "Comfortable", description: "Balanced spacing and readability" },
    { value: "spacious", label: "Spacious", description: "Larger controls and roomier layout" },
  ];

  return (
    <section className="panel settings-panel" aria-labelledby="density-heading">
      <div className="panel-heading">
        <div>
          <span className="eyebrow">APPEARANCE</span>
          <h2 id="density-heading">Display density</h2>
          <p className="panel-description">
            Adjusts component sizes and spacing. Your system display scaling is respected.
          </p>
        </div>
      </div>
      <div className="density-options" role="group" aria-label="Display density">
        {options.map((option) => (
          <button
            key={option.value}
            className={`density-option${density === option.value ? " selected" : ""}`}
            type="button"
            aria-pressed={density === option.value}
            onClick={() => onChange(option.value)}
          >
            <span className="density-radio" aria-hidden="true" />
            <span><strong>{option.label}</strong><small>{option.description}</small></span>
          </button>
        ))}
      </div>
    </section>
  );
}

function App() {
  const [density, setDensity] = useState<Density>(() => getStoredDensity());
  const [page, setPage] = useState<PageId>("overview");
  const [runtime, setRuntime] = useState<RuntimeStatus | null>(null);
  const [runtimeLoading, setRuntimeLoading] = useState(true);
  const [runtimeError, setRuntimeError] = useState<string | null>(null);

  useEffect(() => {
    applyDensity(density);
  }, [density]);

  async function refreshRuntime() {
    if (!isTauri()) {
      setRuntimeLoading(false);
      return;
    }
    setRuntimeLoading(true);
    setRuntimeError(null);
    try {
      setRuntime(await invoke<RuntimeStatus>("get_runtime_status"));
    } catch (error) {
      setRuntimeError(error instanceof Error ? error.message : String(error));
      setRuntime(null);
    } finally {
      setRuntimeLoading(false);
    }
  }

  useEffect(() => {
    void refreshRuntime();
  }, []);

  function changeDensity(nextDensity: Density) {
    setDensity(nextDensity);
    window.localStorage.setItem("nextq-wine.density", nextDensity);
  }

  const pageTitle = page === "overview"
    ? "Overview"
    : page === "settings"
      ? "Settings"
      : navigation.find((item) => item.id === page)?.label ?? "NextQ Wine";
  const runtimeAvailable = runtime?.status === "compatible";
  const rootlessLabel = runtime?.rootless === true
    ? "Rootless"
    : runtime?.rootless === false
      ? "Rootless required"
      : "Not verified";
  const footerRuntimeLabel = runtime?.rootless === true
    ? "Rootless Podman"
    : runtime?.rootless === false
      ? "Rootful Podman"
      : "Runtime unverified";

  return (
    <div className="app-shell" data-density={density}>
      <aside className="sidebar" aria-label="Main navigation">
        <a className="brand" href="#overview" onClick={() => setPage("overview")}>
          <span className="brand-mark" aria-hidden="true"><span /></span>
          <span className="brand-copy">
            <strong>NextQ <span>Wine</span></strong>
            <small>APPLICATION MANAGER</small>
          </span>
        </a>
        <div className="nav-caption">WORKSPACE</div>
        <nav className="primary-nav">
          {navigation.map((item) => (
            <button
              key={item.id}
              type="button"
              className={`nav-item${page === item.id ? " active" : ""}`}
              aria-current={page === item.id ? "page" : undefined}
              aria-label={item.label}
              title={item.label}
              onClick={() => setPage(item.id)}
            >
              <Icon name={item.icon} />
              <span>{item.label}</span>
              {item.id === "overview" && <span className="nav-indicator" aria-hidden="true" />}
            </button>
          ))}
        </nav>
        <div className="sidebar-spacer" />
        <button
          type="button"
          className={`nav-item settings-nav${page === "settings" ? " active" : ""}`}
          aria-current={page === "settings" ? "page" : undefined}
          onClick={() => setPage("settings")}
        >
          <Icon name="settings" />
          <span>Settings</span>
        </button>
        <div className="sidebar-footer">
          <span className={`runtime-mini-dot${runtime?.rootless === true ? " verified" : ""}`} />
          <span>{footerRuntimeLabel}</span>
          <span className="footer-version">v1.1.0</span>
        </div>
      </aside>

      <main className="main-area">
        <header className="topbar">
          <div className="breadcrumb"><span>NextQ Wine</span><Icon name="chevron" size={14} /><strong>{pageTitle}</strong></div>
          <div className="topbar-actions">
            <span className="environment-label"><span className="inline-dot" /> LOCAL ENVIRONMENT</span>
            <button className="avatar-button" type="button" aria-label="Open settings" onClick={() => setPage("settings")}>
              <Icon name="settings" size={16} />
            </button>
          </div>
        </header>

        <div className="page-content">
          {page === "overview" ? (
            <>
              <section className="page-heading">
                <div>
                  <span className="eyebrow">YOUR WORKSPACE</span>
                  <h1>Overview</h1>
                  <p>Manage your Windows applications on Linux.</p>
                </div>
                <button
                  className="button button-primary"
                  type="button"
                  onClick={() => setPage("install")}
                  aria-label="Install application (planned)"
                >
                  <Icon name="plus" size={16} /> Install application
                </button>
              </section>

              <section className="stat-grid" aria-label="Workspace summary">
                <article className="stat-card">
                  <div className="stat-label"><span>APPLICATIONS</span><span className="stat-icon blue"><Icon name="apps" size={16} /></span></div>
                  <div className="stat-value">—</div>
                  <p>Registry not available yet</p>
                </article>
                <article className="stat-card">
                  <div className="stat-label"><span>RUNNING NOW</span><span className="stat-icon green"><Icon name="activity" size={16} /></span></div>
                  <div className="stat-value">—</div>
                  <p>Session monitoring not available</p>
                </article>
                <article className="stat-card">
                  <div className="stat-label"><span>RUNTIME IMAGE</span><span className="stat-icon violet"><Icon name="layers" size={16} /></span></div>
                  <div className="stat-value">{runtimeAvailable ? "1" : "—"}</div>
                  <p>{runtimeAvailable ? "Local image identity confirmed" : "Local image not verified"}</p>
                </article>
                <article className="stat-card">
                  <div className="stat-label"><span>SECURITY</span><span className="stat-icon amber"><Icon name="shield" size={16} /></span></div>
                  <div className="stat-value status-value">{runtime?.rootless === true && <span className="inline-dot verified" />}{rootlessLabel}</div>
                  <p>{runtime?.rootless === true ? "Local Podman engine verified" : runtime?.rootless === false ? "Local Podman engine is not rootless" : "Local runtime not verified"}</p>
                </article>
              </section>

              <div className="dashboard-grid">
                <RuntimeCard
                  runtime={runtime}
                  loading={runtimeLoading}
                  error={runtimeError}
                  onRefresh={() => void refreshRuntime()}
                />
                <section className="panel security-panel" aria-labelledby="security-heading">
                  <div className="panel-heading">
                    <div><span className="eyebrow">SECURITY MODEL</span><h2 id="security-heading">Runtime security target</h2></div>
                    <span className="security-badge"><Icon name="shield" size={13} /> DESIGN POLICY</span>
                  </div>
                  <ul className="security-list">
                    <li><span className="policy-marker" aria-hidden="true" /><span><strong>Rootless containers</strong><small>Required by the current runtime launcher</small></span></li>
                    <li><span className="policy-marker" aria-hidden="true" /><span><strong>Network disabled</strong><small>Default policy in the current runtime launcher</small></span></li>
                    <li><span className="policy-marker" aria-hidden="true" /><span><strong>Restricted filesystem</strong><small>Writable paths are limited by the runtime launcher</small></span></li>
                  </ul>
                  <button className="text-link" type="button" onClick={() => setPage("security")}>
                    View security details <Icon name="chevron" size={14} />
                  </button>
                </section>

                <section className="panel applications-panel" aria-labelledby="applications-heading">
                  <div className="panel-heading">
                    <div><span className="eyebrow">LIBRARY</span><h2 id="applications-heading">My applications</h2></div>
                    <button className="text-link" type="button" onClick={() => setPage("applications")}>
                      View all <Icon name="chevron" size={14} />
                    </button>
                  </div>
                  <div className="empty-state">
                    <span className="empty-icon"><Icon name="apps" size={20} /></span>
                    <div><strong>Your library is ready</strong><p>Application registration will be available in a later phase.</p></div>
                  </div>
                </section>

                <section className="panel operations-panel" aria-labelledby="operations-heading">
                  <div className="panel-heading">
                    <div><span className="eyebrow">ACTIVITY</span><h2 id="operations-heading">Recent operations</h2></div>
                    <span className="quiet-label">LAST 7 DAYS</span>
                  </div>
                  <div className="empty-state compact-empty">
                    <span className="empty-icon"><Icon name="activity" size={18} /></span>
                    <div><strong>No recent operations</strong><p>Operation history will appear here.</p></div>
                  </div>
                </section>
              </div>

              <footer className="page-footnote">
                <Icon name="alert" size={14} />
                <span>Desktop manager foundation. Installation, catalogue and application management are not enabled yet.</span>
              </footer>
            </>
          ) : page === "settings" ? (
            <>
              <section className="page-heading">
                <div><span className="eyebrow">PREFERENCES</span><h1>Settings</h1><p>Personalize the NextQ Wine desktop experience.</p></div>
              </section>
              <div className="settings-layout">
                <DensitySettings density={density} onChange={changeDensity} />
                <section className="panel settings-panel">
                  <div className="panel-heading"><div><span className="eyebrow">RUNTIME</span><h2>Runtime discovery</h2><p className="panel-description">Read-only local inspection. No container is started and no prefix is opened.</p></div></div>
                  <RuntimeCard runtime={runtime} loading={runtimeLoading} error={runtimeError} onRefresh={() => void refreshRuntime()} />
                </section>
              </div>
            </>
          ) : (
            <>
              <section className="page-heading">
                <div><span className="eyebrow">WORKSPACE</span><h1>{pageTitle}</h1><p>{plannedPages[page]}</p></div>
              </section>
              <section className="panel planned-panel">
                <span className="planned-icon"><Icon name="activity" size={20} /></span>
                <div><h2>Planned for a later phase</h2><p>This control is intentionally inactive until its runtime and security workflow is implemented and verified.</p></div>
              </section>
              {page === "runtimes" && (
                <RuntimeCard runtime={runtime} loading={runtimeLoading} error={runtimeError} onRefresh={() => void refreshRuntime()} />
              )}
            </>
          )}
        </div>
      </main>
    </div>
  );
}

export default App;
