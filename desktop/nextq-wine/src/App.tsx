import { useEffect, useState, type FormEvent } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import {
  applyDensity,
  getStoredDensity,
  type Density,
} from "./lib/density";
import type {
  ApplicationRecord,
  DiscoveryReport,
  ExternalWineDiscoveryReport,
  InstallationOperation,
  InstallerInspection,
  ManagedPrefix,
  PrefixBackup,
  DiagnosticReport,
  RuntimeStatus,
  RuntimeOperation,
} from "./types/runtime";
import "./App.css";

type PageId =
  | "overview"
  | "catalogue"
  | "applications"
  | "install"
  | "runtimes"
  | "security"
  | "backups"
  | "diagnostics"
  | "settings";

const navigation: Array<{ id: PageId; label: string; icon: string }> = [
  { id: "overview", label: "Overview", icon: "grid" },
  { id: "catalogue", label: "Local catalogue", icon: "backup" },
  { id: "applications", label: "My applications", icon: "apps" },
  { id: "install", label: "Install application", icon: "plus" },
  { id: "runtimes", label: "Runtimes & prefixes", icon: "layers" },
  { id: "security", label: "Security & permissions", icon: "shield" },
  { id: "backups", label: "Backups & recovery", icon: "backup" },
  { id: "diagnostics", label: "Diagnostics & logs", icon: "activity" },
];

