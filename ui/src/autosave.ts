export interface SaveStatus {
  state: "idle" | "pending" | "saving" | "saved" | "error";
  error?: string;
}

/** Serializes writes and keeps edits made while an earlier save is in flight. */
export class Autosave<T> {
  private latest?: { value: T; key: string };
  private savedKey = "";
  private timer?: ReturnType<typeof setTimeout>;
  private running?: Promise<boolean>;

  constructor(
    private readonly persist: (value: T) => Promise<unknown>,
    private readonly status: (status: SaveStatus) => void,
    private readonly delay = 150,
  ) {}

  get value(): T | undefined {
    return this.latest?.value;
  }

  initialize(value: T) {
    this.latest = { value, key: JSON.stringify(value) };
    this.savedKey = this.latest.key;
    this.status({ state: "idle" });
  }

  update(value: T) {
    const key = JSON.stringify(value);
    if (key === this.latest?.key) return;
    this.latest = { value, key };
    this.dispose();
    this.status({ state: "pending" });
    this.timer = setTimeout(() => void this.flush(), this.delay);
  }

  flush(): Promise<boolean> {
    this.dispose();
    if (this.running) return this.running;
    if (!this.latest) return Promise.resolve(true);
    if (this.latest.key === this.savedKey) {
      this.status({ state: "saved" });
      return Promise.resolve(true);
    }
    this.running = this.drain().finally(() => {
      this.running = undefined;
    });
    return this.running;
  }

  private async drain(): Promise<boolean> {
    while (this.latest && this.latest.key !== this.savedKey) {
      const sent = this.latest;
      this.status({ state: "saving" });
      try {
        await this.persist(sent.value);
        this.savedKey = sent.key;
      } catch (error) {
        // A newer edit may already correct the value the server rejected.
        if (this.latest.key !== sent.key) continue;
        this.status({
          state: "error",
          error: "Could not save settings: " + String(error),
        });
        return false;
      }
    }
    this.status({ state: "saved" });
    return true;
  }

  dispose() {
    if (this.timer !== undefined) clearTimeout(this.timer);
    this.timer = undefined;
  }
}
