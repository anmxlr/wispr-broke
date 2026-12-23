import {
  useEffect,
  useRef,
  useState,
  type ReactNode,
  type KeyboardEvent,
} from "react";
import * as Select from "@radix-ui/react-select";
import * as Switch from "@radix-ui/react-switch";
import * as Tooltip from "@radix-ui/react-tooltip";
import { Check, ChevronDown, ChevronUp, Info, RotateCcw } from "lucide-react";
import { api, type Shortcut } from "./api";

export function Tip({ text }: { text: string }) {
  return (
    <Tooltip.Root>
      <Tooltip.Trigger asChild>
        <button className="info" type="button" aria-label={text}>
          <Info size={14} />
        </button>
      </Tooltip.Trigger>
      <Tooltip.Portal>
        <Tooltip.Content className="tooltip" sideOffset={8}>
          {text}
          <Tooltip.Arrow />
        </Tooltip.Content>
      </Tooltip.Portal>
    </Tooltip.Root>
  );
}
export function Section({
  title,
  children,
  action,
  icon: Icon,
}: {
  title: string;
  children: ReactNode;
  action?: ReactNode;
  icon?: typeof Info;
}) {
  return (
    <section className="section">
      <div className="section-heading">
        <h2>
          {Icon && <Icon size={18} strokeWidth={1.8} />}
          {title}
        </h2>
        {action}
      </div>
      <div className="panel">{children}</div>
    </section>
  );
}
export function Row({
  label,
  help,
  children,
  disabled,
  detail,
}: {
  label: string;
  help?: string;
  children: ReactNode;
  disabled?: boolean;
  detail?: ReactNode;
}) {
  return (
    <div className={`row${disabled ? " row-disabled" : ""}`}>
      <div className="row-copy">
        <div className="row-label">
          {label}
          {help && <Tip text={help} />}
        </div>
        {detail && <div className="row-detail">{detail}</div>}
      </div>
      <div className="row-control">{children}</div>
    </div>
  );
}
export type Option = { value: string; label: string };
export function Dropdown({
  label,
  value,
  onChange,
  options,
  disabled,
  compact,
}: {
  label: string;
  value: string | number;
  onChange: (value: string) => void;
  options: Option[];
  disabled?: boolean;
  compact?: boolean;
}) {
  const [query, setQuery] = useState("");
  const searchable = options.length >= 7;
  const matches = options.filter((o) =>
    o.label.toLowerCase().includes(query.trim().toLowerCase()),
  );
  return (
    <Select.Root
      onOpenChange={() => setQuery("")}
      value={String(value)}
      onValueChange={onChange}
      disabled={disabled}
    >
      <Select.Trigger
        aria-label={label}
        className={`select-trigger${compact ? " compact" : ""}`}
      >
        <Select.Value>
          {options.find((o) => o.value === String(value))?.label}
        </Select.Value>
        <Select.Icon>
          <ChevronDown size={16} />
        </Select.Icon>
      </Select.Trigger>
      <Select.Portal>
        <Select.Content
          position="popper"
          sideOffset={6}
          collisionPadding={12}
          className="select-content"
        >
          {searchable && (
            <input
              className="filter-options"
              type="search"
              placeholder="Filter options"
              aria-label={"Filter " + label}
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Escape" || e.key === "Tab") return;
                e.stopPropagation();
                if (e.key === "ArrowDown") {
                  e.preventDefault();
                  e.currentTarget.parentElement
                    ?.querySelector<HTMLElement>('[role="option"]')
                    ?.focus();
                }
                if (e.key === "Enter" && !e.nativeEvent.isComposing) {
                  e.preventDefault();
                  e.currentTarget.parentElement
                    ?.querySelector<HTMLElement>('[role="option"]')
                    ?.click();
                }
              }}
            />
          )}
          {!matches.length && (
            <p className="empty-options">No matching options</p>
          )}
          <Select.ScrollUpButton className="select-scroll">
            <ChevronUp size={14} />
          </Select.ScrollUpButton>
          <Select.Viewport className="select-viewport">
            {matches.map((option) => (
              <Select.Item
                key={option.value}
                value={option.value}
                className="select-item"
              >
                <Select.ItemText>{option.label}</Select.ItemText>
                <Select.ItemIndicator className="select-check">
                  <Check size={15} />
                </Select.ItemIndicator>
              </Select.Item>
            ))}
          </Select.Viewport>
          <Select.ScrollDownButton className="select-scroll">
            <ChevronDown size={14} />
          </Select.ScrollDownButton>
        </Select.Content>
      </Select.Portal>
    </Select.Root>
  );
}
export function Toggle({
  label,
  checked,
  onChange,
  disabled,
}: {
  label: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
  disabled?: boolean;
}) {
  return (
    <Switch.Root
      className="switch"
      aria-label={label}
      checked={checked}
      onCheckedChange={onChange}
      disabled={disabled}
    >
      <Switch.Thumb className="switch-thumb" />
    </Switch.Root>
  );
}
export function Reset({
  label,
  onClick,
}: {
  label: string;
  onClick: () => void;
}) {
  return (
    <button
      className="icon-button"
      aria-label={label}
      title={label}
      onClick={onClick}
    >
      <RotateCcw size={17} />
    </button>
  );
}
export function shortcutLabel(shortcut: Shortcut) {
  const parts = [
    [2, "Ctrl"],
    [1, "Alt"],
    [4, "Shift"],
    [8, "Win"],
  ]
    .filter(([flag]) => shortcut.modifiers & Number(flag))
    .map(([, name]) => name);
  const keys: Record<number, string> = {
    32: "Space",
    27: "Escape",
    13: "Enter",
    9: "Tab",
    8: "Backspace",
    46: "Delete",
    37: "Left",
    38: "Up",
    39: "Right",
    40: "Down",
  };
  const key =
    keys[shortcut.key] ||
    (shortcut.key >= 112 && shortcut.key <= 135
      ? `F${shortcut.key - 111}`
      : String.fromCharCode(shortcut.key));
  return [...parts, key].join(" + ");
}
// Serialize capture leases across controls, including blur/unmount cleanup.
let shortcutCaptureRequests: Promise<unknown> = Promise.resolve();
function shortcutCapture(active: boolean) {
  const request = shortcutCaptureRequests.then(() =>
    api("shortcut_capture", { active }),
  );
  shortcutCaptureRequests = request.catch(() => {});
  return request;
}

