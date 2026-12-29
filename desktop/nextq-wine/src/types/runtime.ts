export type RuntimeStatusCode =
  | "compatible"
  | "image-missing"
  | "podman-unavailable"
  | "not-rootless"
  | "incompatible"
  | "probe-failed";

export interface RuntimeStatus {
  status: RuntimeStatusCode;
  title: string;
  detail: string;
  image: string;
  podmanVersion: string | null;
  wineVersion: string | null;
  rootless: boolean | null;
}

export type ApplicationArchitecture = "win32" | "win64" | "unknown";
export type InstallationType = "portable" | "existing";

export interface ApplicationRecord {
  id: string;
  name: string;
  description: string | null;
  publisher: string | null;
  version: string | null;
  iconRelpath: string | null;
  architecture: ApplicationArchitecture;
  installationType: InstallationType;
  discoverySource: "user" | "prefix-registry" | "start-menu" | "managed-apps";
  discoveryState: "discovered" | "registered" | "missing" | "needs-review" | "unsupported";
  prefixId: string | null;
  runtimeVersionId: string | null;
  executableRelpath: string;
  workingDirectoryRelpath: string | null;
  launchArguments: string[];
  networkAllowed: boolean;
  clipboardAllowed: boolean;
  displayAllowed: boolean;
  installationStatus: string;
  compatibilityStatus: string;
  createdAt: string;
  updatedAt: string;
  firstSeenAt: string;
  lastSeenAt: string;
}

export interface RuntimeOperation {
  id: string;
  kind: "launch" | "uninstall";
  applicationId: string | null;
  prefixId: string | null;
  architecture: ApplicationArchitecture;
  state: "starting" | "running" | "stopping" | "stopped" | "exited" | "failed" | "needs-review" | "recovery-required";
  createdAt: string;
  startedAt: string | null;
  finishedAt: string | null;
  exitStatus: number | null;
  outputSummary: string;
  errorSummary: string | null;
}

export interface DiscoveryReport {
  scannedPrefixes: number;
  discovered: number;
  needsReview: number;
  markedMissing: number;
  warnings: string[];
  completedAt: string;
}

export interface ExternalWineApplication {
  id: string;
  name: string;
  publisher: string | null;
  version: string | null;
  architecture: ApplicationArchitecture;
  prefixName: string;
}

export interface ExternalWineDiscoveryReport {
  scannedPrefixes: number;
  applications: ExternalWineApplication[];
  warnings: string[];
}

export interface ManagedPrefix {
  id: string;
  relativePath: string;
  architecture: ApplicationArchitecture;
  wineVersion: string;
  ownerUid: number;
  state: string;
  createdAt: string;
  updatedAt: string;
  lastVerifiedAt: string | null;
}

export interface InstallerInspection {
  canonicalPath: string;
  fileName: string;
  installerType: "exe" | "msi";
  sizeBytes: number;
  sha256: string;
}

export interface InstallationOperation {
  id: string;
  prefixId: string;
  installerPath: string;
  installerName: string;
  installerType: "exe" | "msi";
  installerSize: number;
  installerSha256: string;
  architecture: ApplicationArchitecture;
  runtimeIdentity: string;
  state: string;
  createdAt: string;
  startedAt: string | null;
  finishedAt: string | null;
  exitStatus: number | null;
  outputSummary: string;
  errorSummary: string | null;
}

export interface PrefixBackup {
  name: string;
  path: string;
  sizeBytes: number;
  sha256: string | null;
  createdAt: string;
}

export interface DiagnosticReport {
  generatedAt: string;
  runtimeStatus: RuntimeStatus;
  applicationCount: number;
  managedPrefixCount: number;
  runtimeOperationCount: number;
  installationCount: number;
}
