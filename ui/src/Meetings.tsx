import { suggestNames } from "./meetingNames";
import { useCallback, useEffect, useRef, useState } from "react";
import {
  AudioLines,
  ArrowLeft,
  Check,
  ChevronRight,
  Copy,
  Download,
  FileAudio,
  FileText,
  Upload,
  LoaderCircle,
  Mic,
  MicOff,
  PanelLeftOpen,
  Pause,
  Pencil,
  Play,
  RefreshCw,
  Square,
  Trash2,
  UsersRound,
  X,
} from "lucide-react";
import {
  api,
  chooseFile,
  fileName,
  sizeLabel,
  type Snapshot,
  type Devices,
} from "./api";
import { Dropdown, Row, Section, Toggle } from "./components";
import "./meetings.css";

type Model = {
  id: string;
  name: string;
  size: number;
  bytes: number;
  installed: boolean;
  kind: "speaker" | "summary";
};
type Status = {
  id: string;
  phase: string;
  seconds: number;
  paused: boolean;
  muted: boolean;
  revision: number;
  error: string;
  models: Model[];
};
type Item = {
  id: string;
  title: string;
  duration: number;
  complete: boolean;
  imported?: boolean;
};
type Turn = { start: number; end: number; text: string; speaker: number };
type Meeting = Item & {
  names: Record<number, string>;
  summary: string;
  turns: Turn[];
  summaryModel: string;
  transcript?: string;
  speakerModel: string;
  audio: boolean;
};
const phaseNames: Record<string, string> = {
  recording: "Recording",
  starting: "Connecting audio",
  importing: "Reading WAV",
  transcribing: "Finishing transcript",
  summarizing: "Writing notes",
  installing: "Installing",
};
function time(ms: number) {
  const s = Math.floor(ms / 1000);
  return [Math.floor(s / 3600), Math.floor(s / 60) % 60, s % 60]
    .slice(s >= 3600 ? 0 : 1)
    .map((n) => String(n).padStart(2, "0"))
    .join(":");
}
function speaker(note: Meeting, id: number) {
  return (
    note.names[id] ||
    (id === 0
      ? "You"
      : id === -1
        ? "Overlapping voices"
        : id === -2
          ? "Uncertain"
          : "Speaker " + id)
  );
}
function transcript(note: Meeting) {
  if (note.transcript !== undefined) return note.transcript;
  return note.turns
    .map(
      (t) =>
        "[" + time(t.start) + "] " + speaker(note, t.speaker) + "\n" + t.text,
    )
    .join("\n\n");
}
function useSession(popup = false) {
  const opening = useRef("");
  const [status, setStatus] = useState<Status>();
  const [error, setError] = useState("");
  const [selected, select] = useState("");
  const [note, setNote] = useState<Meeting>();
  const [tick, refresh] = useState(0);
  const [sending, send] = useState(false);
  const update = useCallback(() => refresh((n) => n + 1), []);
  useEffect(() => {
    let disposed = false;
    let timer: number | undefined;
    async function poll() {
      try {
        const data = await api<Status>("meeting_status");
        if (disposed || !data) return;
        setStatus(data);
        if (
          (data.phase && data.phase !== "installing") ||
          (opening.current && opening.current === data.id)
        )
          select(data.id);
        opening.current = "";
        if (data.phase || popup)
          timer = window.setTimeout(
            poll,
            data.phase === "installing" ? 650 : 1000,
          );
      } catch (e) {
        if (!disposed) {
          setError(String(e));
          timer = window.setTimeout(poll, 2000);
        }
      }
    }
    void poll();
    return () => {
      disposed = true;
      window.clearTimeout(timer);
    };
  }, [tick, popup]);
  useEffect(() => {
    let disposed = false;
    if (!selected) {
      setNote(undefined);
      return;
    }
    if (status?.phase === "starting" || status?.phase === "importing") return;
    void api<Meeting>("meeting_read", { id: selected })
      .then((n) => {
        if (!disposed) setNote(n);
      })
      .catch((e) => {
        if (!disposed) setError(String(e));
      });
    return () => {
      disposed = true;
    };
  }, [selected, status?.revision, status?.phase]);
  const run = useCallback(
    async (action: string, payload: object = {}) => {
      send(true);
      setError("");
      try {
        const result = await api<string>("meeting_" + action, payload);
        if (action === "begin" && typeof result === "string")
          opening.current = result;
        update();
        return result ?? true;
      } catch (e) {
        setError(String(e));
        return false;
      } finally {
        send(false);
      }
    },
    [update],
  );
  return {
    status,
    run,
    selected,
    select,
    note: note?.id === selected ? note : undefined,
    error,
    setError,
    sending,
    update,
  };
}
type Session = ReturnType<typeof useSession>;

