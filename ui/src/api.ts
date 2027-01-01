import { invoke, convertFileSrc } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";

export interface Shortcut {
  modifiers: number;
  key: number;
}
export interface Preferences {
  transcribeShortcut: Shortcut;
  cleanupShortcut: Shortcut;
  selectionCleanupShortcut: Shortcut;
  cancelShortcut: Shortcut;
  cleanupMode?: "auto" | "cpu" | "gpu";
  shortcutBehavior: string;
  preferredLanguages: string[];
  microphone: string;
  inputChannel: number;
  muteWhileRecording: boolean;
  audioFeedback: boolean;
  outputDevice: string;
  volume: number;
  startHidden: boolean;
  launchOnStartup: boolean;
  showTrayIcon: boolean;
  overlay: string;
  notchTransparency: number;
  overlayPosition: string;
  performanceProfile: "efficiency" | "balanced" | "performance" | "custom";
  unloadMinutes: number;
  pasteMethod: string;
  clipboardHandling: string;
  autoSubmit: string;
  voiceActivityDetection: boolean;
  longAudioChunking: boolean;
  learnCorrections?: boolean;
  autoCorrections?: boolean;
  voiceCommands?: {
    enabled: boolean;
    strict: boolean;
    punctuation: boolean;
    formatting: boolean;
    editing: boolean;
    capitalize: boolean;
    spacing: boolean;
    preview: boolean;
    disabled: string[];
    triggers: Record<string, string>;
    custom: { phrase: string; replacement: string }[];
  };
  snippets: { phrase: string; replacement: string }[];
  customWords: string[];
  appendTrailingSpace: boolean;
  historyLimit: number;
  appTheme: string;
}
export interface Snapshot {
  needsModels?: boolean;
  platform?: "windows" | "linux" | "macos";
  speechLanguages: string[];
  preferences: Preferences;
  speechModel: string;
  enhancerModel: string;
  llamaServer: string;
  engines?: Partial<Record<"cpu" | "gpu", string | null>>;
  root: string;
  logs: string;
  version: string;
  systemLight: boolean;
}
export interface Device {
  id: string;
  name: string;
  channels: number;
  isDefault: boolean;
}
export interface Devices {
  inputs: Device[];
  outputs: Device[];
}
export interface HistoryItem {
  entry: {
    id: string;
    created: number;
    text: string;
    original: string;
    durationMs: number;
    favorite: boolean;
    enhanced: boolean;
  };
  audio: string;
}
export interface Installed {
  path: string;
  label: string;
  size: number;
}
export interface CatalogItem {
  index: number;
  sourceUrl?: string | null;
  model: {
    id: string;
    name: string;
    description: string;
    recommended: boolean;
    languages: string[];
    license: string;
    defaultQuant: string;
    speed?: number;
    accuracy?: number;
    streaming: boolean;
    translate: boolean;
  };
  variants: {
    sha256: string;
    quant: string;
    size: number;
    path: string | null;
  }[];
}
export interface Library {
  hindi?: {
    hasUv: boolean;
    items: {
      id: string;
      languages: string[];
      name: string;
      description: string;
      size: number;
      native?: boolean;
      path: string | null;
    }[];
  };
  installed: Installed[];
  catalog: CatalogItem[];
  directory: string;
  downloading: boolean;
}
export type ModelKind = "speech" | "cleanup";

declare global {
  interface Window {
    __WISPR_BROKE_TEST_API__?: (
      action: string,
      payload: unknown,
    ) => Promise<unknown>;
  }
}

export async function api<T>(
  action: string,
  payload: unknown = {},
): Promise<T> {
  if (import.meta.env.DEV && window.__WISPR_BROKE_TEST_API__)
    return window.__WISPR_BROKE_TEST_API__(action, payload) as Promise<T>;
  return invoke<T>("settings_request", { action, payload });
}
export function audioUrl(path: string) {
  return convertFileSrc(path);
}
export async function chooseFile(
  kind: "gguf" | "exe" | "wav",
): Promise<string | null> {
  return open({
    multiple: false,
    directory: false,
    filters: [
      {
        name:
          kind === "wav"
            ? "WAV audio"
            : kind === "exe"
              ? "Executable"
              : "GGUF model",
        extensions: [kind],
      },
    ],
  });
}
export function fileName(path: string) {
  return path.split(/[\\/]/).pop() || "No model selected";
}
export function sizeLabel(bytes: number) {
  return bytes >= 1e9
    ? `${(bytes / 1e9).toFixed(1)} GB`
    : `${Math.round(bytes / 1e6)} MB`;
}
export function samePath(a: string, b: string) {
  return a.startsWith("/") || b.startsWith("/")
    ? a === b
    : a.toLowerCase() === b.toLowerCase();
}
