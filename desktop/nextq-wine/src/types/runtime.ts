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
