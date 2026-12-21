import { useMemo, useRef, useState } from "react";
import { Check, Plus, Search, X } from "lucide-react";

const english = new Intl.DisplayNames(["en"], { type: "language" });
export function languageName(code: string) {
  try {
    return english.of(code === "nb" ? "no" : code) ?? code;
  } catch {
    return code;
  }
}

const names = new Map<string, string>();
function nativeName(code: string) {
  if (!names.has(code)) {
    try {
      names.set(
        code,
        new Intl.DisplayNames([code], { type: "language" }).of(code) ?? code,
      );
    } catch {
      names.set(code, code);
    }
  }
  return names.get(code)!;
}

export interface LanguagePreferences {
  codes: string[];
  selected: string[];
  change: (codes: string[]) => void;
}

export function LanguagePicker({
  codes,
  selected,
  change,
}: LanguagePreferences) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const trigger = useRef<HTMLButtonElement>(null);
  const search = useRef<HTMLInputElement>(null);
  const options = useMemo(
    () =>
      codes
        .map((code) => ({
          code,
          name: languageName(code),
          native: nativeName(code),
        }))
        .sort((a, b) => a.name.localeCompare(b.name, "en")),
    [codes],
  );
  const filtered = options.filter(({ code, name, native }) =>
    [code, name, native].some((value) =>
      value.toLowerCase().includes(query.trim().toLowerCase()),
    ),
  );
  function toggle(code: string) {
    change(
      selected.includes(code)
        ? selected.filter((c) => c !== code)
        : [...selected, code],
    );
  }
  function close() {
    setOpen(false);
    setQuery("");
    trigger.current?.focus();
  }
  return (
    <div
      className="language-picker"
      onKeyDown={(event) => {
        if (open && event.key === "Escape") {
          event.stopPropagation();
          close();
        }
      }}
    >
      <div className="language-chips">
        {selected.length === 0 && <span>All languages</span>}
        {selected.map((code) => (
          <button
            className="language-chip"
            key={code}
            aria-label={"Remove " + languageName(code)}
            onClick={() => toggle(code)}
          >
            {languageName(code)}
            <X size={13} />
          </button>
        ))}
        <button
          className="language-add"
          ref={trigger}
          aria-expanded={open}
          onClick={() => (open ? close() : setOpen(true))}
        >
          {open ? (
            <>
              <Check size={14} />
              Done
            </>
          ) : (
            <>
              <Plus size={14} />
              Add language
            </>
          )}
        </button>
        {selected.length > 1 && (
          <button className="text-button" onClick={() => change([])}>
            Clear all
          </button>
        )}
      </div>
      {open && (
        <div className="language-browser">
          <label className="model-search">
            <Search size={16} />
            <input
              ref={search}
              autoFocus
              aria-label="Search languages"
              placeholder="Search by language name or code"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => {
                if (
                  e.key === "Enter" &&
                  !e.nativeEvent.isComposing &&
                  filtered.length === 1
                ) {
                  e.preventDefault();
                  toggle(filtered[0].code);
                  setQuery("");
                }
              }}
            />
          </label>
          <div
            role="group"
            aria-label="Spoken languages"
            className="language-options"
          >
            {filtered.map(({ code, name, native }) => (
              <button
                type="button"
                key={code}
                aria-pressed={selected.includes(code)}
                onClick={() => {
                  toggle(code);
                  search.current?.focus({ preventScroll: true });
                }}
              >
                <span>
                  {name}
                  {name.toLowerCase() !== native.toLowerCase() && (
                    <small lang={code}>{native}</small>
                  )}
                </span>
                {selected.includes(code) && <Check size={15} />}
              </button>
            ))}
            {!filtered.length && (
              <p className="no-models">No matching languages.</p>
            )}
          </div>
        </div>
      )}
    </div>
  );
}

export type Coverage = "every" | "any" | "all";
export function supports(
  languages: string[],
  selected: string[],
  mode: Coverage,
) {
  if (!selected.length || mode === "all") return true;
  return mode === "every"
    ? selected.every((code) => languages.includes(code))
    : selected.some((code) => languages.includes(code));
}
