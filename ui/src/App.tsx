import { ModelSetup } from "./ModelSetup";
import { Meetings } from "./Meetings";
import { Corrections } from "./Corrections";
import { VoiceCommands } from "./VoiceCommands";
import { UsersRound, Speech } from "lucide-react";
import {
  LanguagePicker,
  languageName,
  supports,
  type LanguagePreferences,
  type Coverage,
} from "./LanguagePicker";
import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import * as Tooltip from "@radix-ui/react-tooltip";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { isTauri } from "@tauri-apps/api/core";
import { useUpdates } from "./updates";
import { Autosave, type SaveStatus } from "./autosave";
import {
  BookOpen,
  Palette,
  Languages,
  AudioLines,
  TextQuote,
  TextCursorInput,
  CircleStop,
  Headphones,
  SlidersHorizontal,
  Keyboard,
  Monitor,
  Archive,
  Type,
  CornerDownLeft,
  Folder,
  History,
  Cpu,
  Download,
  Settings2,
  Info,
  Plus,
  X,
  FolderOpen,
  FileAudio,
  Copy,
  Star,
  RotateCcw,
  Trash2,
  Search,
  Check,
  LoaderCircle,
  ExternalLink,
  Heart,
  Mic,
  Sparkles,
} from "lucide-react";
import {
  api,
  audioUrl,
  chooseFile,
  fileName,
  samePath,
  sizeLabel,
  type CatalogItem,
  type Devices,
  type HistoryItem,
  type Library,
  type ModelKind,
  type Preferences,
  type Snapshot,
} from "./api";
import {
  Dropdown,
  Tip,
  Reset,
  Row,
  Section,
  ShortcutInput,
  Toggle,
} from "./components";

import logoDark from "./assets/brand/logo-dark.svg";
import logoLight from "./assets/brand/logo-light.svg";
import appIconDark from "./assets/brand/app-icon-dark.svg";
import appIconLight from "./assets/brand/app-icon-light.svg";

function BrandLogo({ className = "" }: { className?: string }) {
  return (
    <div className={`brand ${className}`} aria-label="Wispr Broke">
      <img className="brand-dark" src={logoDark} alt="" aria-hidden="true" />
      <img className="brand-light" src={logoLight} alt="" aria-hidden="true" />
    </div>
  );
}

function CreatorLink({ onOpen }: { onOpen: () => void }) {
  return (
    <a
      className="creator-link"
      href="https://anmxlr.dev"
      title="anmxlr.dev"
      onClick={(event) => {
        event.preventDefault();
        onOpen();
      }}
    >
      Made by <span>anmxlr</span>
      <ExternalLink size={11} aria-hidden="true" />
    </a>
  );
}

// Static listening meter using the compact notch geometry in src/notch.rs.
function NotchArtwork() {
  return (
    <svg className="wave-print" viewBox="37 14 70 16" aria-hidden="true">
      {[7, 11, 14, 10, 13, 8, 10, 7, 5].map((height, i) => (
        <rect
          key={i}
          x={37.7 + i * 8}
          y={22 - height / 2}
          width="4.6"
          height={height}
          rx="2.3"
        />
      ))}
    </svg>
  );
}

const pageDescriptions = {
  Meetings: "Private meeting notes on your device.",
  Preferences: "Choose your languages, microphone and audio feedback.",
  Shortcuts: "Record a key combination for each action.",
  Appearance: "Choose a theme and preview your display settings.",
  Performance: "Manage model loading and memory use.",
  Dictionary:
    "Help supported speech models recognize names and specialized terms.",
  "Voice Commands":
    "Speak punctuation, format lists and edit the current dictation.",
  Snippets: "Say a phrase to insert saved text as you dictate.",
  History: "Saved recordings and transcripts, kept on this device.",
  Models: "Choose the local models for dictation and cleanup.",
  Advanced: "Control startup, text output, transcription, and storage.",
  About: "Local dictation, made for your desktop.",
};

type Page = keyof typeof pageDescriptions;
const navigation = [
  [
    "General",
    [
      [
        "Preferences",
        AudioLines,
        "languages microphone input channel mute recording audio feedback output device volume shortcut behavior",
      ],
      [
        "Shortcuts",
        Keyboard,
        "keyboard dictate transcribe cleanup cancel selection hotkey",
      ],
      [
        "Appearance",
        Palette,
        "theme light dark system overlay position transparency notch",
      ],
    ],
  ],
  [
    "Dictation",
    [
      [
        "Meetings",
        UsersRound,
        "transcript recording notes summarize summarizer speakers diarization meeting audio",
      ],
      [
        "Models",
        Cpu,
        "transcriber speech cleanup download engine gpu cpu llama.cpp",
      ],
      [
        "Dictionary",
        BookOpen,
        "custom words vocabulary phrases learn corrections",
      ],
      ["Snippets", TextQuote, "replacement expansion"],
      [
        "Voice Commands",
        Speech,
        "punctuation comma period quotes new line bullet literal scratch undo capitalization formatting",
      ],
      ["History", History, "recordings files transcripts favorites"],
    ],
  ],
  [
    "System",
    [
      [
        "Performance",
        SlidersHorizontal,
        "profile memory ram unload efficiency balanced timer",
      ],
      [
        "Advanced",
        Settings2,
        "startup hidden tray output paste clipboard submit transcription voice activity detection chunking trailing space history limit",
      ],
      [
        "About",
        Info,
        "version updates donate support language files logs source code",
      ],
    ],
  ],
] as const;

interface Resources {
  total: number;
  available?: number;
  gpu?: { name: string; capacity: number };
}
function useResources(live = false) {
  const [stats, setStats] = useState<Resources>();
  useEffect(() => {
    let disposed = false;
    let timer: number | undefined;
    async function read() {
      if (disposed) return;
      const data = await api<Resources>("resources").catch(() => null);
      if (disposed || !data?.total) return;
      setStats(data);
      if (live && data.available != null) timer = window.setTimeout(read, 5000);
    }
    void read();
    return () => {
      disposed = true;
      window.clearTimeout(timer);
    };
  }, [live]);
  return stats;
}
function gib(bytes: number) {
  return (bytes / 2 ** 30).toFixed(1) + " GiB";
}
function Dashboard({ draft }: { draft: Snapshot }) {
  const stats = useResources(true);
  const used =
    stats && stats.available != null ? stats.total - stats.available : null;
  return (
    <>
      {stats && (
        <Section title="This device" icon={Monitor}>
          <Row
            label="System memory"
            detail={
              used != null
                ? "Across all apps, refreshed every five seconds."
                : "Installed memory"
            }
          >
            <div className="memory">
              {used != null
                ? gib(used) + " of " + gib(stats.total) + " used"
                : gib(stats.total)}
              {used != null && (
                <progress
                  max={stats.total}
                  value={used}
                  aria-label="System memory in use"
                />
              )}
            </div>
          </Row>
          {stats.gpu && (
            <Row label="Graphics adapter" detail={stats.gpu.name}>
              {stats.gpu.capacity
                ? gib(stats.gpu.capacity) + " dedicated"
                : "Shared memory"}
            </Row>
          )}
        </Section>
      )}
      <Section title="Local processing" icon={Cpu}>
        <Row label="Transcription" detail={fileName(draft.speechModel)}>
          On device
        </Row>
        <Row label="Cleanup" detail={fileName(draft.enhancerModel)}>
          {draft.platform && draft.platform !== "windows"
            ? "CPU"
            : { auto: "Automatic", cpu: "CPU", gpu: "GPU" }[
                draft.preferences.cleanupMode ?? "auto"
              ]}
        </Row>
      </Section>
    </>
  );
}
function Sidebar({ page, go }: { page: Page; go: (p: Page) => void }) {
  const [query, setQuery] = useState("");
  const input = useRef<HTMLInputElement>(null);
  const groups = navigation
    .map(([name, items]) => ({
      name,
      items: items.filter(([label, , terms]) =>
        (label + " " + terms)
          .toLowerCase()
          .includes(query.trim().toLowerCase()),
      ),
    }))
    .filter((g) => g.items.length);
  function choose(p: Page) {
    setQuery("");
    go(p);
  }
  useEffect(() => {
    function key(e: KeyboardEvent) {
      if (
        (e.ctrlKey || e.metaKey) &&
        e.key.toLowerCase() === "k" &&
        !document.querySelector(".shortcut.recording,[role=listbox]")
      ) {
        e.preventDefault();
        input.current?.select();
      }
    }
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, []);
  return (
    <aside className="topbar">
      <BrandLogo />
      <label className="find">
        <Search size={15} />
        <input
          ref={input}
          type="search"
          aria-label="Search settings"
          placeholder="Search"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Escape") setQuery("");
            if (e.key === "Enter" && groups.length)
              choose(groups[0].items[0][0]);
          }}
        />
        {!query && (
          <kbd>{navigator.platform.includes("Mac") ? "Cmd" : "Ctrl"} K</kbd>
        )}
      </label>
      <nav aria-label="Settings sections">
        {groups.map((group) => (
          <div key={group.name}>
            <h2>{group.name}</h2>
            {group.items.map(([name, Icon]) => (
              <button
                key={name}
                className={"nav-item" + (page === name ? " active" : "")}
                aria-current={page === name ? "page" : undefined}
                onClick={() => choose(name)}
              >
                <Icon size={16} strokeWidth={1.7} />
                {name}
              </button>
            ))}
          </div>
        ))}
        {!groups.length && <p>No matching settings</p>}
      </nav>
    </aside>
  );
}
const options = (values: [string, string][]) =>
  values.map(([value, label]) => ({ value, label }));