function Controls({
  session,
  compact = false,
}: {
  session: Session;
  compact?: boolean;
}) {
  const { status: s, run, sending } = session;
  if (!s?.phase || s.phase === "installing") return null;
  const control = (op: string) => void run("control", { op, id: s.id });
  return (
    <div className="meeting-record">
      <div className="meeting-state" role="status">
        {s.phase === "recording" ? (
          <AudioLines size={17} />
        ) : (
          <LoaderCircle size={15} className="spinning" />
        )}
        <strong>
          {s.paused && s.phase === "recording" ? "Paused" : phaseNames[s.phase]}
        </strong>{" "}
        {s.phase !== "summarizing" && time(s.seconds * 1000)}
      </div>
      {s.phase === "recording" && (
        <div className="meeting-actions">
          <button
            disabled={sending}
            aria-label={s.muted ? "Unmute microphone" : "Mute microphone"}
            title={s.muted ? "Unmute microphone" : "Mute microphone"}
            onClick={() => control("mute")}
          >
            {s.muted ? <MicOff size={16} /> : <Mic size={16} />}
          </button>
          <button disabled={sending} onClick={() => control("pause")}>
            {s.paused ? <Play size={15} /> : <Pause size={15} />}
            {s.paused ? "Resume" : "Pause"}
          </button>
          <button
            disabled={sending}
            className="m-primary"
            onClick={() => control("stop")}
          >
            <Square size={12} fill="currentColor" />
            Stop
          </button>
          {!compact && (
            <button onClick={() => void run("popup")}>
              <PanelLeftOpen size={16} />
              Pop out
            </button>
          )}
        </div>
      )}
    </div>
  );
}

function Turns({
  note,
  live,
  session,
  compact = false,
}: {
  session?: Session;
  note?: Meeting;
  live: boolean;
  compact?: boolean;
}) {
  const box = useRef<HTMLDivElement>(null);
  const [follow, setFollow] = useState(true);
  const n = note?.turns.length ?? 0;
  useEffect(() => {
    if (live && follow && box.current)
      box.current.scrollTop = box.current.scrollHeight;
  }, [live, follow, n]);
  const [count, show] = useState(100);
  const list = note?.turns ?? [];
  const [edit, setEdit] = useState(-1);
  const ids =
    edit === -1
      ? []
      : Array.from(new Set(list.map((t) => t.speaker).filter((id) => id > 0)));
  const next = Math.max(0, ...ids) + 1;
  const visible = live ? list.slice(-count) : list.slice(0, count);
  return (
    <>
      <div
        className="meeting-turns"
        ref={box}
        onScroll={(e) => {
          const b = e.currentTarget;
          setFollow(b.scrollHeight - b.clientHeight - b.scrollTop < 48);
        }}
      >
        {!n && (
          <p className="meeting-empty">
            {live
              ? "Speaker labels and text will appear as speech is processed."
              : "No transcript yet."}
          </p>
        )}
        {visible.map((t, index) => (
          <article key={t.start + ":" + t.speaker}>
            <div>
              <strong>{speaker(note!, t.speaker)}</strong>
              {session && note && !live && t.speaker !== 0 && (
                <button
                  className="meeting-edit"
                  title="Correct speaker"
                  aria-label={"Correct speaker at " + time(t.start)}
                  onClick={() => setEdit(index === edit ? -1 : index)}
                >
                  <Pencil size={13} />
                </button>
              )}
              <time>{time(t.start)}</time>
            </div>
            {session && note && index === edit && (
              <div className="meeting-fix">
                <Dropdown
                  label="Assign this turn"
                  value={String(t.speaker)}
                  options={[
                    ...(t.speaker < 0
                      ? [
                          {
                            value: String(t.speaker),
                            label: speaker(note, t.speaker),
                          },
                        ]
                      : []),
                    ...ids.map((id) => ({
                      value: String(id),
                      label: speaker(note, id),
                    })),
                    { value: String(next), label: "New speaker" },
                  ]}
                  disabled={session.sending}
                  onChange={(value) => {
                    if (Number(value) === t.speaker) return;
                    void session
                      .run("reassign", {
                        id: note.id,
                        index,
                        speaker: Number(value),
                      })
                      .then((ok) => {
                        if (ok) setEdit(-1);
                      });
                  }}
                />
                <small>Changing this turn clears the summary.</small>
              </div>
            )}
            <p>{t.text}</p>
          </article>
        ))}
        {!live && n > count && (
          <button onClick={() => show(count + 100)}>Show more</button>
        )}
      </div>
      {live && !follow && !compact && (
        <button onClick={() => setFollow(true)}>Jump to live</button>
      )}
    </>
  );
}

