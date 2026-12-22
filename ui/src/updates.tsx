import { useEffect, useState } from "react";
import { ExternalLink, LoaderCircle } from "lucide-react";
import { api, sizeLabel } from "./api";

type Release = { version: string; size: number };
type Phase =
  | "idle"
  | "checking"
  | "current"
  | "available"
  | "downloading"
  | "ready"
  | "installing"
  | "launched";

// Keep the transfer alive across navigation in Settings.
export function useUpdates(flush: () => Promise<boolean>) {
  const [phase, setPhase] = useState<Phase>("idle");
  const [release, setRelease] = useState<Release>();
  const [bytes, setBytes] = useState(0);
  const [error, setError] = useState("");
  const [cancelling, setCancelling] = useState(false);

  useEffect(() => {
    if (phase !== "downloading") return;
    let active = true;
    const timer = window.setInterval(() => {
      void api<number>("update_progress")
        .then((n) => {
          if (active) setBytes(n);
        })
        .catch(() => {});
    }, 350);
    return () => {
      active = false;
      window.clearInterval(timer);
    };
  }, [phase]);

  async function check() {
    setError("");
    setRelease(undefined);
    setPhase("checking");
    try {
      const next = await api<Release | null>("update_check");
      setRelease(next ?? undefined);
      setPhase(next ? "available" : "current");
    } catch (e) {
      setError(String(e));
      setPhase("idle");
    }
  }
  async function download() {
    setBytes(0);
    setError("");
    setCancelling(false);
    setPhase("downloading");
    try {
      await api("update_download");
      setPhase("ready");
    } catch (e) {
      setPhase("available");
      setError(String(e));
    }
  }
  async function install() {
    setError("");
    setPhase("installing");
    try {
      if (!(await flush()))
        throw new Error("Save your changes before updating.");
      await api("update_install");
      setPhase("launched");
    } catch (e) {
      setPhase("ready");
      setError(String(e));
    }
  }
  const busy = phase === "checking" || phase === "installing";
  const progress = release
    ? Math.min(100, Math.floor((bytes * 100) / release.size))
    : 0;
  return (
    <div className="software-update">
      <div role="status">
        {phase === "idle" && "Check GitHub for a newer Windows version."}
        {phase === "checking" && "Checking GitHub for updates..."}
        {phase === "current" && "Wispr Broke is up to date."}
        {release && (
          <strong>
            Wispr Broke v{release.version} · {sizeLabel(release.size)}
          </strong>
        )}
        {phase === "available" && (
          <p>Windows x64 installer. You choose when to install.</p>
        )}
        {phase === "downloading" && (
          <>
            <progress aria-label="Update download" max={100} value={progress} />
            <p>
              {cancelling
                ? "Cancelling..."
                : progress === 100
                  ? "Verifying installer..."
                  : "Downloading " + progress + "%"}
            </p>
          </>
        )}
        {phase === "ready" && (
          <p>
            Download verified. Wispr Broke will close and Windows Installer will
            open. Reopen the app from Start after setup. Portable and source
            copies stay separate.
          </p>
        )}
        {phase === "installing" && (
          <p>Verifying and opening Windows Installer...</p>
        )}
        {phase === "launched" && <p>Finish setup in Windows Installer.</p>}
      </div>
      {error && <p role="alert">{error}</p>}
      <div className="update-actions">
        {busy && <LoaderCircle size={16} className="spinning" />}
        {(phase === "idle" || phase === "current") && (
          <button onClick={check}>Check for updates</button>
        )}
        {phase === "available" && (
          <button className="primary" onClick={download}>
            Download update
          </button>
        )}
        {phase === "downloading" && (
          <button
            disabled={cancelling}
            onClick={() => {
              setCancelling(true);
              void api("update_cancel").catch((e) => {
                setError(String(e));
                setCancelling(false);
              });
            }}
          >
            Cancel download
          </button>
        )}
        {phase === "ready" && (
          <>
            <button className="primary" onClick={install}>
              Quit and install
            </button>
            <button
              onClick={() => {
                setError("");
                setPhase("idle");
              }}
            >
              Later
            </button>
          </>
        )}
        {!busy && phase !== "downloading" && (
          <button
            className="text-button"
            onClick={() =>
              void api("open", { target: "releases" }).catch((e) =>
                setError(String(e)),
              )
            }
          >
            Release notes <ExternalLink size={12} />
          </button>
        )}
      </div>
    </div>
  );
}