export default function App() {
  const [draft, setDraft] = useState<Snapshot>();
  const [catalogLanguages, setCatalogLanguages] = useState<string[]>();
  useEffect(() => {
    if (draft) void api("ui_ready").catch(() => {});
  }, [Boolean(draft)]);
  const [saveStatus, setSaveStatus] = useState<SaveStatus>({ state: "idle" });
  const [savedHistoryLimit, setSavedHistoryLimit] = useState<number>();
  const autosave = useRef<Autosave<Snapshot> | null>(null);
  if (!autosave.current)
    autosave.current = new Autosave(async (value) => {
      const saved = await api<Snapshot>("save", value);
      setSavedHistoryLimit(saved.preferences.historyLimit);
      return saved;
    }, setSaveStatus);
  const updates = useUpdates(() => autosave.current!.flush());
  const [installing, setInstalling] = useState<"cpu" | "gpu" | null>(null);
  const [modelTab, setModelTab] = useState<ModelKind>("speech");
  const [setupDismissed, dismissSetup] = useState(false);
  const [meeting, setMeeting] = useState(false);
  const [page, setPage] = useState<Page>("Preferences");
  const [devices, setDevices] = useState<Devices>({ inputs: [], outputs: [] });
  const [notice, setNotice] = useState("");
  const [error, setError] = useState("");
  const [refreshing, setRefreshing] = useState(false);
  const scroller = useRef<HTMLElement>(null);
  const scrollPositions = useRef<Partial<Record<Page, number>>>({});
  const report = useCallback((error: unknown) => {
    setError(String(error));
    setNotice("");
  }, []);
  const notify = useCallback((text: string) => {
    setNotice(text);
    setError("");
  }, []);

  useEffect(() => {
    const saver = autosave.current!;
    let unlisten: (() => void) | undefined;
    let ended = false;
    let closing = false;
    if (isTauri()) {
      void getCurrentWindow()
        .onCloseRequested(async (event) => {
          if (closing) {
            event.preventDefault();
            return;
          }
          closing = true;
          if (document.activeElement instanceof HTMLElement)
            document.activeElement.blur();
          if (!(await saver.flush())) {
            closing = false;
            event.preventDefault();
          }
        })
        .then((stop) => {
          if (ended) stop();
          else unlisten = stop;
        })
        .catch(report);
    }
    return () => {
      ended = true;
      unlisten?.();
      saver.dispose();
    };
  }, [report]);

  const refreshDevices = useCallback(async () => {
    setRefreshing(true);
    try {
      setDevices(await api<Devices>("devices"));
    } catch (error) {
      report(error);
    } finally {
      setRefreshing(false);
    }
  }, [report]);
  const load = useCallback(async () => {
    try {
      const value = await api<Snapshot>("load");
      setDraft(value);
      autosave.current!.initialize(value);
      setSavedHistoryLimit(value.preferences.historyLimit);
    } catch (error) {
      report(error);
    }
  }, [report]);
  useEffect(() => {
    void load();
    void refreshDevices();
  }, [load, refreshDevices]);
  useEffect(() => {
    if (!draft) return;
    const media = window.matchMedia("(prefers-color-scheme: light)");
    const apply = () => {
      document.documentElement.dataset.theme =
        draft.preferences.appTheme === "system"
          ? media.matches
            ? "light"
            : "dark"
          : draft.preferences.appTheme;
    };
    apply();
    media.addEventListener("change", apply);
    return () => media.removeEventListener("change", apply);
  }, [draft?.preferences.appTheme]);
  useEffect(() => {
    if (scroller.current)
      scroller.current.scrollTop = scrollPositions.current[page] || 0;
  }, [page]);
  useEffect(() => {
    if (!notice) return;
    const timer = window.setTimeout(() => setNotice(""), 4500);
    return () => clearTimeout(timer);
  }, [notice]);

  if (!draft)
    return (
      <div className="loading-screen">
        <BrandLogo />
        {error ? (
          <>
            <p role="alert">{error}</p>
            <button
              onClick={() => {
                setError("");
                void load();
              }}
            >
              Try again
            </button>
          </>
        ) : (
          <>
            <LoaderCircle className="spinning" />
            <p>Opening your settings…</p>
          </>
        )}
      </div>
    );
  const p = draft.preferences;
  const windows = !draft.platform || draft.platform === "windows";
  const changeDraft = (edit: (current: Snapshot) => Snapshot) => {
    const current = autosave.current!.value;
    if (!current) return;
    const next = edit(current);
    autosave.current!.update(next);
    setDraft(next);
  };
  const update = <K extends keyof Preferences>(key: K, value: Preferences[K]) =>
    changeDraft((current) => ({
      ...current,
      preferences: { ...current.preferences, [key]: value },
    }));
  const languages: LanguagePreferences = {
    codes: catalogLanguages ?? draft.speechLanguages,
    selected: p.preferredLanguages,
    change: (codes) => update("preferredLanguages", codes),
  };
  const selectPath = (
    key: "speechModel" | "enhancerModel" | "llamaServer",
    value: string,
  ) => changeDraft((current) => ({ ...current, [key]: value }));
  function setCleanupMode(mode: CleanupMode) {
    changeDraft((current) => configureCleanup(current, mode));
  }
  async function installEngine(backend: "cpu" | "gpu") {
    setInstalling(backend);
    setError("");
    try {
      const path = await api<string>("install_engine", { backend });
      changeDraft((current) =>
        configureCleanup(
          {
            ...current,
            engines: { ...current.engines, [backend]: path },
          },
          current.preferences.cleanupMode ?? "auto",
        ),
      );
      notify(
        backend === "gpu"
          ? "Vulkan GPU engine installed"
          : "CPU engine installed",
      );
    } catch (error) {
      report(error);
    } finally {
      setInstalling(null);
    }
  }
  function changePage(next: Page) {
    scrollPositions.current[page] = scroller.current?.scrollTop || 0;
    setPage(next);
    setError("");
  }
  const openLocation = (target: string) =>
    void api("open", { target }).catch(report);
  const toggleRow = (key: keyof Preferences, label: string, help: string) => (
    <Row key={key} label={label} help={help}>
      <Toggle
        label={label}
        checked={Boolean(p[key])}
        onChange={(value) => update(key, value)}
      />
    </Row>
  );
  const selectRow = (
    key: keyof Preferences,
    label: string,
    values: [string, string][],
    help: string,
  ) => (
    <Row key={key} label={label} help={help}>
      <Dropdown
        label={label}
        value={p[key] as string | number}
        onChange={(value) =>
          update(key, typeof p[key] === "number" ? Number(value) : value)
        }
        options={options(values)}
      />
    </Row>
  );

  const behavior = selectRow(
    "shortcutBehavior",
    "Shortcut behavior",
    [
      ["auto", "Auto"],
      ["hold", "Hold to talk"],
      ["toggle", "Tap to toggle"],
    ],
    "Auto supports a quick tap to toggle and a longer hold to talk.",
  );
  let content: ReactNode;
  switch (page) {
    case "Meetings":
      content =
        import.meta.env.DEV &&
        new URLSearchParams(location.search).has("previewMeetings") ? (
          <Meetings
            draft={draft}
            devices={devices}
            active={setMeeting}
            goModels={() => {
              setModelTab("cleanup");
              changePage("Models");
            }}
          />
        ) : (
          <div className="panel meeting-soon">
            <UsersRound size={32} />
            <h2>Coming soon</h2>
            <p>Record, transcribe and summarize meetings on your device.</p>
          </div>
        );
      break;
    case "Preferences": {
      const microphone =
        devices.inputs.find((device) => device.id === p.microphone) ||
        devices.inputs.find((device) => device.isDefault);
      const channelOptions = [
        { value: "0", label: "Average all channels" },
        ...Array.from({ length: microphone?.channels || 2 }, (_, index) => ({
          value: String(index + 1),
          label: `Channel ${index + 1}`,
        })),
      ];
      const deviceOptions = (input: boolean) => {
        const values = (input ? devices.inputs : devices.outputs).map(
          (device) => ({ value: device.id, label: device.name }),
        );
        const selected = input ? p.microphone : p.outputDevice;
        if (selected && !values.some((item) => item.value === selected))
          values.push({ value: selected, label: "Unavailable device" });
        return [{ value: "default", label: "Default" }, ...values];
      };
      content = (
        <>
          <div className="quick-controls">
            {" "}
            {windows && !draft.llamaServer && (
              <div className="engine-notice" role="status">
                <button
                  className="text-button"
                  title="Download llama.cpp for local text cleanup"
                  aria-label="Set up cleanup"
                  onClick={() => {
                    setModelTab("cleanup");
                    scrollPositions.current.Models = 0;
                    changePage("Models");
                  }}
                >
                  <Download size={14} />{" "}
                  {installing ? "Installing..." : "Download llama.cpp"}
                </button>
              </div>
            )}
            {behavior}{" "}
          </div>{" "}
          <Section
            title="Preferred languages"
            icon={Languages}
            action={
              <button
                className="text-button"
                onClick={() => changePage("Models")}
              >
                Browse models
              </button>
            }
          >
            <LanguagePicker {...languages} />
            <p className="language-help">
              Select languages to filter transcription models. Clear your
              selection to see all models.
            </p>
          </Section>
          <div className="split">
            <Section title="Recording" icon={Mic}>
              <Row
                label="Microphone"
                help="Use the system default microphone or choose a specific input device."
              >
                <Dropdown
                  label="Microphone"
                  value={p.microphone || "default"}
                  onChange={(value) => {
                    update("microphone", value === "default" ? "" : value);
                    update("inputChannel", 0);
                  }}
                  options={deviceOptions(true)}
                />
                <Reset
                  label="Refresh microphones"
                  onClick={() => void refreshDevices()}
                />
              </Row>
              <Row
                label="Input channel"
                help="Average the microphone channels or record one channel."
              >
                <Dropdown
                  label="Input channel"
                  value={p.inputChannel}
                  onChange={(value) => update("inputChannel", Number(value))}
                  options={channelOptions}
                />
              </Row>
              {windows && (
                <>
                  {" "}
                  {toggleRow(
                    "muteWhileRecording",
                    "Mute while recording",
                    "Mute other apps while recording, keep recording sounds audible, then restore audio.",
                  )}
                </>
              )}
            </Section>
            {windows && (
              <>
                {" "}
                <Section title="Playback" icon={Headphones}>
                  {toggleRow(
                    "audioFeedback",
                    "Audio feedback",
                    "Play short sounds when recording starts and stops.",
                  )}
                  <Row
                    label="Output device"
                    help="Choose where recording feedback sounds play."
                    disabled={!p.audioFeedback}
                  >
                    <Dropdown
                      label="Output device"
                      value={p.outputDevice || "default"}
                      onChange={(value) =>
                        update("outputDevice", value === "default" ? "" : value)
                      }
                      options={deviceOptions(false)}
                      disabled={!p.audioFeedback}
                    />
                    <button
                      className="icon-button"
                      aria-label="Refresh output devices"
                      disabled={!p.audioFeedback || refreshing}
                      onClick={() => void refreshDevices()}
                    >
                      <RotateCcw size={17} />
                    </button>
                  </Row>
                  <Row label="Volume" disabled={!p.audioFeedback}>
                    <input
                      aria-label="Feedback volume"
                      className="range"
                      type="range"
                      min="0"
                      max="100"
                      value={p.volume}
                      disabled={!p.audioFeedback}
                      onChange={(event) =>
                        update("volume", Number(event.target.value))
                      }
                      style={
                        {
                          "--range-progress": `${p.volume}%`,
                        } as React.CSSProperties
                      }
                    />
                    <output className="volume-value">{p.volume}%</output>
                  </Row>
                </Section>
              </>
            )}
          </div>
        </>
      );
      break;
    }
    case "Voice Commands":
      content = (
        <VoiceCommands
          value={p.voiceCommands}
          snippets={p.snippets ?? []}
          change={(v) => update("voiceCommands", v)}
        />
      );
      break;
    case "Snippets":
      content = (
        <Snippets
          items={p.snippets ?? []}
          change={(items) => update("snippets", items)}
        />
      );
      break;
    case "History":
      content = (
        <HistoryPage
          report={report}
          notify={notify}
          limit={savedHistoryLimit ?? p.historyLimit}
        />
      );
      break;
    case "Models":
      content = (
        <ModelsPage
          onLanguages={setCatalogLanguages}
          activeKind={modelTab}
          setActiveKind={setModelTab}
          installing={installing}
          installEngine={installEngine}
          setCleanupMode={setCleanupMode}
          languages={languages}
          draft={draft}
          selectPath={selectPath}
          report={report}
          notify={notify}
        />
      );
      break;
    case "Shortcuts":
      content = (
        <>
          {" "}
          <section className="key-section">
            <div className="key-heading">
              <h2>
                <Keyboard size={20} />
                Shortcuts
              </h2>
              {behavior}{" "}
            </div>
            <div className="key-grid">
              <article className="key-card">
                <Mic size={22} strokeWidth={1.7} />
                <h3>
                  Dictate
                  <Tip text="Tap to start dictating, or hold to talk depending on your shortcut behavior." />
                </h3>
                <ShortcutInput
                  label="Transcribe shortcut"
                  value={p.transcribeShortcut}
                  onChange={(value) => update("transcribeShortcut", value)}
                  defaultValue={{ key: 32, modifiers: 2 }}
                />
              </article>
              <article className="key-card">
                <Sparkles size={22} strokeWidth={1.7} />
                <h3>
                  Dictate and clean
                  <Tip text="Dictate and rewrite the transcript with your local cleanup model." />
                </h3>
                <ShortcutInput
                  label="Cleanup shortcut"
                  value={p.cleanupShortcut}
                  onChange={(value) => update("cleanupShortcut", value)}
                  defaultValue={{ key: 32, modifiers: 6 }}
                />
              </article>
              {windows && (
                <>
                  {" "}
                  <article className="key-card">
                    <TextCursorInput size={22} strokeWidth={1.7} />
                    <h3>
                      Clean selected text
                      <Tip text="Select text in another app, then press this shortcut to clean it locally. If nothing is selected, all text in the focused field is cleaned. The previous clipboard is preserved after successful insertion." />
                    </h3>
                    <ShortcutInput
                      label="Selection cleanup shortcut"
                      value={p.selectionCleanupShortcut}
                      onChange={(value) =>
                        update("selectionCleanupShortcut", value)
                      }
                      defaultValue={{ key: 32, modifiers: 3 }}
                    />
                  </article>
                  <article className="key-card">
                    <CircleStop size={22} strokeWidth={1.7} />
                    <h3>
                      Cancel
                      <Tip text="Cancel the current recording or cleanup." />
                    </h3>
                    <ShortcutInput
                      label="Cancel shortcut"
                      value={p.cancelShortcut}
                      onChange={(value) => update("cancelShortcut", value)}
                      defaultValue={{ key: 27, modifiers: 0 }}
                    />
                  </article>
                </>
              )}
            </div>
          </section>
        </>
      );
      break;
    case "Dictionary":
      content = (
        <>
          <Section title="Vocabulary" icon={BookOpen}>
            {" "}
            <Row
              label="Custom words"
              help="Names and phrases to help supported transcription engines recognize your vocabulary."
            >
              <WordEditor
                words={p.customWords}
                onChange={(value) => update("customWords", value)}
              />
            </Row>
            {toggleRow(
              "learnCorrections",
              windows ? "Learn from corrections" : "Use corrections",
              "Apply approved replacements to new dictations. Turning this off keeps your saved entries.",
            )}
            {windows &&
              p.learnCorrections &&
              toggleRow(
                "autoCorrections",
                "Automatically apply repeated corrections",
                "Apply similar spellings after three consistent edits. Other suggestions need approval.",
              )}
          </Section>
          <Corrections
            automatic={!!p.autoCorrections}
            windows={windows}
            enabled={!!p.learnCorrections}
            report={report}
          />
        </>
      );
      break;
    case "Appearance":
      content = (
        <>
          <Section title="Theme" icon={Palette}>
            {" "}
            {selectRow(
              "appTheme",
              "Application theme",
              [
                ["dark", "Dark"],
                ["light", "Light"],
                ["system", "System"],
              ],
              "Choose your preferred appearance. Changes save automatically.",
            )}
          </Section>
          {windows && (
            <Section title="Notch" icon={Monitor}>
              <div
                className={"preview " + p.overlayPosition}
                aria-label="Notch preview"
              >
                {p.overlay === "hidden" ? (
                  "Notch hidden"
                ) : (
                  <div
                    className="sample"
                    style={{
                      backgroundColor:
                        "rgba(0,0,0," + (1 - p.notchTransparency / 100) + ")",
                    }}
                  >
                    {p.overlay === "live" ? (
                      "A thought, made clear."
                    ) : (
                      <NotchArtwork />
                    )}
                  </div>
                )}
              </div>{" "}
              {selectRow(
                "overlay",
                "Overlay",
                [
                  ["live", "Live"],
                  ["status", "Status only"],
                  ["hidden", "Hidden"],
                ],
                "Show live words, status messages, or hide the notch.",
              )}
              {selectRow(
                "overlayPosition",
                "Overlay position",
                [
                  ["top", "Top"],
                  ["bottom", "Bottom"],
                ],
                "Position the notch at the top or bottom of your screen.",
              )}
              <Row
                label="Notch transparency"
                help="Fade the black background while keeping the waveform and text visible. At 0% the background is solid."
                disabled={p.overlay === "hidden"}
              >
                <input
                  aria-label="Notch transparency"
                  className="range"
                  type="range"
                  min="0"
                  max="100"
                  disabled={p.overlay === "hidden"}
                  value={p.notchTransparency}
                  aria-valuetext={String(p.notchTransparency) + "%"}
                  onChange={(event) =>
                    update("notchTransparency", Number(event.target.value))
                  }
                  style={
                    {
                      "--range-progress": String(p.notchTransparency) + "%",
                    } as React.CSSProperties
                  }
                />
                <output className="volume-value">{p.notchTransparency}%</output>
              </Row>
            </Section>
          )}
        </>
      );
      break;
    case "Performance":
      content = (
        <>
          <Dashboard draft={draft} />{" "}
          <Section title="Performance">
            <Row
              label="Performance profile"
              detail={
                {
                  efficiency: windows
                    ? "Load on demand. Release speech after 1 minute and cleanup after 30 seconds."
                    : "Load speech on demand and release it after 1 minute.",
                  balanced: windows
                    ? "Preload speech. Release speech after 10 minutes and cleanup after 3 minutes."
                    : "Preload speech and release it after 10 minutes.",
                  performance: windows
                    ? "Preload both models and keep them in memory."
                    : "Keep the speech model ready in memory.",
                  custom: windows
                    ? "Choose how long to keep inactive models in memory."
                    : "Choose how long to keep speech in memory.",
                }[p.performanceProfile]
              }
            >
              <Dropdown
                label="Performance profile"
                value={p.performanceProfile}
                onChange={(value) =>
                  update(
                    "performanceProfile",
                    value as Preferences["performanceProfile"],
                  )
                }
                options={options([
                  ["efficiency", "Efficiency"],
                  ["balanced", "Balanced"],
                  ["performance", "Performance"],
                  ["custom", "Custom"],
                ])}
              />
            </Row>
            {p.performanceProfile === "custom" &&
              selectRow(
                "unloadMinutes",
                "Unload models",
                [
                  ["0", "Never"],
                  ["1", "After 1 minute"],
                  ["5", "After 5 minutes"],
                  ["15", "After 15 minutes"],
                  ["30", "After 30 minutes"],
                  ["60", "After 1 hour"],
                  ...(![0, 1, 5, 15, 30, 60].includes(p.unloadMinutes)
                    ? [
                        [
                          String(p.unloadMinutes),
                          `After ${p.unloadMinutes} minutes`,
                        ] as [string, string],
                      ]
                    : []),
                ],
                "Unload inactive models to release memory. Reloading adds a delay to the next request.",
              )}
          </Section>
        </>
      );
      break;
    case "Advanced":
      content = (
        <>
          {windows && (
            <Section title="App" icon={Monitor}>
              {toggleRow(
                "startHidden",
                "Start hidden",
                "Start Wispr Broke in the tray with Settings closed.",
              )}
              {toggleRow(
                "launchOnStartup",
                "Launch on startup",
                "Start Wispr Broke when you sign in to Windows.",
              )}
              {toggleRow(
                "showTrayIcon",
                "Show tray icon",
                "Keep Wispr Broke accessible from the Windows notification area.",
              )}
            </Section>
          )}
          {windows && (
            <>
              {" "}
              <Section title="Output" icon={CornerDownLeft}>
                {selectRow(
                  "pasteMethod",
                  "Paste method",
                  [
                    ["direct", "Direct typing"],
                    ["clipboard", "Clipboard (Ctrl+V)"],
                  ],
                  "Insert text into the focused application using typing or the clipboard.",
                )}
                <Row
                  label="Clipboard handling"
                  help="Successful insertion preserves your previous clipboard. If insertion fails, the result stays on the clipboard for manual pasting."
                >
                  <span>Automatic</span>
                </Row>
                {selectRow(
                  "autoSubmit",
                  "Auto submit",
                  [
                    ["off", "Off"],
                    ["enter", "Enter"],
                    ["controlEnter", "Ctrl+Enter"],
                  ],
                  "Optionally send Enter or Ctrl+Enter after inserting the text.",
                )}
              </Section>
            </>
          )}
          <Section title="Transcription" icon={Type}>
            {toggleRow(
              "voiceActivityDetection",
              "Voice activity detection",
              "Skip silent audio when supported by the transcription engine.",
            )}
            {toggleRow(
              "longAudioChunking",
              "Long audio chunking",
              "Split long audio at pauses for supported batch transcription models.",
            )}
            {toggleRow(
              "appendTrailingSpace",
              "Append trailing space",
              "Add a space after inserted text.",
            )}
          </Section>
          <Section title="History" icon={Archive}>
            <Row
              label="History limit"
              help="Keep this many recordings, including favorites. Set 0 to disable audio history. A lower limit deletes older entries after you finish editing."
            >
              <HistoryLimitInput
                value={p.historyLimit}
                onChange={(value) => update("historyLimit", value)}
              />
              <span className="muted">entries</span>
            </Row>
          </Section>
        </>
      );
      break;
    case "About":
      content = (
        <>
          <div className="about-layout">
            <div>
              <div className="about-identity">
                <div className="about-mark">
                  <img className="brand-dark" src={appIconDark} alt="" />
                  <img className="brand-light" src={appIconLight} alt="" />
                </div>
                <div>
                  <h2>Wispr Broke</h2>
                  <p>Offline dictation. Local cleanup. All yours.</p>
                  <span className="identity-version">
                    Version {draft.version}
                  </span>
                  <div className="about-creator">
                    <CreatorLink onOpen={() => openLocation("creator")} />
                  </div>
                </div>
              </div>
              <Section title="Software updates" icon={RotateCcw}>
                {windows ? (
                  updates
                ) : (
                  <p>
                    Check for updates in the dictation window. Close Settings
                    before installing an update.
                  </p>
                )}
              </Section>
              <Section title="Acknowledgments">
                <div className="acknowledgments">
                  <strong>Built for your voice. Runs on your device.</strong>
                  <p>
                    Wispr Broke’s local speech recognition and cleanup use
                    transcribe.cpp, ggml, and llama.cpp. The Settings interface
                    uses Tauri, React, and Radix UI.
                  </p>
                  <p>
                    Thank you to the open-source contributors behind these
                    projects.
                  </p>
                </div>
              </Section>
            </div>
            <div>
              <Section title="Application" icon={SlidersHorizontal}>
                <Row
                  label="Application language"
                  help="The interface is currently available in English."
                >
                  <Dropdown
                    label="Application language"
                    value="en"
                    onChange={() => {}}
                    options={[{ value: "en", label: "English (English)" }]}
                  />
                </Row>
                <Row
                  label="Support development"
                  help="Open Razorpay in your browser to support Wispr Broke."
                >
                  <button
                    className="primary"
                    onClick={() => openLocation("donate")}
                  >
                    <Heart size={15} />
                    Donate
                  </button>
                </Row>
                <Row label="Source code">
                  <button onClick={() => openLocation("source")}>
                    View on GitHub
                    <ExternalLink size={14} />
                  </button>
                </Row>
              </Section>
              <Section title="Local files" icon={Folder}>
                <Row
                  label="App data directory"
                  detail={<span className="path">{draft.root}</span>}
                >
                  <button onClick={() => openLocation("root")}>
                    <FolderOpen size={15} />
                    Open
                  </button>
                </Row>
                {windows && (
                  <>
                    {" "}
                    <Row
                      label="Log directory"
                      detail={<span className="path">{draft.logs}</span>}
                    >
                      <button onClick={() => openLocation("logs")}>
                        <FolderOpen size={15} />
                        Open
                      </button>
                    </Row>
                  </>
                )}
              </Section>
            </div>
          </div>
        </>
      );
      break;
  }

  return (
    <Tooltip.Provider delayDuration={350}>
      <div className="app-shell">
        <Sidebar page={page} go={changePage} />
        <main
          className="content-scroll"
          ref={scroller}
          aria-label={`${page} settings`}
        >
          <div className="content" data-page={page} key={page}>
            <header className="page-heading">
              <h1 className="page-title">{page}</h1>
              <p>{pageDescriptions[page]}</p>
              {page === "Preferences" && <NotchArtwork />}
            </header>
            {content}
          </div>
        </main>
        <footer className="footer">
          <button
            className="footer-model"
            onClick={() => changePage("Models")}
            title={draft.speechModel}
          >
            <Cpu size={14} />
            <span>
              {fileName(draft.speechModel).replace(/\.(gguf|hindi)$/i, "")}
            </span>
          </button>
          {meeting && page !== "Meetings" && (
            <button
              className="text-button"
              onClick={() => changePage("Meetings")}
            >
              <AudioLines size={15} />
              Return to meeting
            </button>
          )}
          <span className="version">v{draft.version}</span>
          <div
            className={`footer-message ${error || saveStatus.error ? "error" : ""}`}
            role={error || saveStatus.error ? "alert" : "status"}
            title={error || saveStatus.error || notice}
          >
            {error ||
              saveStatus.error ||
              notice ||
              (saveStatus.state === "pending" ||
              saveStatus.state === "saving" ? (
                "Saving…"
              ) : saveStatus.state === "saved" ? (
                <span className="saved">
                  <Check size={13} />
                  Saved automatically
                </span>
              ) : (
                "Changes save automatically"
              ))}
          </div>
          <CreatorLink onOpen={() => openLocation("creator")} />
        </footer>
        {draft.needsModels && !setupDismissed && (
          <ModelSetup
            needsEngine={windows && !draft.llamaServer}
            close={() => dismissSetup(true)}
            select={(kind, path) =>
              selectPath(
                kind === "speech" ? "speechModel" : "enhancerModel",
                path,
              )
            }
            browse={(kind) => {
              dismissSetup(true);
              setModelTab(kind);
              changePage("Models");
            }}
          />
        )}
      </div>
    </Tooltip.Provider>
  );
}