export function MeetingPopup() {
  const session = useSession(true);
  const id = session.status?.id;
  useEffect(() => {
    if (session.status && !session.status.phase)
      void api("meeting_popup_close");
  }, [session.status]);
  return (
    <div className="meeting-popup">
      <Controls session={session} compact />
      <Turns note={session.note} live compact />
      {session.error || session.status?.error ? (
        <p role="alert">{session.error || session.status?.error}</p>
      ) : null}
      {id && (
        <button onClick={() => void api("meeting_popup_close")}>
          Hide transcript
        </button>
      )}
    </div>
  );
}

function ModelPicker({
  session,
  kind,
  current,
  select,
}: {
  session: Session;
  kind: Model["kind"];
  current: string;
  select: (v: string) => void;
}) {
  const { status: s, run, sending } = session;
  const list = s?.models.filter((m) => m.kind === kind) ?? [];
  const model = list.find((m) => m.id === current);
  if (!s || !model) return null;
  const installing = s.phase === "installing" && s.id === current;
  return (
    <div className="meeting-model">
      <div>
        <b>{kind === "speaker" ? "Speaker diarization" : "Summarizer"}</b>
        <p>
          {kind === "speaker"
            ? "Pyannote segmentation + voice embeddings"
            : "English meeting notes without a system prompt"}
        </p>
      </div>
      <Dropdown
        label={kind === "speaker" ? "Speaker model" : "Summary model"}
        disabled={!!s.phase}
        value={current}
        options={list.map((m) => ({ value: m.id, label: m.name }))}
        onChange={select}
      />
      <div className="m-install">
        {model.installed ? (
          <span>
            <Check size={15} />
            Installed
          </span>
        ) : installing ? (
          <button
            onClick={() => void run("control", { id: current, op: "stop" })}
          >
            <LoaderCircle className="spinning" size={14} />
            {model.bytes
              ? Math.floor((100 * model.bytes) / model.size) + "%"
              : "Setup"}{" "}
            <X size={14} />
          </button>
        ) : (
          <button
            disabled={!!s.phase || sending}
            aria-label={"Download " + model.name}
            onClick={() => void run("install", { id: current })}
          >
            <Download size={15} />
            {sizeLabel(model.size)}
          </button>
        )}
      </div>
    </div>
  );
}

function SpeakerEditor({
  suggestion,
  note,
  session,
  id,
}: {
  note: Meeting;
  session: Session;
  id: number;
  suggestion?: string;
}) {
  const [name, setName] = useState(note.names[id] ?? "");
  const t = note.turns
    .filter((x) => x.speaker === id)
    .reduce<Turn | undefined>(
      (best, x) =>
        !best || x.end - x.start > best.end - best.start ? x : best,
      undefined,
    );
  const play = async () => {
    if (!t) return;
    const ctx = new AudioContext();
    try {
      const samples = await api<number[]>("meeting_clip", {
        id: note.id,
        index: note.turns.indexOf(t),
      });
      const buf = ctx.createBuffer(1, samples.length, 16000);
      buf.getChannelData(0).set(samples.map((n) => n / 32768));
      const source = ctx.createBufferSource();
      source.buffer = buf;
      source.connect(ctx.destination);
      source.onended = () => void ctx.close();
      source.start();
    } catch (e) {
      void ctx.close();
      session.setError(String(e));
    }
  };
  return (
    <form
      className="meeting-person"
      onSubmit={(e) => {
        e.preventDefault();
        void session.run("rename", {
          id: note.id,
          speaker: id,
          name: name.trim(),
        });
      }}
    >
      <strong>{id === 0 ? "You" : "Speaker " + id}</strong>
      {note.audio && (
        <button
          type="button"
          onClick={() => void play()}
          title="Play voice sample"
        >
          <Play size={13} />
        </button>
      )}
      {suggestion && !note.names[id] && !name && (
        <button
          type="button"
          className="text-button"
          onClick={() => setName(suggestion)}
        >
          Use {suggestion}
        </button>
      )}
      <input
        placeholder="Display name"
        aria-label={"Name for speaker " + id}
        value={name}
        maxLength={48}
        onChange={(e) => setName(e.target.value)}
      />
      <button
        disabled={session.sending || name.trim() === (note.names[id] ?? "")}
      >
        Apply
      </button>
    </form>
  );
}

