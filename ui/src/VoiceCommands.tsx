import { useEffect, useState } from "react";
import { Plus, RotateCcw, Trash2 } from "lucide-react";
import { api, type Preferences } from "./api";
import { Dropdown, Row, Section, Toggle } from "./components";
import catalog from "./voiceCommands.json";
import "./VoiceCommands.css";

type Options = NonNullable<Preferences["voiceCommands"]>;
const defaults: Options = {
  enabled: true,
  strict: false,
  punctuation: true,
  formatting: true,
  editing: true,
  capitalize: true,
  spacing: true,
  preview: true,
  disabled: [],
  triggers: {},
  custom: [],
};
const groups = [
  [
    "punctuation",
    "Punctuation",
    "Say comma, period, quote, unquote and other symbols.",
  ],
  [
    "formatting",
    "Formatting",
    "Insert lines, lists and tabs or change capitalization.",
  ],
  [
    "editing",
    "Editing",
    "Undo, redo, delete and clear affect this dictation only.",
  ],
  [
    "capitalize",
    "Automatic capitalization",
    "Capitalize after spoken sentence endings and line breaks.",
  ],
  [
    "spacing",
    "Smart spacing",
    "Attach punctuation to words and join email addresses.",
  ],
  [
    "preview",
    "Live preview",
    "Apply commands to the live transcript as you speak.",
  ],
] as const;
const key = (s: string) => s.trim().toLowerCase().replace(/\s+/g, " ");