function HistoryLimitInput({
  value,
  onChange,
}: {
  value: number;
  onChange: (value: number) => void;
}) {
  const [text, setText] = useState(String(value));
  useEffect(() => setText(String(value)), [value]);
  const commit = () => {
    const next = Number(text);
    if (text.trim() && Number.isInteger(next) && next >= 0 && next <= 1000)
      onChange(next);
    else setText(String(value));
  };
  return (
    <input
      className="number-input"
      aria-label="History limit"
      type="number"
      min="0"
      max="1000"
      value={text}
      onChange={(event) => setText(event.target.value)}
      onBlur={commit}
      onKeyDown={(event) => {
        if (event.key === "Enter") event.currentTarget.blur();
      }}
    />
  );
}

function WordEditor({
  words,
  onChange,
}: {
  words: string[];
  onChange: (words: string[]) => void;
}) {
  const [value, setValue] = useState("");
  function add() {
    const word = value.trim();
    if (word && !words.includes(word)) onChange([...words, word]);
    setValue("");
  }
  return (
    <div className="word-editor">
      <div className="word-entry">
        <input
          aria-label="Custom word"
          placeholder="Add a word or phrase"
          value={value}
          onChange={(event) => setValue(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter") add();
          }}
        />
        <button disabled={!value.trim()} onClick={add}>
          <Plus size={15} />
          Add
        </button>
      </div>
      {words.length > 0 && (
        <div className="chips">
          {words.map((word) => (
            <span className="chip" key={word}>
              {word}
              <button
                aria-label={`Remove ${word}`}
                onClick={() =>
                  onChange(words.filter((value) => value !== word))
                }
              >
                <X size={12} />
              </button>
            </span>
          ))}
        </div>
      )}
    </div>
  );
}