const plannedPages: Record<Exclude<PageId, "overview" | "settings">, string> = {
  catalogue: "Browse application metadata already known to this local installation.",
  applications: "Automatically discover and manage applications already in supported prefixes.",
  install: "Inspect a local EXE or MSI and run it only in a new, isolated managed prefix.",
  runtimes: "Only read-only discovery of the existing local runtime is available.",
  security: "Network, clipboard, and display permissions are configured per application.",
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

function isManagedPrefixApplication(application: ApplicationRecord) {
  return Boolean(
    application.prefixId
      && /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(application.prefixId)
      && application.executableRelpath.startsWith("drive_c/"),
  );
}

function canLaunchApplication(application: ApplicationRecord) {
  return application.executableRelpath.startsWith("apps/")
    || isManagedPrefixApplication(application);
}

function canReviewApplication(application: ApplicationRecord) {
  return (application.discoverySource === "managed-apps"
      && application.executableRelpath.startsWith("apps/"))
    || (["prefix-registry", "start-menu"].includes(application.discoverySource)
      && isManagedPrefixApplication(application));
}

function PermissionControls({
  application,
  onUpdated,
  onError,
}: {
  application: ApplicationRecord;
  onUpdated: () => void;
  onError: (message: string | null) => void;
}) {
  async function change(
    permission: "networkAllowed" | "clipboardAllowed" | "displayAllowed",
    enabled: boolean,
  ) {
    let networkAllowed = application.networkAllowed;
    let clipboardAllowed = application.clipboardAllowed;
    let displayAllowed = application.displayAllowed;
    if (permission === "networkAllowed") networkAllowed = enabled;
    if (permission === "clipboardAllowed") clipboardAllowed = enabled;
    if (permission === "displayAllowed") {
      displayAllowed = enabled;
      if (!enabled) clipboardAllowed = false;
    }
    if (enabled && !window.confirm(
      permission === "networkAllowed"
        ? `Allow ${application.name} network access? This gives the application outbound network connectivity.`
        : permission === "clipboardAllowed"
          ? `Allow ${application.name} clipboard sharing? This requires the broader X11/XWayland display path.`
          : `Allow ${application.name} host display access?`,
    )) {
      return;
    }
    if (!enabled && permission === "displayAllowed" && !window.confirm(
      `Disable display access for ${application.name}? This also revokes clipboard access and may prevent the app from opening windows.`,
    )) {
      return;
    }
    onError(null);
    try {
      await invoke("set_application_permissions", {
        id: application.id,
        networkAllowed,
        clipboardAllowed,
        displayAllowed,
        approved: enabled,
      });
      onUpdated();
    } catch (caught) {
      onError(caught instanceof Error ? caught.message : String(caught));
    }
  }

  return (
    <div className="application-permissions" aria-label={`${application.name} permissions`}>
      <label>
        <input
          type="checkbox"
          checked={application.networkAllowed}
          disabled={application.discoveryState !== "registered" || application.architecture === "unknown"}
          onChange={(event) => void change("networkAllowed", event.target.checked)}
        />
        Network
      </label>
      <label>
        <input
          type="checkbox"
          checked={application.clipboardAllowed}
          disabled={application.discoveryState !== "registered" || application.architecture === "unknown" || !application.displayAllowed}
          onChange={(event) => void change("clipboardAllowed", event.target.checked)}
        />
        Clipboard (X11)
      </label>
      <label>
        <input
          type="checkbox"
          checked={application.displayAllowed}
          disabled={application.discoveryState !== "registered" || application.architecture === "unknown"}
          onChange={(event) => void change("displayAllowed", event.target.checked)}
        />
        Display
      </label>
    </div>
  );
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

export function ExternalWineApplications({
  report,
}: {
  report: ExternalWineDiscoveryReport;
}) {
  return (
    <section className="external-discovery" aria-labelledby="external-applications-heading">
      <div className="panel-heading">
        <div>
          <span className="eyebrow">OTHER WINE PREFIXES</span>
          <h3 id="external-applications-heading">External applications</h3>
        </div>
        <span className="quiet-label">{report.scannedPrefixes} prefix(es) scanned</span>
      </div>
      <p className="panel-description">
        These entries are read-only discoveries from Flatpak Wine. NextQ cannot launch or change their prefixes;
        install the application into a NextQ managed prefix to use manager launch and permission controls.
      </p>
      {report.applications.length === 0 ? (
        <p className="panel-description">No applications found in Flatpak Wine prefixes.</p>
      ) : (
        <div className="application-list">
          {report.applications.map((application) => (
            <article className="application-row" key={application.id}>
              <span className="empty-icon"><Icon name="apps" size={18} /></span>
              <div>
                <strong>{application.name}</strong>
                <p>
                  {application.publisher ?? "Publisher unknown"} ·
                  {" "}{application.version ?? "Version unknown"} ·
                  {" "}{application.architecture}
                </p>
              </div>
              <span className="quiet-label">{application.prefixName} · read-only</span>
            </article>
          ))}
        </div>
      )}
      {report.warnings.map((warning, index) => (
        <p className="error-text" key={`${warning}-${index}`}>{warning}</p>
      ))}
    </section>
  );
}

function ApplicationLibrary({
  applications,
  operations,
  loading,
  error,
  discoveryReport,
  externalDiscovery,
  onRefresh,
  onOperationsChanged,
}: {
  applications: ApplicationRecord[];
  operations: RuntimeOperation[];
  loading: boolean;
  error: string | null;
  discoveryReport: DiscoveryReport | null;
  externalDiscovery: ExternalWineDiscoveryReport | null;
  onRefresh: () => void;
  onOperationsChanged: () => void;
}) {
  const [name, setName] = useState("");
  const [executable, setExecutable] = useState("");
  const [architecture, setArchitecture] = useState<"win32" | "win64" | "unknown">("unknown");
  const [formError, setFormError] = useState<string | null>(null);

  async function registerApplication(event: FormEvent) {
    event.preventDefault();
    setFormError(null);
    try {
      await invoke("register_application", {
        application: {
          name,
          description: null,
          publisher: null,
          version: null,
          iconRelpath: null,
          architecture,
          installationType: "existing",
          executableRelpath: executable,
          workingDirectoryRelpath: null,
          launchArguments: [],
        },
      });
      setName("");
      setExecutable("");
      onRefresh();
    } catch (caught) {
      setFormError(caught instanceof Error ? caught.message : String(caught));
    }
  }

  async function launchApplication(application: ApplicationRecord) {
    if (application.architecture === "unknown") {
      setFormError("Set the application architecture before launch.");
      return;
    }
    const target = isManagedPrefixApplication(application)
      ? `managed prefix ${application.prefixId}`
      : "existing fixed-prefix parrot-wine32 runtime";
    if (!window.confirm(`Launch ${application.name} through ${target}?`)) {
      return;
    }
    setFormError(null);
    try {
      await invoke<RuntimeOperation>(
        "launch_application",
        { id: application.id, approved: true },
      );
      onOperationsChanged();
    } catch (caught) {
      setFormError(caught instanceof Error ? caught.message : String(caught));
    }
  }

  async function stopApplication(operation: RuntimeOperation) {
    setFormError(null);
    try {
      await invoke("stop_runtime_operation", { operationId: operation.id });
      onOperationsChanged();
    } catch (caught) {
      setFormError(caught instanceof Error ? caught.message : String(caught));
    }
  }

  async function uninstallApplication(application: ApplicationRecord) {
    if (!window.confirm(
      `Open Wine's uninstaller for ${application.name} in managed prefix ${application.prefixId}? This may modify the prefix.`,
    )) {
      return;
    }
    setFormError(null);
    try {
      await invoke<RuntimeOperation>("uninstall_application", {
        id: application.id,
        confirmed: true,
      });
      onOperationsChanged();
    } catch (caught) {
      setFormError(caught instanceof Error ? caught.message : String(caught));
    }
  }

  async function approveApplication(application: ApplicationRecord) {
    if (!window.confirm(
      `Approve ${application.name} for launch from its validated managed executable path? The runtime will disable networking.`,
    )) {
      return;
    }
    setFormError(null);
    try {
      await invoke("approve_application", { id: application.id, approved: true });
      onRefresh();
    } catch (caught) {
      setFormError(caught instanceof Error ? caught.message : String(caught));
    }
  }

  return (
    <>
      <section className="panel">
        <div className="panel-heading">
          <div><span className="eyebrow">REGISTRY</span><h2>Register existing application</h2></div>
        </div>
        <form className="density-options" onSubmit={registerApplication}>
          <label className="field-row">
            <strong>Display name</strong>
            <input value={name} onChange={(event) => setName(event.target.value)} required maxLength={128} />
          </label>
          <label className="field-row">
            <strong>Relative executable path</strong>
            <input
              value={executable}
              onChange={(event) => setExecutable(event.target.value)}
              placeholder="apps/example.exe"
              required
              maxLength={4096}
            />
          </label>
          <label className="field-row">
            <strong>Architecture</strong>
            <select value={architecture} onChange={(event) => setArchitecture(event.target.value as typeof architecture)}>
              <option value="unknown">Unknown</option>
              <option value="win32">32-bit</option>
              <option value="win64">64-bit</option>
            </select>
          </label>
          {formError && <p className="error-text" role="alert">{formError}</p>}
          <button className="button button-primary" type="submit">Register application</button>
        </form>
      </section>
      <section className="panel">
        <div className="panel-heading">
          <div><span className="eyebrow">LOCAL LIBRARY</span><h2>Applications</h2></div>
          <button className="icon-button" type="button" onClick={onRefresh} aria-label="Refresh applications" disabled={loading}>
            <Icon name="refresh" size={16} />
          </button>
        </div>
        {discoveryReport && (
          <div className="discovery-summary" role="status">
            <p>
              Read-only scan completed {new Date(discoveryReport.completedAt).toLocaleString()}:
              {" "}{discoveryReport.scannedPrefixes} prefix(es), {discoveryReport.discovered} matched record(s),
              {" "}{discoveryReport.needsReview} needing review, {discoveryReport.markedMissing} marked missing.
            </p>
            {discoveryReport.warnings.map((warning, index) => <p className="error-text" key={`${warning}-${index}`}>{warning}</p>)}
          </div>
        )}
        {error && <p className="error-text" role="alert">{error}</p>}
        {loading ? (
          <p className="panel-description">Scanning local applications…</p>
        ) : applications.length === 0 ? (
          <div className="empty-state"><span className="empty-icon"><Icon name="apps" size={20} /></span><div><strong>No applications registered</strong><p>Register an existing portable Windows application above.</p></div></div>
        ) : (
          <div className="application-list">
            {applications.map((application) => (
              <article className="application-row" key={application.id}>
                <span className="empty-icon"><Icon name="apps" size={18} /></span>
                <div>
                  <strong>{application.name}</strong>
                  <p>
                    {application.publisher ?? "Publisher unknown"} ·
                    {" "}{application.architecture === "unknown" ? "Architecture unknown" : application.architecture} ·
                    {" "}{application.discoveryState === "needs-review"
                      ? "Needs review"
                      : application.discoveryState === "missing"
                        ? "Not found in last complete scan"
                        : application.discoverySource}
                  </p>
                </div>
                <div className="application-actions">
                  <span className="quiet-label">{application.compatibilityStatus}</span>
                  {operations
                    .filter((operation) => operation.applicationId === application.id)
                    .slice(0, 1)
                    .map((operation) => (
                      <span className="quiet-label" key={operation.id}>
                        {operation.kind}: {operation.state}
                      </span>
                    ))}
                  {application.discoveryState === "needs-review"
                    && canReviewApplication(application)
                    && application.architecture !== "unknown" && (
                      <button className="button" type="button" onClick={() => void approveApplication(application)}>
                        Review &amp; approve
                      </button>
                    )}
                  <button
                    className="button"
                    type="button"
                    disabled={
                      application.architecture === "unknown"
                      || application.discoveryState !== "registered"
                      || !canLaunchApplication(application)
                      || operations.some((operation) =>
                        operation.applicationId === application.id && operation.state === "stopping",
                      )
                    }
                    onClick={() => {
                      const active = operations.find((operation) =>
                        operation.applicationId === application.id
                        && ["starting", "running", "stopping"].includes(operation.state),
                      );
                      if (active) {
                        void stopApplication(active);
                      } else {
                        void launchApplication(application);
                      }
                    }}
                  >
                    {operations.some((operation) =>
                      operation.applicationId === application.id
                      && operation.state === "stopping",
                    ) ? "Stopping…" : operations.some((operation) =>
                      operation.applicationId === application.id
                      && ["starting", "running"].includes(operation.state),
                    ) ? "Stop" : "Launch"}
                  </button>
                  {isManagedPrefixApplication(application) && (
                    <button
                      className="button"
                      type="button"
                      disabled={application.discoveryState !== "registered"
                        || operations.some((operation) =>
                          operation.prefixId === application.prefixId
                          && ["starting", "running", "stopping"].includes(operation.state),
                        )}
                      onClick={() => void uninstallApplication(application)}
                    >
                      Uninstall…
                    </button>
                  )}
                </div>
                <PermissionControls
                  application={application}
                  onUpdated={onRefresh}
                  onError={setFormError}
                />
                {operations
                  .filter((operation) => operation.applicationId === application.id)
                  .slice(0, 1)
                  .map((operation) => operation.errorSummary && (
                    <p className="error-text" role="status" key={`${operation.id}-error`}>
                      {operation.errorSummary}
                    </p>
                  ))}
              </article>
            ))}
          </div>
        )}
        {externalDiscovery && <ExternalWineApplications report={externalDiscovery} />}
      </section>
    </>
  );
}

function InstallationManager({
  runtime,
  onInstalled,
}: {
  runtime: RuntimeStatus | null;
  onInstalled: () => void;
}) {
  const [prefixes, setPrefixes] = useState<ManagedPrefix[]>([]);
  const [architecture, setArchitecture] = useState<"win32" | "win64">("win64");
  const [path, setPath] = useState("");
  const [prefixId, setPrefixId] = useState("");
  const [inspection, setInspection] = useState<InstallerInspection | null>(null);
  const [operation, setOperation] = useState<InstallationOperation | null>(null);
  const [operationHistory, setOperationHistory] = useState<InstallationOperation[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  async function refreshPrefixes() {
    if (!isTauri()) return;
    try {
      const result = await invoke<ManagedPrefix[]>("list_managed_prefixes");
      setPrefixes(result);
      if (!result.some((prefix) => prefix.id === prefixId && prefix.state === "ready")) {
        setPrefixId(result.find((prefix) => prefix.state === "ready")?.id ?? "");
      }
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    }
  }

  async function refreshOperationHistory() {
    if (!isTauri()) return;
    try {
      setOperationHistory(await invoke<InstallationOperation[]>("list_installations"));
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    }
  }

  useEffect(() => {
    void refreshPrefixes();
    void refreshOperationHistory();
  }, []);

  async function createPrefix() {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const prefix = await invoke<ManagedPrefix>("create_managed_prefix", { architecture });
      setPrefixes((current) => [prefix, ...current]);
      setPrefixId(prefix.id);
      setNotice(`${prefix.architecture} managed prefix is ready.`);
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
      await refreshPrefixes();
    } finally {
      setBusy(false);
    }
  }

  async function inspect(event: FormEvent) {
    event.preventDefault();
    setBusy(true);
    setError(null);
    setNotice(null);
    setInspection(null);
    setOperation(null);
    try {
      const result = await invoke<InstallerInspection>("inspect_installer", { path });
      setInspection(result);
      setNotice("Installer inspected locally. Its digest identifies the selected file; it does not verify publisher authenticity.");
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(false);
    }
  }

  async function chooseInstaller() {
    setError(null);
    try {
      const selected = await open({
        multiple: false,
        filters: [{ name: "Windows installers", extensions: ["exe", "msi"] }],
      });
      if (typeof selected === "string") {
        setPath(selected);
        setInspection(null);
        setOperation(null);
      }
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    }
  }

  async function install() {
    if (!inspection || !prefixId) return;
    setBusy(true);
    setError(null);
    setNotice(null);
    let preparedOperationId: string | null = null;
    try {
      const plan = await invoke<InstallationOperation>("prepare_installation", {
        path: inspection.canonicalPath,
        prefixId,
      });
      preparedOperationId = plan.id;
      const prefix = prefixes.find((item) => item.id === prefixId);
      const confirmed = window.confirm(
        `Install ${plan.installerName} (${plan.installerType.toUpperCase()}, ${plan.installerSize} bytes)?\n\n` +
          `SHA-256: ${plan.installerSha256}\n` +
          `Architecture: ${plan.architecture}\n` +
          `Target prefix: ${plan.prefixId} (${prefix?.relativePath ?? "managed prefix"})\n` +
          `Runtime: ${plan.runtimeIdentity}\n\n` +
          "The installer will run in this prefix only. Network access is disabled, the shared exchange mount is disabled, and the original installer is retained. The installer may still modify this prefix.",
      );
      if (!confirmed) {
        const discarded = await invoke<InstallationOperation>("discard_installation_plan", {
          operationId: plan.id,
        });
        setOperation(discarded);
        await refreshOperationHistory();
        setNotice("Installation was not started; no installer was executed.");
        return;
      }
      setOperation({ ...plan, state: "running" });
      const result = await invoke<InstallationOperation>("run_installation", {
        operationId: plan.id,
      });
      setOperation(result);
      await refreshOperationHistory();
      setNotice(
        result.state === "succeeded"
          ? "Installer completed. Refresh applications to review discovered executables."
          : `Installation ended in state: ${result.state}.`,
      );
      if (result.errorSummary) setError(result.errorSummary);
      onInstalled();
      await refreshPrefixes();
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
      if (preparedOperationId) {
        try {
          setOperation(await invoke<InstallationOperation>("get_installation", {
            operationId: preparedOperationId,
          }));
        } catch (refreshError) {
          setError(`${caught instanceof Error ? caught.message : String(caught)}; could not refresh operation: ${refreshError instanceof Error ? refreshError.message : String(refreshError)}`);
        }
      }
    } finally {
      setBusy(false);
    }
  }

  async function cancel() {
    if (!operation) return;
    setError(null);
    try {
      const result = await invoke<InstallationOperation>("cancel_installation", {
        operationId: operation.id,
      });
      setOperation(result);
      await refreshOperationHistory();
      setNotice(`Cancellation ended in state: ${result.state}. The prefix may require recovery.`);
      await refreshPrefixes();
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
      try {
        setOperation(await invoke<InstallationOperation>("get_installation", {
          operationId: operation.id,
        }));
      } catch (refreshError) {
        setError(`${caught instanceof Error ? caught.message : String(caught)}; could not refresh operation: ${refreshError instanceof Error ? refreshError.message : String(refreshError)}`);
      }
    }
  }

  async function discardPlan() {
    if (!operation) return;
    setError(null);
    try {
      const result = await invoke<InstallationOperation>("discard_installation_plan", {
        operationId: operation.id,
      });
      setOperation(result);
      await refreshOperationHistory();
      setNotice("Pending plan discarded; no installer was executed.");
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    }
  }

  const readyPrefixes = prefixes.filter((prefix) => prefix.state === "ready");
  const runtimeReady = runtime?.status === "compatible";

  return (
    <div className="settings-layout">
      <section className="panel">
        <div className="panel-heading">
          <div><span className="eyebrow">PREFIX ISOLATION</span><h2>Managed prefixes</h2></div>
          <button className="icon-button" type="button" onClick={() => void refreshPrefixes()} aria-label="Refresh managed prefixes">
            <Icon name="refresh" size={16} />
          </button>
        </div>
        <p className="panel-description">
          Each installer targets one separate prefix. Existing shared prefixes are never selected or modified by this workflow.
        </p>
        <div className="field-row">
          <label htmlFor="new-prefix-architecture"><strong>New prefix architecture</strong></label>
          <select
            id="new-prefix-architecture"
            value={architecture}
            onChange={(event) => setArchitecture(event.target.value as typeof architecture)}
            disabled={busy}
          >
            <option value="win32">32-bit</option>
            <option value="win64">64-bit</option>
          </select>
          <button className="button" type="button" onClick={() => void createPrefix()} disabled={!runtimeReady || busy || !isTauri()}>
            Create isolated prefix
          </button>
        </div>
        {prefixes.length > 0 && (
          <ul className="prefix-list">
            {prefixes.map((prefix) => (
              <li key={prefix.id}>
                <span><strong>{prefix.architecture}</strong> · {prefix.id}</span>
                <span className={`quiet-label${prefix.state === "ready" ? "" : " warning"}`}>{prefix.state}</span>
              </li>
            ))}
          </ul>
        )}
      </section>

      <section className="panel">
        <div className="panel-heading">
          <div><span className="eyebrow">LOCAL INSTALLER</span><h2>Inspect and install</h2></div>
        </div>
        <form className="density-options" onSubmit={inspect}>
          <button className="button" type="button" onClick={() => void chooseInstaller()} disabled={!isTauri() || busy}>
            Choose installer file…
          </button>
          <label className="field-row" htmlFor="installer-path">
            <strong>Absolute path to a local .exe or .msi</strong>
            <input
              id="installer-path"
              value={path}
              onChange={(event) => {
                setPath(event.target.value);
                setInspection(null);
              }}
              placeholder="/home/user/Downloads/setup.exe"
              required
              maxLength={4096}
              disabled={busy}
            />
          </label>
          <label className="field-row" htmlFor="installer-prefix">
            <strong>Isolated target prefix</strong>
            <select
              id="installer-prefix"
              value={prefixId}
              onChange={(event) => setPrefixId(event.target.value)}
              required
              disabled={busy || readyPrefixes.length === 0}
            >
              <option value="" disabled>Select a ready managed prefix</option>
              {readyPrefixes.map((prefix) => (
                <option key={prefix.id} value={prefix.id}>
                  {prefix.architecture} · {prefix.id}
                </option>
              ))}
            </select>
          </label>
          <button className="button" type="submit" disabled={!isTauri() || busy}>
            Inspect installer
          </button>
        </form>
        {inspection && (
          <div className="inspection-card">
            <strong>{inspection.fileName} · {inspection.installerType.toUpperCase()}</strong>
            <p>{inspection.sizeBytes.toLocaleString()} bytes</p>
            <code>SHA-256: {inspection.sha256}</code>
            <p className="subtle-note">A matching digest is a file identity, not evidence that the publisher or installer is trustworthy.</p>
            <button className="button button-primary" type="button" onClick={() => void install()} disabled={busy || !prefixId || !runtimeReady}>
              Review plan and install
            </button>
          </div>
        )}
        {operation && (
          <div className="inspection-card" role="status" aria-live="polite">
            <strong>Operation {operation.state}</strong>
            <p>{operation.id}</p>
            {operation.outputSummary && <pre>{operation.outputSummary}</pre>}
            {operation.state === "running" && (
              <button className="button" type="button" onClick={() => void cancel()}>Cancel installation</button>
            )}
            {operation.state === "awaiting-confirmation" && (
              <button className="button" type="button" onClick={() => void discardPlan()}>Discard pending plan</button>
            )}
          </div>
        )}
        <div className="operation-history">
          <div className="panel-heading">
            <div><span className="eyebrow">HISTORY</span><h3>Recent installations</h3></div>
            <button className="icon-button" type="button" onClick={() => void refreshOperationHistory()} aria-label="Refresh installation history">
              <Icon name="refresh" size={16} />
            </button>
          </div>
          {operationHistory.length === 0 ? (
            <p className="panel-description">No installation operations recorded.</p>
          ) : (
            <ul className="prefix-list">
              {operationHistory.map((item) => (
                <li key={item.id}>
                  <span>
                    <strong>{item.installerName}</strong> · {item.architecture} · {item.id}
                    {item.errorSummary && <small className="error-text">{item.errorSummary}</small>}
                  </span>
                  <span className={`quiet-label${["recovery-required", "needs-review", "failed", "timed-out"].includes(item.state) ? " warning" : ""}`}>
                    {item.state}
                  </span>
                </li>
              ))}
            </ul>
          )}
        </div>
        {notice && <p className="success-text" role="status">{notice}</p>}
        {error && <p className="error-text" role="alert">{error}</p>}
        {!runtimeReady && <p className="error-text">A compatible local runtime is required before creating prefixes or preparing installation.</p>}
        {!isTauri() && <p className="panel-description">Open the native desktop app to inspect local installer files.</p>}
      </section>
    </div>
  );
}

function RuntimeManager({
  runtime,
  onRefresh,
}: {
  runtime: RuntimeStatus | null;
  onRefresh: () => void;
}) {
  const [prefixes, setPrefixes] = useState<ManagedPrefix[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);

  async function refresh() {
    if (!isTauri()) return;
    setLoading(true);
    setError(null);
    try {
      setPrefixes(await invoke<ManagedPrefix[]>("list_managed_prefixes"));
      onRefresh();
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    void refresh();
  }, []);

  return (
    <div className="settings-layout">
      <RuntimeCard runtime={runtime} loading={loading} error={error} onRefresh={() => void refresh()} />
      <section className="panel">
        <div className="panel-heading">
          <div><span className="eyebrow">PREFIXES</span><h2>Managed prefixes</h2></div>
          <button className="icon-button" type="button" onClick={() => void refresh()} aria-label="Refresh managed prefixes" disabled={loading}>
            <Icon name="refresh" size={16} />
          </button>
        </div>
        {loading ? (
          <p className="panel-description">Loading managed prefixes…</p>
        ) : prefixes.length === 0 ? (
          <div className="empty-state"><span className="empty-icon"><Icon name="layers" size={18} /></span><div><strong>No managed prefixes</strong><p>Create an isolated prefix from Install application.</p></div></div>
        ) : (
          <ul className="prefix-list">
            {prefixes.map((prefix) => (
              <li key={prefix.id}>
                <span><strong>{prefix.architecture}</strong> · {prefix.relativePath}<br /><small>{prefix.id}</small></span>
                <span className={`quiet-label${prefix.state === "ready" ? "" : " warning"}`}>{prefix.state}</span>
              </li>
            ))}
          </ul>
        )}
        {error && <p className="error-text" role="alert">{error}</p>}
      </section>
    </div>
  );
}

function BackupManager() {
  const [backups, setBackups] = useState<PrefixBackup[]>([]);
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  async function refresh() {
    if (!isTauri()) return;
    setLoading(true);
    setError(null);
    try {
      setBackups(await invoke<PrefixBackup[]>("list_prefix_backups"));
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    void refresh();
  }, []);

  async function createBackup() {
    if (!window.confirm("Create a SHA-256 checksummed backup of both fixed shared Wine prefixes?")) return;
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const backup = await invoke<PrefixBackup>("create_prefix_backup");
      setNotice(`Backup created: ${backup.name}`);
      await refresh();
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(false);
    }
  }

  async function restoreBackup(backup: PrefixBackup) {
    if (!window.confirm(
      `Restore ${backup.name}?\n\nExisting win32 and win64 prefixes will be replaced after explicit runtime verification. A recovery backup will be created automatically when replacement is possible.`,
    )) return;
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const result = await invoke<string>("restore_prefix_backup", {
        archivePath: backup.path,
        confirmed: true,
      });
      setNotice(result || "Prefixes restored.");
      await refresh();
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="settings-layout">
      <section className="panel">
        <div className="panel-heading">
          <div><span className="eyebrow">PREFIX BACKUP</span><h2>Create backup</h2></div>
        </div>
        <p className="panel-description">Creates a private, checksummed archive of the fixed win32 and win64 shared prefixes. Managed-prefix data is not included unless it is already stored under those prefix roots.</p>
        <button className="button button-primary" type="button" onClick={() => void createBackup()} disabled={!isTauri() || busy}>
          Create backup
        </button>
      </section>
      <section className="panel">
        <div className="panel-heading">
          <div><span className="eyebrow">RECOVERY</span><h2>Available backups</h2></div>
          <button className="icon-button" type="button" onClick={() => void refresh()} aria-label="Refresh backups" disabled={loading || busy}>
            <Icon name="refresh" size={16} />
          </button>
        </div>
        {loading ? (
          <p className="panel-description">Loading backups…</p>
        ) : backups.length === 0 ? (
          <div className="empty-state"><span className="empty-icon"><Icon name="backup" size={18} /></span><div><strong>No backups found</strong><p>Create a backup before changing or replacing prefixes.</p></div></div>
        ) : (
          <ul className="prefix-list">
            {backups.map((backup) => (
              <li key={backup.path}>
                <span><strong>{backup.name}</strong><br /><small>{backup.sizeBytes.toLocaleString()} bytes · SHA-256 {backup.sha256 ?? "sidecar missing"}</small></span>
                <button className="button" type="button" onClick={() => void restoreBackup(backup)} disabled={busy}>Restore…</button>
              </li>
            ))}
          </ul>
        )}
        {notice && <p className="success-text" role="status">{notice}</p>}
        {error && <p className="error-text" role="alert">{error}</p>}
        {!isTauri() && <p className="panel-description">Open the native desktop app to manage prefix backups.</p>}
      </section>
    </div>
  );
}

function DiagnosticsManager() {
  const [report, setReport] = useState<DiagnosticReport | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);

  async function refresh() {
    if (!isTauri()) return;
    setLoading(true);
    setError(null);
    try {
      setReport(await invoke<DiagnosticReport>("get_diagnostic_report"));
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    void refresh();
  }, []);

  return (
    <div className="settings-layout">
      <section className="panel">
        <div className="panel-heading">
          <div><span className="eyebrow">SYSTEM SNAPSHOT</span><h2>Diagnostics</h2></div>
          <button className="icon-button" type="button" onClick={() => void refresh()} aria-label="Refresh diagnostics" disabled={loading}>
            <Icon name="refresh" size={16} />
          </button>
        </div>
        {loading && <p className="panel-description">Collecting a read-only snapshot…</p>}
        {!loading && report && (
          <ul className="prefix-list">
            <li><span><strong>Generated</strong></span><span className="quiet-label">{new Date(Number(report.generatedAt) * 1000).toLocaleString()}</span></li>
            <li><span><strong>Runtime</strong></span><span className="quiet-label">{report.runtimeStatus.status}</span></li>
            <li><span><strong>Applications</strong></span><span className="quiet-label">{report.applicationCount}</span></li>
            <li><span><strong>Managed prefixes</strong></span><span className="quiet-label">{report.managedPrefixCount}</span></li>
            <li><span><strong>Runtime operations</strong></span><span className="quiet-label">{report.runtimeOperationCount}</span></li>
            <li><span><strong>Installation operations</strong></span><span className="quiet-label">{report.installationCount}</span></li>
            <li><span><strong>Image</strong></span><span className="quiet-label">{report.runtimeStatus.image}</span></li>
          </ul>
        )}
        {!isTauri() && <p className="panel-description">Open the native desktop app to collect local diagnostics.</p>}
        {error && <p className="error-text" role="alert">{error}</p>}
      </section>
    </div>
  );
}

