import { test, expect } from "@playwright/test";
import { Autosave, type SaveStatus } from "../src/autosave";

test("flush saves the last edit even before its debounce expires", async () => {
  const writes: number[] = [];
  const saver = new Autosave<number>(
    async (value) => {
      writes.push(value);
    },
    () => {},
    10_000,
  );
  saver.initialize(0);
  saver.update(1);
  saver.update(2);
  expect(writes).toEqual([]);
  expect(await saver.flush()).toBe(true);
  expect(writes).toEqual([2]);
  saver.dispose();
});

test("in-flight saves are serialized and newer edits win over stale responses", async () => {
  const writes: number[] = [];
  let release!: () => void;
  const gate = new Promise<void>((resolve) => {
    release = resolve;
  });
  let active = 0,
    maxActive = 0;
  const saver = new Autosave<number>(
    async (value) => {
      active++;
      maxActive = Math.max(active, maxActive);
      writes.push(value);
      if (value === 1) await gate;
      active--;
      return -1; // A stale/canonical server response must never replace the latest edit.
    },
    () => {},
    10_000,
  );
  saver.initialize(0);
  saver.update(1);
  const closing = saver.flush();
  saver.update(2);
  saver.update(3);
  release();
  expect(await closing).toBe(true);
  expect(writes).toEqual([1, 3]);
  expect(maxActive).toBe(1);
  expect(saver.value).toBe(3);
  saver.dispose();
});

test("failed saves remain unsaved and a corrected edit can recover", async () => {
  const states: SaveStatus[] = [];
  const saver = new Autosave<number>(
    async (value) => {
      if (value < 0) throw new Error("Invalid value");
    },
    (state) => states.push(state),
    10_000,
  );
  saver.initialize(0);
  saver.update(-1);
  expect(await saver.flush()).toBe(false);
  expect(states.at(-1)?.error).toContain("Invalid value");
  saver.update(2);
  expect(await saver.flush()).toBe(true);
  expect(states.at(-1)?.state).toBe("saved");
  saver.dispose();
});

test("reverting a pending edit to the saved value does not write or stay pending", async () => {
  const writes: number[] = [];
  let state: SaveStatus = { state: "idle" };
  const saver = new Autosave<number>(
    async (value) => {
      writes.push(value);
    },
    (next) => {
      state = next;
    },
    10_000,
  );
  saver.initialize(0);
  saver.update(1);
  saver.update(0);
  expect(await saver.flush()).toBe(true);
  expect(writes).toEqual([]);
  expect(state.state).toBe("saved");
  saver.dispose();
});