function HistoryPage({
  report,
  notify,
  limit,
}: {
  report: (error: unknown) => void;
  notify: (text: string) => void;
  limit: number;
}) {
  const [temporaryText, setTemporaryText] = useState("");
  const [items, setItems] = useState<HistoryItem[]>([]);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState("");
  const [deleting, setDeleting] = useState("");
  const reload = useCallback(async () => {
    try {
      setItems(await api<HistoryItem[]>("history"));
    } catch (error) {
      report(error);
    } finally {
      setLoading(false);
    }
  }, [report]);
  useEffect(() => {
    void reload();
  }, [reload, limit]);
  async function action(name: string, id: string) {
    setBusy(`${name}:${id}`);
    try {
      await api(`history_${name}`, { id });
      if (name === "copy") notify("Copied to clipboard");
      else {
        await reload();
        if (name === "retry") notify("Recording transcribed");
      }
    } catch (error) {
      report(error);
    } finally {
      setBusy("");
      setDeleting("");
    }
  }
  async function importFile() {
    try {
      const path = await chooseFile("wav");
      if (!path) return;
      setBusy("import");
      const result = await api<{ text: string }>("transcribe_file", { path });
      setTemporaryText(limit === 0 ? result.text : "");
      await reload();
      notify("Audio transcribed");
    } catch (error) {
      report(error);
    } finally {
      setBusy("");
    }
  }
  const activeAudio = useRef<HTMLAudioElement | null>(null);
  return (
    <>
      <div className="page-toolbar">
        <strong>
          {items.length} {items.length === 1 ? "recording" : "recordings"}
        </strong>
        <div className="toolbar-actions">
          <button onClick={() => void importFile()} disabled={!!busy}>
            <FileAudio size={16} />
            {busy === "import" ? "Transcribing…" : "Transcribe file"}
          </button>
          <button
            onClick={() =>
              void api("open", { target: "recordings" }).catch(report)
            }
          >
            <FolderOpen size={16} />
            Recordings folder
          </button>
        </div>
      </div>
      {temporaryText && (
        <Section
          title="Unsaved transcript"
          action={<button onClick={() => setTemporaryText("")}>Dismiss</button>}
        >
          <p
            style={{
              whiteSpace: "pre-wrap",
              overflowWrap: "anywhere",
              userSelect: "text",
            }}
          >
            {temporaryText}
          </p>
          <p>History is off. Copy this text before leaving this tab.</p>
        </Section>
      )}
      {loading ? (
        <div className="empty-state">
          <LoaderCircle className="spinning" />
          Loading history…
        </div>
      ) : !items.length && temporaryText ? null : items.length === 0 ? (
        <div className="empty-state panel">
          <History size={32} />
          <h2>Your words will appear here</h2>
          <p>
            {limit === 0
              ? "Recording history is disabled. Set a history limit in Advanced to keep recordings."
              : "Start a dictation or transcribe a WAV file to build your history."}
          </p>
        </div>
      ) : (
        <div className="history-list">
          {items.map(({ entry, audio }) => (
            <article className="history-item" key={entry.id}>
              <div className="history-heading">
                <time dateTime={new Date(entry.created).toISOString()}>
                  {new Intl.DateTimeFormat(undefined, {
                    dateStyle: "long",
                    timeStyle: "short",
                  }).format(entry.created)}
                </time>
                <div className="history-actions">
                  <button
                    className="icon-button"
                    aria-label="Copy transcript"
                    title="Copy transcript"
                    onClick={() => void action("copy", entry.id)}
                    disabled={!!busy}
                  >
                    <Copy size={17} />
                  </button>
                  <button
                    className={`icon-button${entry.favorite ? " starred" : ""}`}
                    aria-label={
                      entry.favorite
                        ? "Unfavorite recording"
                        : "Favorite recording"
                    }
                    onClick={() => void action("favorite", entry.id)}
                    disabled={!!busy}
                  >
                    <Star
                      size={17}
                      fill={entry.favorite ? "currentColor" : "none"}
                    />
                  </button>
                  <button
                    className="icon-button"
                    aria-label="Transcribe again"
                    title="Transcribe again"
                    disabled={!!busy}
                    onClick={() => void action("retry", entry.id)}
                  >
                    <RotateCcw
                      size={17}
                      className={busy === `retry:${entry.id}` ? "spinning" : ""}
                    />
                  </button>
                  <button
                    className="icon-button"
                    aria-label="Delete recording"
                    title="Delete recording"
                    onClick={() => setDeleting(entry.id)}
                    disabled={!!busy}
                  >
                    <Trash2 size={17} />
                  </button>
                </div>
              </div>
              <p className="transcript">{entry.text}</p>
              <audio
                aria-label={`Recording from ${new Date(entry.created).toLocaleString()}`}
                controls
                preload="none"
                src={audioUrl(audio)}
                onPlay={(event) => {
                  if (activeAudio.current !== event.currentTarget)
                    activeAudio.current?.pause();
                  activeAudio.current = event.currentTarget;
                }}
              />
              {deleting === entry.id && (
                <div className="inline-confirm">
                  <span>Delete this transcript and its audio?</span>
                  <button onClick={() => setDeleting("")}>Cancel</button>
                  <button
                    className="danger"
                    onClick={() => void action("delete", entry.id)}
                  >
                    Delete
                  </button>
                </div>
              )}
            </article>
          ))}
        </div>
      )}
    </>
  );
}