function People({ note, session }: { note: Meeting; session: Session }) {
  const [matches, setMatches] = useState<Map<number, string>>();
  const captions = useRef<HTMLTextAreaElement>(null);
  const busy = !!session.status?.phase;
  const ids = Array.from(new Set(note.turns.map((t) => t.speaker))).filter(
    (i) => i >= 0,
  );
  return (
    <div className="panel meeting-people">
      <p>
        {busy
          ? "Review names after transcription finishes."
          : "Listen to each voice and apply a name across the meeting. Renaming clears the summary so you can regenerate it."}
      </p>
      {!busy && ids.some((i) => i > 0 && !note.names[i]) && (
        <details className="meeting-match">
          <summary>Match names from a transcript</summary>
          <p>
            Paste labelled lines from Meet or a WebVTT file. Matching runs
            locally. Review suggestions before applying them.
          </p>
          <textarea
            rows={4}
            maxLength={500000}
            ref={captions}
            placeholder="Alex: I will book the conference room for Monday."
            aria-label="Named transcript"
          />
          <button
            onClick={() => {
              if (!captions.current) return;
              setMatches(
                suggestNames(
                  note.turns,
                  captions.current.value,
                  Object.values(note.names),
                ),
              );
              captions.current.value = "";
            }}
          >
            Suggest names
          </button>
          {matches && !matches.size && (
            <p role="status">
              No clear match. Try longer labelled excerpts or name the voices
              below.
            </p>
          )}
        </details>
      )}
      <fieldset disabled={busy}>
        {ids.map((id) => (
          <SpeakerEditor
            key={id}
            id={id}
            note={note}
            session={session}
            suggestion={matches?.get(id)}
          />
        ))}
      </fieldset>
    </div>
  );
}

function CheckTranscript({ note }: { note: Meeting }) {
  const [query, setQuery] = useState("");
  const [count, show] = useState(5);
  const words = query.toLowerCase().trim().split(/\s+/);
  const matches: { label: string; time?: string; text: string }[] = [];
  if (query.trim()) {
    if (note.transcript !== undefined) {
      const lines = note.transcript.split(/\r\n?|\n/);
      for (const [i, text] of lines.entries()) {
        const content = text.toLowerCase();
        if (words.every((w) => content.includes(w)))
          matches.push({ label: "Line " + (i + 1), text });
        if (matches.length > count) break;
      }
    } else {
      for (const t of note.turns) {
        const label = speaker(note, t.speaker);
        const content = (label + " " + t.text).toLowerCase();
        if (words.every((w) => content.includes(w)))
          matches.push({ label, time: time(t.start), text: t.text });
        if (matches.length > count) break;
      }
    }
  }
  return (
    <section className="panel meeting-check">
      <p>
        Generated notes can misattribute tasks. Check them against the
        transcript.
      </p>
      <input
        type="search"
        aria-label="Check against transcript"
        placeholder="Search the transcript for a name, task or date"
        value={query}
        onChange={(e) => {
          setQuery(e.target.value);
          show(5);
        }}
      />
      {query.trim() && (
        <div className="meeting-turns">
          {!matches.length && (
            <p role="status">
              {note.transcript ? "No matching lines." : "No matching turns."}{" "}
              Try fewer words.
            </p>
          )}
          {matches.slice(0, count).map((t, i) => (
            <article key={i}>
              <div>
                <strong>{t.label}</strong>
                {t.time && <time>{t.time}</time>}
              </div>
              <p>{t.text}</p>
            </article>
          ))}
          {matches.length > count && (
            <button onClick={() => show(count + 10)}>More matches</button>
          )}
        </div>
      )}
    </section>
  );
}