function LocalCatalogue({ applications }: { applications: ApplicationRecord[] }) {
  const [search, setSearch] = useState("");
  const query = search.trim().toLowerCase();
  const entries = applications.filter((application) =>
    !query
    || application.name.toLowerCase().includes(query)
    || (application.publisher ?? "").toLowerCase().includes(query)
    || (application.version ?? "").toLowerCase().includes(query),
  );

  return (
    <section className="panel">
      <div className="panel-heading">
        <div><span className="eyebrow">OFFLINE METADATA</span><h2>Local catalogue</h2></div>
        <span className="quiet-label">{entries.length} {entries.length === 1 ? "entry" : "entries"}</span>
      </div>
      <label className="field-row" htmlFor="catalogue-search">
        <strong>Search local applications</strong>
        <input
          id="catalogue-search"
          value={search}
          onChange={(event) => setSearch(event.target.value)}
          placeholder="Name, publisher, or version"
          maxLength={128}
        />
      </label>
      {entries.length === 0 ? (
        <div className="empty-state">
          <span className="empty-icon"><Icon name="backup" size={18} /></span>
          <div><strong>No matching catalogue entries</strong><p>Register or discover applications to build this offline metadata catalogue.</p></div>
        </div>
      ) : (
        <div className="application-list">
          {entries.map((application) => (
            <article className="application-row" key={application.id}>
              <span className="empty-icon"><Icon name="apps" size={18} /></span>
              <div>
                <strong>{application.name}</strong>
                <p>{application.publisher ?? "Publisher unknown"} · {application.version ?? "Version unknown"}</p>
              </div>
              <span className="quiet-label">{application.architecture === "unknown" ? "Architecture unknown" : application.architecture}</span>
              <span className={`quiet-label${application.discoveryState === "needs-review" ? " warning" : ""}`}>{application.discoveryState}</span>
            </article>
          ))}
        </div>
      )}
    </section>
  );
}