type CleanupMode = NonNullable<Preferences["cleanupMode"]>;

function configureCleanup(current: Snapshot, mode: CleanupMode): Snapshot {
  const { cpu, gpu } = current.engines ?? {};
  const server =
    mode === "auto"
      ? gpu || current.llamaServer || cpu
      : current.engines?.[mode] || current.llamaServer;
  return {
    ...current,
    llamaServer: server || "",
    preferences: { ...current.preferences, cleanupMode: mode },
  };
}

function ModelsPage({
  onLanguages,
  setCleanupMode,
  activeKind,
  setActiveKind,
  installing,
  installEngine,
  languages,
  draft,
  selectPath,
  report,
  notify,
}: {
  onLanguages: (codes: string[]) => void;
  setCleanupMode: (mode: CleanupMode) => void;
  activeKind: ModelKind;
  setActiveKind: (kind: ModelKind) => void;
  installing: "cpu" | "gpu" | null;
  installEngine: (backend: "cpu" | "gpu") => void;
  draft: Snapshot;
  languages: LanguagePreferences;
  selectPath: (
    key: "speechModel" | "enhancerModel" | "llamaServer",
    path: string,
  ) => void;
  report: (error: unknown) => void;
  notify: (text: string) => void;
}) {
  const mode = draft.preferences.cleanupMode ?? "auto";
  const stats = useResources();
  const tabs = useRef<HTMLDivElement>(null);
  function selectKind(kind: ModelKind) {
    setActiveKind(kind);
    const scroller = tabs.current?.closest("main");
    if (scroller) scroller.scrollTop = 0;
  }
  return (
    <>
      <div
        className="model-tabs"
        role="tablist"
        aria-label="Model type"
        ref={tabs}
      >
        {(["speech", "cleanup"] as const).map((kind) => (
          <button
            key={kind}
            id={`model-tab-${kind}`}
            role="tab"
            aria-selected={activeKind === kind}
            aria-controls={`model-panel-${kind}`}
            tabIndex={activeKind === kind ? 0 : -1}
            onClick={() => selectKind(kind)}
            onKeyDown={(event) => {
              if (
                !["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)
              )
                return;
              event.preventDefault();
              const next =
                event.key === "Home"
                  ? "speech"
                  : event.key === "End"
                    ? "cleanup"
                    : activeKind === "speech"
                      ? "cleanup"
                      : "speech";
              selectKind(next);
              document.getElementById(`model-tab-${next}`)?.focus();
            }}
          >
            {kind === "speech" ? <Mic size={16} /> : <Sparkles size={16} />}
            {kind === "speech" ? "Transcriber" : "Cleanup"}
          </button>
        ))}
      </div>
      <div
        id="model-panel-speech"
        role="tabpanel"
        aria-labelledby="model-tab-speech"
        hidden={activeKind !== "speech"}
      >
        <ModelSection
          stats={stats}
          onLanguages={onLanguages}
          kind="speech"
          languages={languages}
          selected={draft.speechModel}
          onSelect={(path) => selectPath("speechModel", path)}
          report={report}
          notify={notify}
        />
      </div>
      <div
        id="model-panel-cleanup"
        role="tabpanel"
        aria-labelledby="model-tab-cleanup"
        hidden={activeKind !== "cleanup"}
      >
        <Section title="Local engine">
          {draft.platform && draft.platform !== "windows" ? (
            <p>Cleanup runs locally with the built-in CPU engine.</p>
          ) : (
            <>
              {" "}
              <Row
                label="Cleanup processing"
                detail={
                  mode === "auto"
                    ? "Uses a compatible GPU when available and falls back to CPU."
                    : mode === "cpu"
                      ? "Runs cleanup on the CPU only."
                      : "Requires a compatible GPU and driver."
                }
              >
                <div
                  className="cleanup-mode"
                  role="group"
                  aria-label="Cleanup processing"
                >
                  {(["auto", "cpu", "gpu"] as const).map((option) => {
                    const missing =
                      option === "gpu"
                        ? !draft.engines?.gpu &&
                          (!draft.llamaServer ||
                            draft.llamaServer === draft.engines?.cpu)
                        : option === "cpu" &&
                          !draft.llamaServer &&
                          !draft.engines?.cpu;
                    return (
                      <button
                        key={option}
                        aria-pressed={mode === option}
                        disabled={!!installing || missing}
                        title={
                          missing
                            ? "Download the " +
                              option.toUpperCase() +
                              " engine below first."
                            : undefined
                        }
                        onClick={() => setCleanupMode(option)}
                      >
                        {option === "auto" ? "Automatic" : option.toUpperCase()}
                      </button>
                    );
                  })}
                </div>
              </Row>
              {(["cpu", "gpu"] as const).map((backend) => {
                const installed = !!draft.engines?.[backend];
                const name = backend.toUpperCase();
                return (
                  <Row
                    key={backend}
                    label={backend === "cpu" ? "CPU" : "GPU (Vulkan)"}
                    detail={
                      backend === "cpu"
                        ? "Works without a dedicated GPU. 27.7 MB from GitHub."
                        : "Requires a Vulkan-compatible graphics driver. 31.1 MB from GitHub."
                    }
                  >
                    <button
                      disabled={!!installing || installed}
                      onClick={() => void installEngine(backend)}
                    >
                      {installing === backend ? (
                        <>
                          <LoaderCircle className="spinning" size={14} />{" "}
                          Installing...
                        </>
                      ) : installed ? (
                        "Installed"
                      ) : (
                        "Download " + name
                      )}
                    </button>
                  </Row>
                );
              })}
              <Row
                label="Cleanup engine"
                help="Select the llama-server executable used to run your cleanup GGUF."
                detail={
                  draft.llamaServer ? (
                    <span className="path">{draft.llamaServer}</span>
                  ) : (
                    "Download llama.cpp above or choose an existing llama-server.exe."
                  )
                }
              >
                <button
                  disabled={!!installing}
                  onClick={() =>
                    void chooseFile("exe")
                      .then((path) => path && selectPath("llamaServer", path))
                      .catch(report)
                  }
                >
                  <FolderOpen size={15} />
                  Browse
                </button>
              </Row>
            </>
          )}
        </Section>
        <ModelSection
          stats={stats}
          kind="cleanup"
          selected={draft.enhancerModel}
          onSelect={(path) => selectPath("enhancerModel", path)}
          report={report}
          notify={notify}
        />
      </div>
    </>
  );
}

function ModelSection({
  stats,
  onLanguages,
  languages,
  kind,
  selected,
  onSelect,
  report,
  notify,
}: {
  stats?: Resources;
  kind: ModelKind;
  onLanguages?: (codes: string[]) => void;
  languages?: LanguagePreferences;
  selected: string;
  onSelect: (path: string) => void;
  report: (error: unknown) => void;
  notify: (text: string) => void;
}) {
  const [hindiOpen, setHindiOpen] = useState(false);
  const [library, setLibrary] = useState<Library>();
  const [refreshing, setRefreshing] = useState(false);
  const request = useRef(0);
  const [query, setQuery] = useState("");
  const [progress, setProgress] = useState<{ done: number; total: number }>();
  const [download, setDownload] = useState(false);
  const [deleting, setDeleting] = useState("");
  const [variants, setVariants] = useState<Record<number, number>>({});
  const reload = useCallback(async () => {
    const current = ++request.current;
    try {
      const value = await api<Library>("models", {
        kind,
        configured: selected,
      });
      if (request.current !== current) return;
      setLibrary(value);
      setDownload(value.downloading);
    } catch (error) {
      report(error);
    }
  }, [kind, selected, report]);
  useEffect(() => {
    void reload();
  }, [reload]);
  useEffect(() => {
    if (!download) return;
    let stopped = false;
    let timer: number;
    async function poll() {
      try {
        const value = await api<{
          complete: boolean;
          path?: string;
          done: number;
          total: number;
        } | null>("download_poll", { kind });
        if (stopped) return;
        if (value?.complete && value.path) {
          setDownload(false);
          setProgress(undefined);
          await reload();
          notify("Model downloaded. Select it to use it.");
        } else if (value) {
          setProgress(value);
          timer = window.setTimeout(() => void poll(), 500);
        } else {
          setDownload(false);
          setProgress(undefined);
        }
      } catch (error) {
        if (!stopped) {
          setDownload(false);
          setProgress(undefined);
          report(error);
        }
      }
    }
    void poll();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [download, kind, notify, reload, report]);
  async function refreshCatalog() {
    setRefreshing(true);
    try {
      const result = await api<{ count: number; speechLanguages: string[] }>(
        "refresh_catalog",
        { kind },
      );
      let hindiNote = "";
      if (kind === "speech") {
        try {
          const hindiResult = await api<{ count: number }>("refresh_catalog", {
            kind: "hindi",
          });
          if (hindiResult.count > 0) {
            hindiNote = ` (${hindiResult.count} Hindi)`;
          }
        } catch (error) {
          report(error);
        }
      }
      setVariants({});
      onLanguages?.(result.speechLanguages);
      notify(
        `${result.count} ${kind === "speech" ? "transcription" : "cleanup"} models${hindiNote} in the latest catalog.`,
      );
      await reload();
    } catch (error) {
      report(error);
    } finally {
      setRefreshing(false);
    }
  }
  async function start(item: CatalogItem, variant: number) {
    try {
      await api("download_start", {
        kind,
        model: item.index,
        variant,
        id: item.model.id,
        sha256: item.variants[variant].sha256,
      });
      setDownload(true);
    } catch (error) {
      report(error);
    }
  }
  const matches = (text: string) =>
    text.toLowerCase().includes(query.trim().toLowerCase());
  const hindi = kind === "speech" ? library?.hindi : undefined;
  const [coverage, setCoverage] = useState<Coverage>("every");
  const preferred = languages?.selected ?? [];
  const mode =
    preferred.length === 1 && coverage === "any" ? "every" : coverage;
  const inScope = (codes: string[]) => supports(codes, preferred, mode);
  const hindiItems =
    hindi?.items.filter(
      (item) =>
        inScope(item.languages) &&
        matches("Hindi Hinglish " + item.name + " " + item.description),
    ) ?? [];
  const candidates =
    library?.catalog.filter((item) =>
      matches(item.model.name + " " + item.model.description),
    ) ?? [];
  const catalog = candidates.filter((item) => inScope(item.model.languages));
  if (preferred.length > 0 && mode !== "every") {
    const count = (item: CatalogItem) =>
      preferred.filter((code) => item.model.languages.includes(code)).length;
    catalog.sort((a, b) => count(b) - count(a));
  }
  const [collapsed, setCollapsed] = useState(false);
  const expanded =
    !collapsed && (hindiOpen || !!query.trim() || preferred.includes("hi"));
  const matchLabel = (codes: string[]) => {
    if (!preferred.length) return null;
    const supported = preferred.filter((code) => codes.includes(code));
    return (
      <span className="coverage-label">
        {supported.length
          ? supported.map(languageName).join(", ")
          : "No preferred language"}
      </span>
    );
  };
  const selectedLanguages =
    hindi?.items.find((item) => item.path && samePath(item.path, selected))
      ?.languages ??
    library?.catalog.find((item) =>
      item.variants.some((file) => file.path && samePath(file.path, selected)),
    )?.model.languages;
  const missing = selectedLanguages
    ? preferred.filter((code) => !selectedLanguages.includes(code))
    : [];
  const installing = hindi?.items.find((item) => item.size === progress?.total);
  const stage =
    progress?.done === 0 && installing
      ? "Preparing local runtime"
      : progress && progress.done === progress.total
        ? "Verifying model"
        : null;
  async function installHindi(id: string) {
    try {
      await api("hindi_install", { id });
      setCollapsed(false);
      setHindiOpen(true);
      setDownload(true);
    } catch (error) {
      report(error);
    }
  }
  return (
    <Section
      title={kind === "speech" ? "Transcriber" : "Cleanup"}
      action={
        <div className="catalog-controls">
          <button
            type="button"
            className="text-button"
            disabled={refreshing || download || !library}
            onClick={() => void refreshCatalog()}
            title="Fetch the latest model list from GitHub. No weights are downloaded."
          >
            {refreshing ? (
              <LoaderCircle className="spinning" size={14} />
            ) : (
              <RotateCcw size={14} />
            )}
            {refreshing ? "Refreshing..." : "Refresh list"}
          </button>
          <button
            className="text-button"
            onClick={() =>
              void chooseFile("gguf")
                .then((path) => path && onSelect(path))
                .catch(report)
            }
          >
            <Plus size={14} />
            Add local model
          </button>
        </div>
      }
    >
      {languages && (
        <div className="catalog-languages">
          <div className="language-heading">
            <strong>Preferred languages</strong>
            {preferred.length > 0 && (
              <Dropdown
                compact
                label="Filter by language support"
                value={mode}
                onChange={(value) => setCoverage(value as Coverage)}
                options={[
                  {
                    value: "every",
                    label:
                      preferred.length === 1
                        ? "Matching models"
                        : "All selected languages",
                  },
                  ...(preferred.length > 1
                    ? [{ value: "any", label: "Any selected language" }]
                    : []),
                  { value: "all", label: "All models" },
                ]}
              />
            )}
          </div>
          <LanguagePicker
            {...languages}
            change={(codes) => {
              setCoverage("every");
              setCollapsed(false);
              languages.change(codes);
            }}
          />
          {missing.length > 0 && (
            <p className="language-help">
              The selected model does not list support for{" "}
              {missing.map(languageName).join(", ")}. Choose a compatible model
              below.
            </p>
          )}
        </div>
      )}
      <div className="model-search">
        <Search size={17} />
        <input
          aria-label={`Search ${kind === "speech" ? "transcriber" : "cleanup"} models`}
          placeholder="Search models"
          value={query}
          onChange={(event) => {
            setCollapsed(false);
            setQuery(event.target.value);
          }}
        />
      </div>
      {!library ? (
        <div className="model-loading">
          <LoaderCircle className="spinning" size={18} />
          Loading models…
        </div>
      ) : (
        <>
          <div className="model-group-label">
            On this computer
            <button
              className="icon-button"
              aria-label={`Rescan installed ${kind} models`}
              onClick={() => void reload()}
            >
              <RotateCcw size={13} />
            </button>
          </div>
          {library.installed
            .filter((item) => matches(item.label))
            .map((item) => (
              <div
                className={`model-row${samePath(item.path, selected) ? " selected" : ""}`}
                key={item.path}
              >
                <button
                  className={`model-status${samePath(item.path, selected) ? " chosen" : ""}`}
                  aria-label={`Select ${item.label}`}
                  aria-pressed={samePath(item.path, selected)}
                  onClick={() => onSelect(item.path)}
                >
                  {samePath(item.path, selected) ? (
                    <Check size={15} />
                  ) : (
                    <Cpu size={16} />
                  )}
                </button>
                <button
                  className="model-description"
                  onClick={() => onSelect(item.path)}
                >
                  <div className="model-name">
                    <strong>{item.label}</strong>
                    {library.catalog.some(
                      (entry) =>
                        entry.model.recommended &&
                        entry.variants.some(
                          (file) => file.path && samePath(file.path, item.path),
                        ),
                    ) && <span className="badge">Recommended</span>}
                  </div>
                  <span className="path" title={item.path}>
                    {item.path}
                  </span>
                </button>
                <span className="model-size">{sizeLabel(item.size)}</span>
                {samePath(item.path, selected) ? (
                  <span className="selected-label">Selected</span>
                ) : (
                  <button
                    className="icon-button"
                    aria-label={`Delete ${item.label}`}
                    onClick={() => setDeleting(item.path)}
                  >
                    <Trash2 size={16} />
                  </button>
                )}
                {deleting === item.path && (
                  <div className="inline-confirm model-confirm">
                    <span>Delete this downloaded model?</span>
                    <button onClick={() => setDeleting("")}>Cancel</button>
                    <button
                      className="danger"
                      onClick={() =>
                        void api("model_delete", { kind, path: item.path })
                          .then(() => {
                            setDeleting("");
                            return reload();
                          })
                          .catch(report)
                      }
                    >
                      Delete
                    </button>
                  </div>
                )}
              </div>
            ))}
          {library.installed.length === 0 &&
            !hindi?.items.some((item) => item.path) && (
              <p className="no-models">
                No models installed. Add a local GGUF or download one below.
              </p>
            )}
          {download && (
            <div className="download-progress">
              <div>
                <span>
                  {installing && installing.name + " - "}
                  {stage ??
                    (progress?.done
                      ? `${sizeLabel(progress.done)} / ${sizeLabel(progress.total)}`
                      : "Starting download…")}
                </span>
                <button
                  className="text-button"
                  onClick={() =>
                    void api("download_cancel")
                      .then(() => {
                        setDownload(false);
                        setProgress(undefined);
                      })
                      .catch(report)
                  }
                >
                  Cancel download
                </button>
              </div>
              <progress
                max={progress?.total || 1}
                value={progress?.done || undefined}
              />
            </div>
          )}
          {hindi && hindiItems.length > 0 && (
            <div className="hindi-section">
              <button
                type="button"
                className="hindi-toggle"
                aria-expanded={expanded}
                aria-controls="hindi-models"
                onClick={() => {
                  setCollapsed(expanded);
                  setHindiOpen(!expanded);
                }}
              >
                <strong>Hindi &amp; TinyASR</strong>
                <span>
                  {hindi.items.find(
                    (item) => item.path && samePath(item.path, selected),
                  )?.name ?? "Hindi, Hinglish & TinyASR"}
                </span>
                <span>
                  {hindiItems.length}{" "}
                  {hindiItems.length === 1 ? "model" : "models"}
                </span>
                <span aria-hidden="true">{expanded ? "\u2212" : "+"}</span>
              </button>
              <div id="hindi-models" hidden={!expanded}>
                <p className="hindi-info">
                  {hindi.hasUv ? (
                    "Keep Settings open during installation. Model sizes exclude the shared Python runtime."
                  ) : (
                    <>
                      Install uv to download these models, then restart Wispr
                      Broke.{" "}
                      <button
                        className="text-button"
                        onClick={() => void api("uv_setup").catch(report)}
                      >
                        Get uv <ExternalLink size={12} />
                      </button>
                    </>
                  )}
                </p>
                {hindiItems.map((item) => {
                  const active = !!item.path && samePath(item.path, selected);
                  return (
                    <div
                      className={active ? "model-row selected" : "model-row"}
                      key={item.id}
                    >
                      <div className="model-description">
                        <strong>{item.name}</strong>
                        {matchLabel(item.languages)}
                        <span>{item.description}</span>
                        <button
                          className="text-button model-source"
                          aria-label={"View " + item.name + " on Hugging Face"}
                          onClick={() =>
                            void api("hindi_source", { id: item.id }).catch(
                              report,
                            )
                          }
                        >
                          Hugging Face <ExternalLink size={11} />
                        </button>
                      </div>
                      <span className="model-size">{sizeLabel(item.size)}</span>
                      {active ? (
                        <span className="selected-label">Selected</span>
                      ) : (
                        <>
                          <button
                            disabled={download || (!item.path && !hindi.hasUv && !item.native)}
                            aria-label={
                              (item.path ? "Select " : "Install ") + item.name
                            }
                            onClick={() =>
                              item.path
                                ? onSelect(item.path)
                                : void installHindi(item.id)
                            }
                          >
                            {item.path ? "Select" : "Install"}
                          </button>
                          {item.path && (
                            <button
                              disabled={download}
                              className="icon-button"
                              aria-label={"Delete " + item.name}
                              onClick={() => setDeleting(item.id)}
                            >
                              <Trash2 size={16} />
                            </button>
                          )}
                        </>
                      )}
                      {deleting === item.id && (
                        <div className="inline-confirm model-confirm">
                          <span>Delete {item.name}?</span>
                          <button onClick={() => setDeleting("")}>
                            Cancel
                          </button>
                          <button
                            className="danger"
                            onClick={() =>
                              void api("hindi_delete", { id: item.id })
                                .then(() => {
                                  setDeleting("");
                                  return reload();
                                })
                                .catch(report)
                            }
                          >
                            Delete
                          </button>
                        </div>
                      )}
                    </div>
                  );
                })}
              </div>
            </div>
          )}
          {languages && !catalog.length && !hindiItems.length && (
            <p className="no-models" role="status">
              No models match these filters.{" "}
              {query.trim() ? (
                <button className="text-button" onClick={() => setQuery("")}>
                  Clear search
                </button>
              ) : (
                <button
                  className="text-button"
                  onClick={() =>
                    setCoverage(
                      preferred.length > 1 && mode === "every" ? "any" : "all",
                    )
                  }
                >
                  {preferred.length > 1 && mode === "every"
                    ? "Match any selected language"
                    : "Show all models"}
                </button>
              )}
            </p>
          )}
          {catalog.length > 0 && (
            <div className="model-group-label">
              {preferred.length && mode !== "all"
                ? "For your languages"
                : "Available to download"}{" "}
              {languages && <span>({catalog.length})</span>}
            </div>
          )}
          <div className="catalog-list">
            {catalog.map((item) => {
              const variant =
                variants[item.index] ??
                Math.max(
                  0,
                  item.variants.findIndex(
                    (file) => file.quant === item.model.defaultQuant,
                  ),
                );
              const file = item.variants[variant];
              // File size is a lower bound on storage, not a measured inference requirement.
              const large = stats && file.size > stats.total / 2;
              const room =
                stats?.available != null && file.size < stats.available / 2;
              return (
                <div className="model-row" key={item.index}>
                  <div className="model-description">
                    <div className="model-name">
                      <strong>{item.model.name}</strong>
                      {item.model.recommended && (
                        <span className="badge">Recommended</span>
                      )}
                    </div>
                    {matchLabel(item.model.languages)}
                    <span>{item.model.description}</span>
                    <div className="model-tags">
                      {stats && (
                        <span title="A rough guide based on model file size and system memory. Runtime memory varies with the engine and input.">
                          {large
                            ? "Large for this device"
                            : room
                              ? "Small for available RAM"
                              : stats.available == null
                                ? "File under half of RAM"
                                : "Check available memory"}
                        </span>
                      )}
                      {item.model.streaming && <span>Live preview</span>}
                      {item.model.translate && <span>Translates</span>}
                      <span>{item.model.license}</span>
                      {item.sourceUrl && (
                        <button
                          className="text-button model-source"
                          aria-label={`View ${item.model.name} on Hugging Face`}
                          onClick={() =>
                            void api("model_source", {
                              kind,
                              model: item.index,
                              id: item.model.id,
                            }).catch(report)
                          }
                        >
                          View on Hugging Face <ExternalLink size={11} />
                        </button>
                      )}
                    </div>
                  </div>
                  <Dropdown
                    compact
                    label={`Quantization for ${item.model.name}`}
                    value={variant}
                    onChange={(value) =>
                      setVariants((current) => ({
                        ...current,
                        [item.index]: Number(value),
                      }))
                    }
                    options={item.variants.map((file, index) => ({
                      value: String(index),
                      label: file.quant,
                    }))}
                  />
                  <span className="model-size">{sizeLabel(file.size)}</span>
                  <button
                    className="catalog-action"
                    aria-label={
                      file.path
                        ? `Select ${item.model.name}`
                        : `Download ${item.model.name}`
                    }
                    disabled={download || refreshing}
                    onClick={() =>
                      file.path
                        ? onSelect(file.path)
                        : void start(item, variant)
                    }
                  >
                    {file.path ? "Select" : "Download"}
                  </button>
                </div>
              );
            })}
          </div>
        </>
      )}
    </Section>
  );
}

function Snippets({
  items,
  change,
}: {
  items: Preferences["snippets"];
  change: (items: Preferences["snippets"]) => void;
}) {
  const phraseInput = useRef<HTMLInputElement>(null);
  function add() {
    change([...items, { phrase: "", replacement: "" }]);
    requestAnimationFrame(() => phraseInput.current?.focus());
  }
  const keys = items.map(({ phrase }) =>
    phrase.trim().toLowerCase().replace(/\s+/g, " "),
  );
  return (
    <section className="snippet-list">
      <div className="snippet-head">
        <h2>Spoken shortcuts</h2>
        <button className="snippet-add" onClick={add}>
          <Plus size={16} />
          Add snippet
        </button>
      </div>
      {!items.length && (
        <div className="panel snippet-example">
          <span>Try saying</span>
          <strong>&ldquo;my email&rdquo;</strong>
          <span aria-hidden="true">&rarr;</span>
          <strong>you@example.com</strong>
        </div>
      )}
      {items.map(({ phrase, replacement }, i) => {
        const duplicate = !!keys[i] && keys.indexOf(keys[i]) !== i;
        const edit = (patch: Partial<Preferences["snippets"][number]>) =>
          change(
            items.map((item, j) => (i === j ? { ...item, ...patch } : item)),
          );
        return (
          <div className="panel snippet-row" key={i}>
            <label>
              When I say
              <input
                ref={i === items.length - 1 ? phraseInput : undefined}
                placeholder="my portfolio"
                value={phrase}
                aria-invalid={duplicate}
                onChange={(e) => edit({ phrase: e.target.value })}
              />
            </label>
            <span aria-hidden="true">&rarr;</span>
            <label>
              Insert
              <textarea
                rows={2}
                placeholder="A word, sentence, link or email"
                value={replacement}
                onChange={(e) => edit({ replacement: e.target.value })}
              />
            </label>
            <button
              aria-label={"Delete snippet " + (i + 1)}
              onClick={() => change(items.filter((_, j) => i !== j))}
            >
              <Trash2 size={16} />
            </button>
            {duplicate && (
              <small role="alert">
                This phrase is already in use. The first match takes priority.
              </small>
            )}
          </div>
        );
      })}
      <p>
        Snippets stay on this device. Both fields are required. Matching ignores
        capitalization and uses the longest phrase first.
      </p>
    </section>
  );
}