function GeneratedNotes({ note }: { note: Meeting }) {
  const text = note.summary;
  if (!text)
    return (
      <div className="panel meeting-notes">
        {note.transcript
          ? "Generate notes from your saved transcript."
          : "Generate notes after transcription. Check speaker names first for better attribution."}
      </div>
    );
  return (
    <>
      <div className="panel meeting-notes">
        {text.split(/\r?\n/).map((line, i) => {
          if (!line.trim()) return null;
          const content = line
            .replace(/^#{1,6}\s+/, "")
            .replace(/^[-*]\s+/, "\u2022 ")
            .split(/\*\*(.+?)\*\*/g)
            .map((t, j) => (j % 2 ? <strong key={j}>{t}</strong> : t));
          return /^#{1,6}\s+/.test(line) ? (
            <h3 key={i}>{content}</h3>
          ) : (
            <p key={i}>{content}</p>
          );
        })}
      </div>
      <CheckTranscript note={note} />
    </>
  );
}

function Detail({ session, setup }: { session: Session; setup: string }) {
  const { note, status: s, select, run, sending } = session;
  const [tab, setTab] = useState<"Transcript" | "Summary" | "Speakers">(
    "Transcript",
  );
  const [confirm, ask] = useState("");
  const [copied, copy] = useState(false);
  useEffect(() => {
    if (note?.summary) setTab("Summary");
  }, [note?.summary]);
  if (!note || !s)
    return s && !s.phase ? (
      <button onClick={() => select("")}>All meetings</button>
    ) : (
      <p>Opening meeting...</p>
    );
  const busy = !!s.phase;
  const imported = note.transcript !== undefined;
  const hasText =
    tab === "Summary" ? !!note.summary : imported || !!note.turns.length;
  async function copyText() {
    try {
      await navigator.clipboard.writeText(
        tab === "Summary" ? note!.summary : transcript(note!),
      );
      copy(true);
      window.setTimeout(() => copy(false), 1800);
    } catch {
      session.setError("Select the text to copy it manually.");
    }
  }
  return (
    <div className="meeting-detail">
      {!busy && (
        <button className="text-button" onClick={() => select("")}>
          <ArrowLeft size={14} /> All meetings
        </button>
      )}
      <h2>{note.title}</h2>
      <p>
        {new Date(Number(note.id)).toLocaleString()} /{" "}
        {imported
          ? "Imported transcript"
          : time(note.duration) + " / " + note.turns.length + " turns"}
      </p>
      <div className="meeting-tabs">
        {(["Transcript", "Summary", "Speakers"] as const)
          .filter((name) => !imported || name !== "Speakers")
          .map((name) => (
            <button
              key={name}
              aria-pressed={name === tab}
              onClick={() => setTab(name)}
            >
              {name}
            </button>
          ))}
        {tab !== "Speakers" && hasText && (
          <button className="text-button" onClick={() => void copyText()}>
            <Copy size={13} />
            {copied ? "Copied" : "Copy"}
          </button>
        )}
      </div>
      {tab === "Transcript" ? (
        imported ? (
          <div className="panel meeting-notes meeting-original">
            {note.transcript}
          </div>
        ) : (
          <Turns
            note={note}
            live={busy && !note.complete}
            session={!busy && note.complete ? session : undefined}
          />
        )
      ) : tab === "Speakers" ? (
        <People note={note} session={session} />
      ) : (
        <GeneratedNotes note={note} />
      )}
      {!busy && imported && setup && (
        <div className="panel meeting-hint">Transcript saved. {setup}</div>
      )}
      {!busy && (
        <div className="meeting-actions">
          {note.complete ? (
            <button
              className="m-primary"
              disabled={sending || (imported && !!setup)}
              onClick={() => void run("summarize", { id: note.id })}
            >
              {note.summary ? "Regenerate notes" : "Generate notes"}
            </button>
          ) : (
            note.audio && (
              <button onClick={() => void run("retry", { id: note.id })}>
                Retry transcription
              </button>
            )
          )}
          {note.audio && note.complete && (
            <button onClick={() => ask("remove_audio")}>Remove audio</button>
          )}
          <button onClick={() => ask("delete")}>
            <Trash2 size={14} />
            Delete meeting
          </button>
        </div>
      )}
      {confirm && (
        <div className="meeting-actions" role="alert">
          {confirm === "delete"
            ? imported
              ? "Permanently delete this transcript and its notes?"
              : "Permanently delete the recording, transcript and notes?"
            : "Permanently remove audio? Text and notes will stay."}
          <button onClick={() => ask("")}>Cancel</button>
          <button
            onClick={async () => {
              if (await run(confirm, { id: note.id })) {
                if (confirm === "delete") select("");
                ask("");
              }
            }}
          >
            Confirm
          </button>
        </div>
      )}
    </div>
  );
}

