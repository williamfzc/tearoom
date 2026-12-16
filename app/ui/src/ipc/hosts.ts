/**
 * Desktop multi-host connection state in the Outside UI layer.
 * Tracks the active deployment target and provides home-qualified key helpers.
 */
import { useSyncExternalStore } from "react";
import type { CommandResult } from "./commands";

export type HostSummary = CommandResult["host_pair"];
export type HostHealth = CommandResult["host_check"];
export type HostKey = string;
export type HostStatus = "online" | "loading" | "offline" | "revoked" | "mismatch";

export const LOCAL_HOST_KEY: HostKey = "local";
export const LOCAL_HOST_LABEL = "Local";

export type ActiveHost =
  | { readonly kind: "local" }
  | { readonly kind: "remote"; readonly workspaceId: string; readonly label: string; readonly origin: string };

const LOCAL_HOST: ActiveHost = { kind: "local" };

let activeHost: ActiveHost = LOCAL_HOST;
const hostListeners = new Set<() => void>();
const registryListeners = new Set<() => void>();
const removedListeners = new Set<(workspaceId: string) => void>();

export function getActiveHost(): ActiveHost {
  return activeHost;
}

export function activeHostKey(host: ActiveHost = activeHost): HostKey {
  return host.kind === "remote" ? host.workspaceId : LOCAL_HOST_KEY;
}

export function scopedKey(hostKey: HostKey, id: string): string {
  return `${hostKey}:${id}`;
}

export function setActiveHost(next: ActiveHost): void {
  if (
    activeHost.kind === next.kind &&
    (activeHost.kind === "local" || (next.kind === "remote" && activeHost.workspaceId === next.workspaceId && activeHost.origin === next.origin))
  ) {
    return;
  }
  activeHost = next;
  for (const listener of hostListeners) listener();
}

export function subscribeActiveHost(listener: () => void): () => void {
  hostListeners.add(listener);
  return () => { hostListeners.delete(listener); };
}

export function useActiveHost(): ActiveHost {
  return useSyncExternalStore(subscribeActiveHost, getActiveHost, () => LOCAL_HOST);
}

export function notifyHostRegistryChanged(): void {
  for (const listener of registryListeners) listener();
}

export function subscribeHostRegistry(listener: () => void): () => void {
  registryListeners.add(listener);
  return () => { registryListeners.delete(listener); };
}

export function notifyHostRemoved(workspaceId: string): void {
  for (const listener of removedListeners) listener(workspaceId);
}

export function subscribeHostRemoved(listener: (workspaceId: string) => void): () => void {
  removedListeners.add(listener);
  return () => { removedListeners.delete(listener); };
}