export function VoiceCommands({
  value,
  snippets,
  change,
}: {
  value?: Options;
  snippets: Preferences["snippets"];
  change: (value: Options) => void;
}) {
  const options = value ?? defaults;
  const update = (patch: Partial<Options>) => change({ ...options, ...patch });
  const [search, setSearch] = useState("");
  const [sample, setSample] = useState(
    "Hey Alex comma new line are we meeting today question mark",
  );
  const [result, setResult] = useState("");
  useEffect(() => {
    let current = true;
    const timer = window.setTimeout(() => {
      api<string>("voice_preview", { options, text: sample })
        .then((s) => {
          if (current) setResult(s);
        })
        .catch(() => {
          if (current) setResult("Preview unavailable");
        });
    }, 100);
    return () => {
      current = false;
      window.clearTimeout(timer);
    };
  }, [options, sample]);
  const phrases = (rule: (typeof catalog)[number]) =>
    options.triggers[rule.id] ?? rule.phrases;
  const enabled = (id: string) => !options.disabled.includes(id);
  const uses = new Map<string, number>();
  const count = (phrase: string) =>
    uses.set(key(phrase), (uses.get(key(phrase)) ?? 0) + 1);
  for (const rule of catalog)
    if (enabled(rule.id)) phrases(rule).split("|").forEach(count);
  for (const entry of options.custom) count(entry.phrase);
  const conflicts = (phrase: string) => {
    if (!key(phrase)) return "";
    if (snippets.some((s) => key(s.phrase) === key(phrase)))
      return "Also used by a snippet";
    return (uses.get(key(phrase)) ?? 0) > 1 ? "Duplicate trigger" : "";
  };
  const visible = catalog.filter((r) =>
    key([r.group, r.label, phrases(r)].join(" ")).includes(key(search)),
  );
  return (
    <>
      <Section title="Voice commands">
        <Row
          label="Enable voice commands"
          detail="Turn spoken instructions into text as you dictate."
        >
          <Toggle
            label="Enable voice commands"
            checked={options.enabled}
            onChange={(enabled) => update({ enabled })}
          />
        </Row>
        {options.enabled && (
          <Row
            label="Recognition mode"
            detail={
              options.strict
                ? "Convert every matching phrase."
                : "Keep common phrases like “the Jurassic period” as words."
            }
          >
            <Dropdown
              label="Recognition mode"
              value={options.strict ? "strict" : "smart"}
              options={[
                { label: "Smart", value: "smart" },
                { label: "Strict", value: "strict" },
              ]}
              onChange={(v) => update({ strict: v === "strict" })}
            />
          </Row>
        )}
      </Section>
      {options.enabled && (
        <>
          <Section title="Try a phrase">
            <div className="voice-demo">
              <textarea
                aria-label="Test spoken commands"
                maxLength={1800}
                value={sample}
                onChange={(e) => setSample(e.target.value)}
                rows={2}
              />
              <output aria-label="Formatted dictation">{result}</output>
              <p>
                Say “literal comma” to write the word comma. For longer
                passages, say “literal mode on” and “literal mode off”.
              </p>
            </div>
          </Section>
          <Section title="Behavior">
            {groups.map(([field, label, detail]) => (
              <Row key={field} label={label} detail={detail}>
                <Toggle
                  label={label}
                  checked={options[field]}
                  onChange={(v) => update({ [field]: v })}
                />
              </Row>
            ))}
          </Section>
          <Section
            title="Custom commands"
            action={
              <button
                className="snippet-add"
                onClick={() =>
                  update({
                    custom: [
                      ...options.custom,
                      { phrase: "", replacement: "" },
                    ],
                  })
                }
              >
                <Plus size={15} />
                Add command
              </button>
            }
          >
            {!options.custom.length && (
              <div className="voice-hint">
                Add a spoken phrase and the exact text or symbol to insert.
              </div>
            )}
            {options.custom.map((entry, i) => {
              const edit = (patch: Partial<typeof entry>) =>
                update({
                  custom: options.custom.map((old, j) =>
                    i === j ? { ...old, ...patch } : old,
                  ),
                });
              return (
                <div className="voice-custom" key={i}>
                  <input
                    aria-label={"Spoken phrase " + (i + 1)}
                    placeholder="When I say"
                    value={entry.phrase}
                    onChange={(e) => edit({ phrase: e.target.value })}
                  />
                  <textarea
                    aria-label={"Insert text " + (i + 1)}
                    rows={1}
                    placeholder="Insert"
                    value={entry.replacement}
                    onChange={(e) => edit({ replacement: e.target.value })}
                  />
                  <button
                    aria-label={"Remove command " + (i + 1)}
                    onClick={() =>
                      update({
                        custom: options.custom.filter((_, j) => i !== j),
                      })
                    }
                  >
                    <Trash2 size={16} />
                  </button>
                  {conflicts(entry.phrase) && (
                    <small>{conflicts(entry.phrase)}</small>
                  )}
                </div>
              );
            })}
          </Section>
          <Section
            title="Command library"
            action={
              <button
                className="snippet-add"
                onClick={() => update({ disabled: [], triggers: {} })}
              >
                <RotateCcw size={14} />
                Reset triggers
              </button>
            }
          >
            <div className="voice-hint">
              <input
                aria-label="Search commands"
                type="search"
                placeholder="Search commands"
                value={search}
                onChange={(e) => setSearch(e.target.value)}
              />
              <p>
                Separate alternative phrases with |. Snippets take priority over
                matching commands. “Scratch that” removes the last word or
                phrase after punctuation.
              </p>
            </div>
            {visible.map((rule) => {
              const text = phrases(rule);
              const warning = text.split("|").map(conflicts).find(Boolean);
              const disabled =
                rule.group !== "literal" &&
                !options[
                  rule.group as "punctuation" | "formatting" | "editing"
                ];
              return (
                <div className="voice-rule" key={rule.id}>
                  <div>
                    <input
                      aria-label={"Trigger for " + rule.label}
                      value={text}
                      onChange={(e) =>
                        update({
                          triggers: {
                            ...options.triggers,
                            [rule.id]: e.target.value,
                          },
                        })
                      }
                    />
                    {warning && enabled(rule.id) && <small>{warning}</small>}
                  </div>
                  <span>{rule.label}</span>
                  <button
                    aria-label={"Reset " + rule.label}
                    disabled={text === rule.phrases}
                    onClick={() => {
                      const triggers = { ...options.triggers };
                      delete triggers[rule.id];
                      update({ triggers });
                    }}
                  >
                    <RotateCcw size={14} />
                  </button>
                  <Toggle
                    label={"Use " + rule.phrases.split("|")[0]}
                    disabled={disabled}
                    checked={enabled(rule.id) && !disabled}
                    onChange={(on) =>
                      update({
                        disabled: on
                          ? options.disabled.filter((id) => id !== rule.id)
                          : [...options.disabled, rule.id],
                      })
                    }
                  />
                </div>
              );
            })}
            {!visible.length && (
              <div className="voice-hint">No matching commands</div>
            )}
          </Section>
        </>
      )}
    </>
  );
}
