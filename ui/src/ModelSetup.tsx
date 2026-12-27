import { useEffect, useRef, useState } from "react";
import { AudioLines, Check, Download, Sparkles } from "lucide-react";
import { api, sizeLabel, type Library, type ModelKind } from "./api";
import "./ModelSetup.css";

const recommendations = {
  speech: "parakeet-unified-en-0.6b",
  cleanup: "wisprbroke-qwen3-0-6b-15dae81baf618ee4",
};

type Choice = {
  kind: ModelKind;
  name: string;
  size: number;
  request: {
    kind: ModelKind;
    model: number;
    variant: number;
    id: string;
    sha256: string;
  };
};

async function recommendation(kind: ModelKind): Promise<Choice | undefined> {
  const library = await api<Library>("models", { kind });
  const item = library.catalog.find(
    (entry) => entry.model.id === recommendations[kind],
  );
  if (!item) return;
  const variant = item.variants.findIndex((file) => file.quant === "Q8_0");
  const file = item.variants[variant];
  if (!file) return;
  return {
    kind,
    name: item.model.name,
    size: file.size,
    request: {
      kind,
      model: item.index,
      variant,
      id: item.model.id,
      sha256: file.sha256,
    },
  };
}

export function ModelSetup({
  select,
  close,
  browse,
  needsEngine,
}: {
  select: (kind: ModelKind, path: string) => void;
  close: () => void;
  browse: (kind: ModelKind) => void;
  needsEngine: boolean;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [choices, setChoices] = useState<Choice[]>();
  const [installed, setInstalled] = useState<ModelKind[]>([]);
  const [active, setActive] = useState<ModelKind>();
  const [progress, setProgress] = useState(0);
  const [error, setError] = useState("");
  const cancelled = useRef(false);

  useEffect(() => {
    const element = dialog.current!;
    element.showModal();
    let disposed = false;
    Promise.all([recommendation("speech"), recommendation("cleanup")])
      .then((items) => {
        if (!disposed)
          setChoices(items.filter((item): item is Choice => !!item));
      })
      .catch((e) => {
        if (!disposed) setError(String(e));
      });
    return () => {
      disposed = true;
      element.close();
    };
  }, []);

  async function download(queue: Choice[]) {
    cancelled.current = false;
    setError("");
    try {
      for (const choice of queue) {
        if (cancelled.current) break;
        setActive(choice.kind);
        setProgress(0);
        await api("download_start", choice.request);
        while (true) {
          const state = await api<{
            complete: boolean;
            path?: string;
            done: number;
            total: number;
          } | null>("download_poll", { kind: choice.kind });
          if (!state) throw Error("Download stopped. Try again.");
          if (state.complete) {
            if (!state.path) throw Error("Missing download path.");
            select(choice.kind, state.path);
            setInstalled((previous) => [...previous, choice.kind]);
            break;
          }
          setProgress(
            Math.floor((100 * state.done) / (state.total || choice.size)),
          );
          await new Promise((resolve) => window.setTimeout(resolve, 500));
        }
      }
    } catch (e) {
      if (!cancelled.current) setError(String(e));
    } finally {
      setActive(undefined);
    }
  }
  const pending =
    choices?.filter((item) => !installed.includes(item.kind)) ?? [];
  const engine = installed.includes("cleanup") && needsEngine;
  return (
    <dialog
      className="model-setup"
      ref={dialog}
      aria-labelledby="setup-title"
      onCancel={(event) => {
        event.preventDefault();
        if (!active) close();
      }}
    >
      <h2 id="setup-title">Recommended models</h2>
      <p>
        Download a model to use it offline. Each download is selected
        automatically.
      </p>
      {!choices && !error && <p>Loading models…</p>}
      {choices?.map((choice) => {
        const speech = choice.kind === "speech";
        const done = installed.includes(choice.kind);
        return (
          <div className="setup-choice" key={choice.kind}>
            {speech ? <AudioLines size={22} /> : <Sparkles size={22} />}
            <div>
              <strong>{choice.name}</strong>
              <p>
                {speech ? "English dictation" : "Text cleanup"} · Q8_0 ·{" "}
                {sizeLabel(choice.size)}
              </p>
            </div>
            {done ? (
              <span>
                <Check size={14} /> Selected
              </span>
            ) : active === choice.kind ? (
              <span role="status">{progress}%</span>
            ) : (
              <button
                disabled={!!active}
                aria-label={"Download " + choice.name}
                onClick={() => void download([choice])}
              >
                <Download size={16} />
                Download
              </button>
            )}
          </div>
        );
      })}
      {choices && choices.length < 2 && (
        <p>Browse Models for other available downloads.</p>
      )}
      {needsEngine && (
        <p>Cleanup also needs llama.cpp. Install it in Models → Cleanup.</p>
      )}
      {error && <p role="alert">{error}</p>}
      <div className="setup-actions">
        {active ? (
          <button
            onClick={() => {
              cancelled.current = true;
              void api("download_cancel").catch((e) => setError(String(e)));
            }}
          >
            Cancel download
          </button>
        ) : (
          <>
            <button onClick={close}>
              {installed.length ? "Done" : "Later"}
            </button>
            <button onClick={() => browse(engine ? "cleanup" : "speech")}>
              {engine ? "Set up cleanup" : "Browse models"}
            </button>
            {pending.length === 2 && (
              <button
                className="setup-primary"
                onClick={() => void download(pending)}
              >
                Download both
              </button>
            )}
          </>
        )}
      </div>
    </dialog>
  );
}