function App() {
  const [density, setDensity] = useState<Density>(() => getStoredDensity());
  const [page, setPage] = useState<PageId>("overview");
  const [runtime, setRuntime] = useState<RuntimeStatus | null>(null);
  const [runtimeLoading, setRuntimeLoading] = useState(true);
  const [runtimeError, setRuntimeError] = useState<string | null>(null);
  const [applications, setApplications] = useState<ApplicationRecord[]>([]);
  const [runtimeOperations, setRuntimeOperations] = useState<RuntimeOperation[]>([]);
  const [applicationsLoading, setApplicationsLoading] = useState(false);
  const [applicationsError, setApplicationsError] = useState<string | null>(null);
  const [runtimeOperationsError, setRuntimeOperationsError] = useState<string | null>(null);
  const [discoveryReport, setDiscoveryReport] = useState<DiscoveryReport | null>(null);
  const [externalDiscovery, setExternalDiscovery] = useState<ExternalWineDiscoveryReport | null>(null);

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

  async function refreshApplications() {
    if (!isTauri()) {
      setApplications([]);
      setExternalDiscovery(null);
      setApplicationsLoading(false);
      return;
    }
    setApplicationsLoading(true);
    setApplicationsError(null);
    setDiscoveryReport(null);
    const errors: string[] = [];
    try {
      setDiscoveryReport(await invoke<DiscoveryReport>("discover_applications"));
    } catch (caught) {
      errors.push(`Application discovery failed: ${caught instanceof Error ? caught.message : String(caught)}`);
    }
    try {
      setApplications(await invoke<ApplicationRecord[]>("list_applications", { search: null }));
    } catch (caught) {
      errors.push(`Could not load applications: ${caught instanceof Error ? caught.message : String(caught)}`);
    } finally {
      try {
        setExternalDiscovery(
          await invoke<ExternalWineDiscoveryReport>("list_external_wine_applications"),
        );
      } catch (caught) {
        errors.push(`Could not scan Flatpak Wine prefixes: ${caught instanceof Error ? caught.message : String(caught)}`);
      }
      setApplicationsError(errors.length > 0 ? errors.join("\n") : null);
      setApplicationsLoading(false);
    }
  }

  useEffect(() => {
    void refreshApplications();
  }, []);

  async function refreshRuntimeOperations() {
    if (!isTauri()) return;
    try {
      setRuntimeOperations(await invoke<RuntimeOperation[]>("list_runtime_operations"));
      setRuntimeOperationsError(null);
    } catch (caught) {
      setRuntimeOperationsError(
        `Could not load runtime operations: ${caught instanceof Error ? caught.message : String(caught)}`,
      );
    }
  }

  useEffect(() => {
    void refreshRuntimeOperations();
    const timer = window.setInterval(() => void refreshRuntimeOperations(), 1500);
    return () => window.clearInterval(timer);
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
  const applicationPageError = [applicationsError, runtimeOperationsError]
    .filter(Boolean)
    .join("\n") || null;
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
                  aria-label="Install application"
                >
                  <Icon name="plus" size={16} /> Install application
                </button>
              </section>

              <section className="stat-grid" aria-label="Workspace summary">
                <article className="stat-card">
                  <div className="stat-label"><span>APPLICATIONS</span><span className="stat-icon blue"><Icon name="apps" size={16} /></span></div>
                  <div className="stat-value">{applications.length + (externalDiscovery?.applications.length ?? 0)}</div>
                  <p>{applicationsLoading ? "Checking local library" : "Managed and external discoveries"}</p>
                </article>
                <article className="stat-card">
                  <div className="stat-label"><span>RUNNING NOW</span><span className="stat-icon green"><Icon name="activity" size={16} /></span></div>
                  <div className="stat-value">{runtimeOperations.filter((operation) => ["starting", "running", "stopping"].includes(operation.state)).length}</div>
                  <p>{runtimeOperations.some((operation) => ["starting", "running", "stopping"].includes(operation.state)) ? "Active runtime operations" : "No active runtime operations"}</p>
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
                  {applications.length === 0 && !externalDiscovery?.applications.length ? (
                    <div className="empty-state">
                      <span className="empty-icon"><Icon name="apps" size={20} /></span>
                      <div><strong>Your library is ready</strong><p>Register existing applications from My Applications.</p></div>
                    </div>
                  ) : (
                    <div className="application-list">
                      {applications.slice(0, 3).map((application) => (
                        <article className="application-row" key={application.id}>
                          <span className="empty-icon"><Icon name="apps" size={18} /></span>
                          <div><strong>{application.name}</strong><p>{application.architecture} · {application.discoveryState}</p></div>
                        </article>
                      ))}
                      {externalDiscovery?.applications.slice(0, 3).map((application) => (
                        <article className="application-row" key={application.id}>
                          <span className="empty-icon"><Icon name="apps" size={18} /></span>
                          <div><strong>{application.name}</strong><p>{application.prefixName} · external read-only discovery</p></div>
                        </article>
                      ))}
                    </div>
                  )}
                </section>

                <section className="panel operations-panel" aria-labelledby="operations-heading">
                  <div className="panel-heading">
                    <div><span className="eyebrow">ACTIVITY</span><h2 id="operations-heading">Recent operations</h2></div>
                    <span className="quiet-label">LAST 7 DAYS</span>
                  </div>
                  {runtimeOperations.length === 0 ? (
                    <div className="empty-state compact-empty">
                      <span className="empty-icon"><Icon name="activity" size={18} /></span>
                      <div><strong>No recent operations</strong><p>Launch or uninstall history will appear here.</p></div>
                    </div>
                  ) : (
                    <ul className="prefix-list compact-empty">
                      {runtimeOperations.slice(0, 5).map((operation) => (
                        <li key={operation.id}>
                          <span><strong>{operation.kind}</strong><br /><small>{operation.id}</small></span>
                          <span className={`quiet-label${["failed", "needs-review", "recovery-required"].includes(operation.state) ? " warning" : ""}`}>{operation.state}</span>
                        </li>
                      ))}
                    </ul>
                  )}
                </section>
              </div>

              <footer className="page-footnote">
                <Icon name="alert" size={14} />
                <span>Control Center. Per-app network and clipboard grants are explicit; clipboard uses X11/XWayland.</span>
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
                  <div className="panel-heading"><div><span className="eyebrow">RUNTIME</span><h2>Runtime discovery</h2><p className="panel-description">The runtime probe starts no container. Application scans only read files in the fixed prefixes.</p></div></div>
                  <RuntimeCard runtime={runtime} loading={runtimeLoading} error={runtimeError} onRefresh={() => void refreshRuntime()} />
                </section>
              </div>
            </>
          ) : page === "catalogue" ? (
            <>
              <section className="page-heading">
                <div><span className="eyebrow">CATALOGUE</span><h1>Local catalogue</h1><p>Browse offline application metadata discovered or registered on this installation. Community downloads and executables are not imported.</p></div>
              </section>
              <div className="settings-layout">
                <LocalCatalogue applications={applications} />
              </div>
            </>
          ) : page === "applications" ? (
            <>
              <section className="page-heading">
                <div><span className="eyebrow">APPLICATIONS</span><h1>My Applications</h1><p>Review discovered applications and launch only entries with a validated executable and known architecture.</p></div>
              </section>
              <div className="settings-layout">
                <ApplicationLibrary
                  applications={applications}
                  operations={runtimeOperations}
                  loading={applicationsLoading}
                  error={applicationPageError}
                  discoveryReport={discoveryReport}
                  externalDiscovery={externalDiscovery}
                  onRefresh={() => void refreshApplications()}
                  onOperationsChanged={() => void refreshRuntimeOperations()}
                />
              </div>
            </>
          ) : page === "security" ? (
            <>
              <section className="page-heading">
                <div><span className="eyebrow">SECURITY</span><h1>Security &amp; permissions</h1><p>Network and clipboard start denied. GUI display is allowed by default; clipboard uses the broader X11/XWayland trust boundary.</p></div>
              </section>
              <section className="panel">
                {applications.length === 0 ? (
                  <div className="empty-state"><span className="empty-icon"><Icon name="shield" size={18} /></span><div><strong>No applications to configure</strong><p>Register or discover applications in My Applications first.</p></div></div>
                ) : (
                  <div className="application-list">
                    {applications.map((application) => (
                      <article className="application-row" key={application.id}>
                        <span className="empty-icon"><Icon name="apps" size={18} /></span>
                        <div>
                          <strong>{application.name}</strong>
                          <p>{application.discoveryState === "registered" ? "Permission changes apply to future launches." : "Register and approve this application before changing permissions."}</p>
                        </div>
                        <PermissionControls
                          application={application}
                          onUpdated={() => void refreshApplications()}
                          onError={setApplicationsError}
                        />
                      </article>
                    ))}
                  </div>
                )}
                {applicationPageError && <p className="error-text" role="alert">{applicationPageError}</p>}
              </section>
            </>
          ) : page === "install" ? (
            <>
              <section className="page-heading">
                <div><span className="eyebrow">INSTALLATION</span><h1>Install application</h1><p>Inspect a local installer, review the exact target and runtime policy, then confirm execution.</p></div>
              </section>
              <InstallationManager runtime={runtime} onInstalled={() => void refreshApplications()} />
            </>
          ) : page === "runtimes" ? (
            <>
              <section className="page-heading">
                <div><span className="eyebrow">RUNTIME</span><h1>Runtimes &amp; prefixes</h1><p>Review local runtime identity and managed-prefix state. Prefix creation remains in the installer workflow.</p></div>
              </section>
              <RuntimeManager runtime={runtime} onRefresh={() => void refreshRuntime()} />
            </>
          ) : page === "backups" ? (
            <>
              <section className="page-heading">
                <div><span className="eyebrow">RECOVERY</span><h1>Backups &amp; recovery</h1><p>Create and restore checksummed backups of the fixed shared Wine prefixes with explicit confirmation.</p></div>
              </section>
              <BackupManager />
            </>
          ) : page === "diagnostics" ? (
            <>
              <section className="page-heading">
                <div><span className="eyebrow">SYSTEM</span><h1>Diagnostics &amp; logs</h1><p>Read-only local state snapshot for troubleshooting; no container or application is started.</p></div>
              </section>
              <DiagnosticsManager />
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