function useSaved(key: string, fallback: string) {
  const [v, set] = useState(
    () => localStorage.getItem("meet." + key) ?? fallback,
  );
  return [
    v,
    (value: string) => {
      set(value);
      localStorage.setItem("meet." + key, value);
    },
  ] as const;
}
const maxTranscriptBytes = 512 * 1024;

export function Meetings({
  draft,
  devices,
  goModels,
  active,
}: {
  draft: Snapshot;
  devices: Devices;
  goModels: () => void;
  active: (value: boolean) => void;
}) {
  const session = useSession();
  const {
    status: s,
    run,
    error,
    sending,
    selected,
    select,
    setError,
  } = session;
  const [title, setTitle] = useState("");
  const [importing, setImporting] = useState(false);
  const [text, setText] = useState("");
  const [reading, setReading] = useState(false);
  const textFile = useRef<HTMLInputElement>(null);
  const tooLarge =
    text.length > maxTranscriptBytes ||
    (text.length > maxTranscriptBytes / 3 &&
      new TextEncoder().encode(text).length > maxTranscriptBytes);
  const [name, setName] = useSaved("name", "");
  const [source, setSource] = useSaved("source", "");
  const [popup, setPopup] = useSaved("popup", "off");
  const [speakerModel, setSpeaker] = useSaved("speaker", "wespeaker");
  const [summary, setSummary] = useSaved("summary", "lfm-transcript");
  const [auto, setAuto] = useSaved("auto", "on");
  const [items, setItems] = useState<Item[]>([]);
  const [query, search] = useState("");
  const windows = !draft.platform || draft.platform === "windows";
  const inputs = windows ? devices.outputs : devices.inputs;
  const canRecord = windows
    ? !source || inputs.some((d) => d.id === source)
    : !!source &&
      inputs.some(
        (d) =>
          d.id === source &&
          !d.isDefault &&
          d.id !== draft.preferences.microphone,
      );
  const model = s?.models.find((m) => m.id === speakerModel);
  const setup = (id: string) =>
    [
      !s?.models.some(
        (m) => m.id === id && m.kind === "summary" && m.installed,
      ) && "Download the summarizer under Meetings → Meeting models.",
      windows &&
        !draft.llamaServer &&
        "Install llama.cpp under Models → Cleanup.",
    ]
      .filter(Boolean)
      .join(" ");
  const ready = !setup(summary);
  const busy = !!s?.phase;
  const recording = busy && s.phase !== "installing";
  useEffect(() => {
    if (s) active(!!s.phase && s.phase !== "installing");
  }, [s?.phase, active]);
  useEffect(() => {
    if (busy || selected) return;
    let done = false;
    void api<Item[]>("meeting_list")
      .then((v) => {
        if (!done) setItems(v ?? []);
      })
      .catch((e) => setError(String(e)));
    return () => {
      done = true;
    };
  }, [busy, selected, s?.revision]);
  async function loadText(file: File) {
    setError("");
    if (file.size > maxTranscriptBytes) {
      setError("Choose a transcript up to 512 KB.");
      return;
    }
    setReading(true);
    try {
      const input = new TextDecoder("utf-8", { fatal: true }).decode(
        await file.arrayBuffer(),
      );
      if (input.includes("\0")) throw Error();
      if (!input.trim()) {
        setError("This file is empty. Choose another transcript.");
        return;
      }
      setText(input);
      setTitle((previous) =>
        previous.trim()
          ? previous
          : file.name.replace(/\.[^.]+$/, "").slice(0, 100),
      );
    } catch {
      setError("Choose a UTF-8 text file or paste the transcript instead.");
    } finally {
      setReading(false);
    }
  }

  async function importTranscript() {
    const id = await run("import_transcript", {
      title: title.trim() || "Transcript " + new Date().toLocaleDateString(),
      transcript: text,
      summary,
    });
    if (typeof id !== "string") return;
    setText("");
    setTitle("");
    select(id);
    if (ready) await run("summarize", { id });
  }

  async function begin(file: boolean) {
    try {
      const wav = file ? await chooseFile("wav") : "";
      if (file && !wav) return;
      const id = await run("begin", {
        title:
          title.trim() ||
          (wav ? fileName(wav) : "Meeting " + new Date().toLocaleDateString()),
        name,
        source,
        wav,
        speaker: speakerModel,
        summary,
        automatic: !!ready && auto === "on",
      });
      if (typeof id === "string") {
        setTitle("");
        if (!file && popup === "on") await run("popup");
      }
    } catch (e) {
      setError(String(e));
    }
  }
  return (
    <div className="meetings">
      {(error || s?.error) && (
        <p className="meeting-warning" role="alert">
          {error || s?.error}
        </p>
      )}
      {recording && <Controls session={session} />}
      {selected ? (
        <Detail
          session={session}
          key={selected}
          setup={setup(session.note?.summaryModel ?? summary)}
        />
      ) : (
        <>
          <section className="meeting-start panel">
            <div
              className="meeting-tabs meeting-modes"
              role="group"
              aria-label="Meeting source"
            >
              <button
                aria-pressed={!importing}
                disabled={reading || sending}
                onClick={() => {
                  setImporting(false);
                  setError("");
                }}
              >
                <AudioLines size={16} /> Record or import WAV
              </button>
              <button
                aria-pressed={importing}
                disabled={reading || sending}
                onClick={() => {
                  setImporting(true);
                  setError("");
                }}
              >
                <FileText size={16} /> Import transcript
              </button>
            </div>
            <div className="meeting-title">
              <input
                aria-label="Meeting title"
                placeholder="Untitled meeting"
                value={title}
                maxLength={100}
                onChange={(e) => setTitle(e.target.value)}
              />
            </div>
            {importing ? (
              <>
                <div className="meeting-import">
                  <div className="meeting-actions">
                    <label htmlFor="meeting-transcript">Transcript</label>
                    <input
                      hidden
                      ref={textFile}
                      type="file"
                      accept=".txt,.md,.vtt,.srt"
                      aria-label="Transcript file"
                      onChange={(event) => {
                        const file = event.currentTarget.files?.[0];
                        event.currentTarget.value = "";
                        if (file) void loadText(file);
                      }}
                    />
                    <button
                      className="text-button"
                      disabled={reading || sending || busy}
                      onClick={() => textFile.current?.click()}
                    >
                      <Upload size={14} />{" "}
                      {reading ? "Reading…" : "Open text file"}
                    </button>
                  </div>
                  <textarea
                    id="meeting-transcript"
                    value={text}
                    disabled={reading || sending}
                    aria-describedby="transcript-help"
                    aria-invalid={tooLarge}
                    placeholder={
                      "Paste your meeting transcript here.\n\nAlex: Let’s launch on Friday.\nPriya: I’ll send the release notes on Thursday."
                    }
                    onChange={(e) => {
                      setText(e.target.value);
                      setError("");
                    }}
                    spellCheck={false}
                  />
                  <p id="transcript-help" role={tooLarge ? "alert" : undefined}>
                    {tooLarge
                      ? "This transcript exceeds 512 KB. Shorten it before continuing."
                      : "TXT, Markdown, VTT or SRT · Up to 512 KB · Names and timestamps are optional."}
                  </p>
                </div>
                <div className="meeting-launch">
                  <p>
                    {ready
                      ? "Your transcript and notes are saved on this device."
                      : "Save now and generate notes later. " + setup(summary)}
                  </p>
                  <button
                    className="m-primary"
                    disabled={
                      !s ||
                      busy ||
                      sending ||
                      reading ||
                      !text.trim() ||
                      tooLarge
                    }
                    onClick={() => void importTranscript()}
                  >
                    <FileText size={15} />{" "}
                    {ready ? "Generate notes" : "Save transcript"}
                  </button>
                </div>
              </>
            ) : (
              <>
                <Row
                  label="Your microphone"
                  detail={
                    devices.inputs.find(
                      (d) => d.id === draft.preferences.microphone,
                    )?.name || "Default input from Preferences"
                  }
                >
                  <input
                    value={name}
                    placeholder="Your name"
                    maxLength={48}
                    aria-label="Your name"
                    onChange={(e) => setName(e.target.value)}
                  />
                </Row>
                <Row
                  label="Meeting audio"
                  detail={
                    windows
                      ? "All sounds on this output will be captured."
                      : "Choose a separate monitor or virtual input."
                  }
                >
                  <Dropdown
                    label="Meeting audio"
                    value={source || "default"}
                    onChange={(v) => setSource(v === "default" ? "" : v)}
                    options={[
                      {
                        value: "default",
                        label: windows
                          ? "Default system audio"
                          : "Choose monitor input",
                      },
                      ...inputs
                        .filter(
                          (d) =>
                            windows ||
                            (!d.isDefault &&
                              d.id !== draft.preferences.microphone),
                        )
                        .map((d) => ({ value: d.id, label: d.name })),
                    ]}
                  />
                </Row>
                <Row
                  label="Floating transcript"
                  detail="Display speaker turns in a small always-on-top window."
                >
                  <Toggle
                    label="Floating transcript"
                    checked={popup === "on"}
                    onChange={(v) => setPopup(v ? "on" : "off")}
                  />
                </Row>
                <Row
                  label="Automatic summary"
                  detail={
                    ready
                      ? "Generate notes locally after transcription."
                      : "Set up the summarizer below or generate notes later."
                  }
                >
                  <Toggle
                    label="Automatic summary"
                    disabled={!ready}
                    checked={!!ready && auto === "on"}
                    onChange={(v) => setAuto(v ? "on" : "off")}
                  />
                </Row>
                <div className="meeting-launch">
                  <p>
                    Get everyone's permission first. Your mic records even if
                    muted in the call. Use headphones to avoid echo.
                  </p>
                  <div className="meeting-actions">
                    <button
                      disabled={busy || sending || !model?.installed}
                      onClick={() => void begin(true)}
                    >
                      <FileAudio size={15} />
                      Import WAV
                    </button>
                    <button
                      className="m-primary"
                      disabled={
                        busy || sending || !model?.installed || !canRecord
                      }
                      onClick={() => void begin(false)}
                    >
                      <Mic size={15} />
                      Start recording
                    </button>
                  </div>
                </div>
              </>
            )}
          </section>
          <Section
            title="Meeting models"
            icon={AudioLines}
            action={
              <div style={{ display: "flex", gap: 10, alignItems: "center" }}>
                <button
                  className="text-button"
                  disabled={!!session.status?.phase}
                  onClick={() => {
                    void api<{ count: number }>("meeting_refresh_catalog")
                      .then(() => {
                        setError("");
                        session.update();
                      })
                      .catch((e) => setError(String(e)));
                  }}
                >
                  <RefreshCw size={13} /> Refresh list
                </button>
                <button className="text-button" onClick={goModels}>
                  Speech and engines <ChevronRight size={14} />
                </button>
              </div>
            }
          >
            {!importing && (
              <ModelPicker
                kind="speaker"
                current={speakerModel}
                select={setSpeaker}
                session={session}
              />
            )}
            <ModelPicker
              kind="summary"
              current={summary}
              select={setSummary}
              session={session}
            />
            <div className="meeting-hint">
              {importing
                ? "Text imports skip audio capture, transcription and speaker detection. "
                : "Uses your selected transcriber. "}
              {!importing && model && !model.installed && (
                <>
                  Install a speaker model first. Setup needs{" "}
                  <button
                    className="text-button"
                    onClick={() =>
                      void api("uv_setup").catch((e) => setError(String(e)))
                    }
                  >
                    uv
                  </button>{" "}
                  and downloads an isolated Python runtime plus 7 MB of
                  segmentation weights.{" "}
                </>
              )}
              {windows &&
                !importing &&
                !draft.llamaServer &&
                "For summaries, install llama.cpp from Models / Cleanup. "}
              {importing
                ? "Keep speaker names in the text for better attribution."
                : "Audio, transcripts and notes stay on this device until you remove them."}
            </div>
          </Section>
          <Section
            title="Saved meetings"
            icon={UsersRound}
            action={
              items.length > 0 ? (
                <input
                  type="search"
                  aria-label="Find meeting"
                  value={query}
                  placeholder="Search by title"
                  onChange={(e) => search(e.target.value)}
                />
              ) : null
            }
          >
            {!items.length && (
              <p className="meeting-empty">
                Your recordings and imported meetings will appear here.
              </p>
            )}
            {items
              .filter((item) =>
                item.title.toLowerCase().includes(query.toLowerCase()),
              )
              .map((item) => (
                <button
                  className="meeting-item"
                  key={item.id}
                  onClick={() => select(item.id)}
                >
                  <span>{item.title}</span>
                  <time>
                    {new Date(Number(item.id)).toLocaleDateString()} /{" "}
                    {item.imported
                      ? "Transcript"
                      : item.complete
                        ? time(item.duration)
                        : "Incomplete"}
                  </time>
                  <ChevronRight size={15} />
                </button>
              ))}
          </Section>
        </>
      )}
    </div>
  );
}