export function ShortcutInput({
  label,
  value,
  onChange,
  defaultValue,
}: {
  label: string;
  value: Shortcut;
  onChange: (value: Shortcut) => void;
  defaultValue: Shortcut;
}) {
  const [recording, setRecording] = useState(false);
  const [capturing, setCapturing] = useState(false);
  const [captureError, setCaptureError] = useState(false);
  useEffect(() => {
    if (!capturing) return;
    let current = true;
    const stop = () => {
      capturedKey.current = null;
      setCapturing(false);
    };
    window.addEventListener("blur", stop);
    void shortcutCapture(true)
      .then(() => {
        if (current) setRecording(true);
      })
      .catch(() => {
        if (current) {
          setCaptureError(true);
          setCapturing(false);
          setRecording(false);
        }
      });
    return () => {
      current = false;
      window.removeEventListener("blur", stop);
      setRecording(false);
      void shortcutCapture(false).catch(() => {});
    };
  }, [capturing]);
  const capturedKey = useRef<number | null>(null);
  function capture(event: KeyboardEvent<HTMLButtonElement>) {
    if (!recording && capturedKey.current !== event.keyCode) return;
    event.preventDefault();
    event.stopPropagation();
    if (!recording || event.repeat) return;
    if (["Control", "Alt", "Shift", "Meta"].includes(event.key)) return;
    const key = event.keyCode;
    if (key > 0 && key <= 254) {
      capturedKey.current = key;
      onChange({
        key,
        modifiers:
          (event.ctrlKey ? 2 : 0) |
          (event.altKey ? 1 : 0) |
          (event.shiftKey ? 4 : 0) |
          (event.metaKey ? 8 : 0),
      });
      setRecording(false);
    }
  }
  return (
    <>
      <button
        className={`shortcut${recording ? " recording" : ""}`}
        aria-label={label}
        aria-description={
          recording ? "Press your shortcut" : shortcutLabel(value)
        }
        onClick={() => {
          setCaptureError(false);
          setCapturing(true);
        }}
        onBlur={() => {
          capturedKey.current = null;
          setCapturing(false);
          setRecording(false);
        }}
        onKeyDown={capture}
        onKeyUp={(event) => {
          if (capturedKey.current !== event.keyCode) return;
          event.preventDefault();
          event.stopPropagation();
          capturedKey.current = null;
          setCapturing(false);
        }}
      >
        {recording
          ? "Press your shortcut…"
          : shortcutLabel(value)
              .split(" + ")
              .map((key, index) => (
                <span className="key-part" key={index}>
                  {index > 0 && <span className="key-plus"> + </span>}
                  <kbd>{key}</kbd>
                </span>
              ))}
      </button>
      {captureError && (
        <span role="alert">Could not edit shortcut. Try again.</span>
      )}
      <Reset
        label={`Reset ${label.toLowerCase()}`}
        onClick={() => {
          setCapturing(false);
          setRecording(false);
          onChange(defaultValue);
        }}
      />
    </>
  );
}
