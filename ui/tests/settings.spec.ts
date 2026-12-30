import { test, expect } from "@playwright/test";

test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => {
    const snapshot = {
      needsModels: false,
      platform:
        new URL(location.href).searchParams.get("platform") ?? "windows",
      speechLanguages: ["en", "fr", "hi", "de", "ta"],
      root: "C:\\WisprBroke",
      logs: "C:\\WisprBroke\\logs",
      version: "0.1.0",
      systemLight: false,
      speechModel: "C:\\WisprBroke\\models\\parakeet.gguf",
      enhancerModel: "",
      llamaServer: "",
      preferences: {
        transcribeShortcut: { key: 32, modifiers: 2 },
        cleanupShortcut: { key: 32, modifiers: 6 },
        selectionCleanupShortcut: { key: 32, modifiers: 3 },
        cancelShortcut: { key: 27, modifiers: 0 },
        shortcutBehavior: "auto",
        preferredLanguages: ["en"],
        microphone: "",
        inputChannel: 0,
        muteWhileRecording: false,
        audioFeedback: false,
        outputDevice: "",
        volume: 70,
        startHidden: true,
        launchOnStartup: false,
        showTrayIcon: true,
        overlay: "live",
        overlayPosition: "top",
        notchTransparency: 0,
        performanceProfile: "balanced",
        unloadMinutes: 5,
        pasteMethod: "direct",
        clipboardHandling: "restore",
        autoSubmit: "off",
        voiceActivityDetection: true,
        longAudioChunking: true,
        customWords: [],
        appendTrailingSpace: false,
        historyLimit:
          new URL(location.href).searchParams.get("history") === "off" ? 0 : 5,
        appTheme: "dark",
      },
    };
    const stored = localStorage.getItem("test-settings");
    if (stored) Object.assign(snapshot, JSON.parse(stored));
    let history = [
      {
        entry: {
          id: "1700000000000-1",
          created: 1700000000000,
          text: "A clear thought, captured locally.",
          original: "a clear thought captured locally",
          durationMs: 4000,
          favorite: false,
          enhanced: false,
        },
        audio: "C:\\WisprBroke\\recordings\\1700000000000-1.wav",
      },
    ];
    let downloadKind = "";
    Object.defineProperty(window, "__TAURI_INTERNALS__", {
      value: {
        convertFileSrc: () => "/test-recording.wav",
        invoke: async (cmd: string) =>
          cmd === "plugin:dialog|open" ? "/test-recording.wav" : null,
      },
    });
    let corrections: Record<string, unknown>[] = [];
    window.__WISPR_BROKE_TEST_API__ = async (
      action: string,
      payload: unknown,
    ) => {
      const data = payload as Record<string, unknown>;
      if (action === "corrections") {
        if (data.op === "add")
          corrections.push({ ...data, state: "approved", count: 0 });
        if (data.op === "clear") corrections = [];
        return corrections;
      }
      if (action === "voice_preview") return String(data.text);
      if (action === "resources")
        return {
          total: 16 * 2 ** 30,
          available: 6 * 2 ** 30,
          gpu: { name: "Test GPU", capacity: 4 * 2 ** 30 },
        };
      if (snapshot.needsModels && action === "models") {
        const speech = data.kind === "speech";
        return {
          installed: [],
          catalog: [
            {
              index: 0,
              model: {
                id: speech
                  ? "parakeet-unified-en-0.6b"
                  : "wisprbroke-qwen3-0-6b-15dae81baf618ee4",
                name: speech
                  ? "Parakeet Unified English 0.6B"
                  : "wisprbroke-Qwen3-0.6B",
              },
              variants: [
                { quant: "F16" },
                { quant: "Q8_0", size: 730000000, sha256: "test" },
              ],
            },
          ],
        };
      }
      if (
        snapshot.needsModels &&
        action === "download_start" &&
        data.variant !== 1
      )
        throw Error("Wrong quantization");
      if (snapshot.needsModels && action === "download_poll")
        return { complete: true, path: data.kind + ".gguf" };
      if (action === "load") return snapshot;
      if (action === "install_engine")
        return "C:\\runtime\\" + data.backend + "\\llama-server.exe";
      if (action === "devices")
        return {
          inputs: [
            ...Array.from({ length: 6 }, (_, i) => ({
              id: "usb" + i,
              name: "USB Mic " + i,
              channels: 2,
              isDefault: false,
            })),
            {
              id: "mic-1",
              name: "Studio microphone",
              channels: 2,
              isDefault: true,
            },
          ],
          outputs: [
            { id: "speakers", name: "Speakers", channels: 2, isDefault: true },
          ],
        };
      if (action === "save") {
        Object.assign(snapshot, data);
        localStorage.setItem("test-settings", JSON.stringify(snapshot));
        return structuredClone(snapshot);
      }
      if (action === "transcribe_file")
        return { text: "Temporary file transcription" };
      if (action === "history") return history;
      if (action === "history_favorite") {
        history = history.map((item) => ({
          ...item,
          entry: { ...item.entry, favorite: !item.entry.favorite },
        }));
        return null;
      }
      if (action === "history_delete") {
        history = [];
        return null;
      }
      if (action === "download_start") {
        downloadKind = data.kind as string;
        return null;
      }
      if (action === "download_cancel") {
        downloadKind = "";
        return null;
      }
      if (action === "download_poll")
        return downloadKind
          ? { complete: false, done: 10000000, total: 100000000 }
          : null;
      if (action === "model_source") {
        document.body.dataset.modelSource = JSON.stringify(data);
        return null;
      }
      if (action === "models")
        return {
          installed:
            data.kind === "speech"
              ? [
                  {
                    path: snapshot.speechModel,
                    label: "Parakeet Unified English 0.6B",
                    size: 697000000,
                  },
                ]
              : [],
          directory: "C:\\WisprBroke\\models",
          downloading: downloadKind === data.kind,
          catalog: [
            {
              index: 0,
              sourceUrl:
                "https://huggingface.co/example/cleanup/tree/0123456789012345678901234567890123456789",
              model: {
                id: "test",
                name:
                  data.kind === "speech"
                    ? "Whisper Small"
                    : "Wispr Broke Cleanup",
                description: "Fast, local inference on your device.",
                recommended: true,
                languages: ["en"],
                license:
                  data.kind === "speech"
                    ? "MIT"
                    : "Unverified (external weights)",
                defaultQuant: "Q5_K_M",
                streaming: true,
                translate: false,
              },
              variants: [
                { quant: "Q5_K_M", size: 500000000, path: null },
                { quant: "Q8_0", size: 800000000, path: null },
              ],
            },
          ],
        };
      return null;
    };
  });
  await page.goto("/");
  await expect(
    page.getByRole("heading", { name: "Preferences", exact: true }).first(),
  ).toBeAttached();
});

test("dropdown updates retain controls and menus stay above the scroll area", async ({
  page,
}) => {
  const microphone = await page
    .getByRole("combobox", { name: "Microphone", exact: true })
    .elementHandle();
  await page.getByRole("combobox", { name: "Shortcut behavior" }).click();
  await page.getByRole("option", { name: "Hold to talk" }).click();
  await expect(
    page.getByRole("combobox", { name: "Shortcut behavior" }),
  ).toHaveText("Hold to talk");
  expect(await microphone!.evaluate((node) => node.isConnected)).toBe(true);
  await page.getByRole("switch", { name: "Audio feedback" }).click();
  await expect(
    page.getByRole("combobox", { name: "Output device" }),
  ).toBeEnabled();
  await page.getByRole("combobox", { name: "Output device" }).click();
  await page.getByRole("option", { name: "Speakers", exact: true }).click();
  await expect(
    page.getByRole("combobox", { name: "Output device" }),
  ).toHaveText("Speakers");
  await expect(page.locator('.footer-message[role="status"]')).toHaveText(
    "Saved automatically",
  );
  await expect(page.getByRole("button", { name: "Save changes" })).toHaveCount(
    0,
  );
  await expect(
    page.getByRole("button", { name: "Cancel", exact: true }),
  ).toHaveCount(0);
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          JSON.parse(localStorage.getItem("test-settings")!).preferences
            .outputDevice,
      ),
    )
    .toBe("speakers");
  await page.reload();
  await expect(
    page.getByRole("combobox", { name: "Output device" }),
  ).toHaveText("Speakers");
  await page.screenshot({
    path: "test-results/general.png",
    animations: "disabled",
  });
});

test("Wispr Broke branding fits the sidebar and About page", async ({
  page,
}) => {
  await page.setViewportSize({ width: 900, height: 650 });
  await expect(page).toHaveTitle("Wispr Broke Settings");
  await expect(page.getByLabel("Wispr Broke", { exact: true })).toBeVisible();
  const brand = await page.locator(".topbar .brand").boundingBox();
  const nav = await page.getByRole("navigation").boundingBox();
  expect(brand!.y + brand!.height).toBeLessThanOrEqual(nav!.y);
  await page.getByRole("button", { name: "About", exact: true }).click();
  await expect(
    page.getByText(/Wispr Broke.s local speech recognition/),
  ).toBeVisible();
  await page.screenshot({
    path: "test-results/wispr-broke.png",
    animations: "disabled",
  });
});

test("sidebar navigation remains clickable after repeated scrolling and selection at small sizes", async ({
  page,
}) => {
  await page.setViewportSize({ width: 900, height: 650 });
  await page.getByRole("button", { name: "Advanced", exact: true }).click();
  const scroll = page.getByRole("main");
  for (let index = 0; index < 4; index++) {
    await scroll.evaluate((node) => {
      node.scrollTop = node.scrollHeight;
    });
    await expect(
      page.getByRole("spinbutton", { name: "History limit" }),
    ).toBeInViewport();
    await scroll.evaluate((node) => {
      node.scrollTop = 0;
    });
    await page.getByRole("button", { name: "Appearance", exact: true }).click();
    await page.getByRole("combobox", { name: "Overlay", exact: true }).click();
    await page
      .getByRole("option", {
        name: index % 2 ? "Live" : "Status only",
        exact: true,
      })
      .click();
    await page.getByRole("button", { name: "Advanced", exact: true }).click();
  }
  await page.getByRole("button", { name: "Preferences", exact: true }).click();
  await expect(
    page.getByRole("combobox", { name: "Shortcut behavior" }),
  ).toBeVisible();
  for (const section of [
    "History",
    "Models",
    "About",
    "Advanced",
    "Preferences",
  ]) {
    await page
      .getByRole("navigation")
      .getByRole("button", { name: section, exact: true })
      .click();
    await expect(page.getByRole("main")).toHaveAttribute(
      "aria-label",
      `${section} settings`,
    );
  }
  const bounds = await page.getByRole("main").boundingBox();
  const nav = await page.getByRole("navigation").boundingBox();
  expect(bounds!.x).toBeGreaterThanOrEqual(nav!.x + nav!.width);
  await page.screenshot({ path: "test-results/compact.png" });
});

test("history actions and the two model sections are wired to backend commands", async ({
  page,
}) => {
  await page.getByRole("button", { name: "History", exact: true }).click();
  await expect(
    page.getByText("A clear thought, captured locally."),
  ).toBeVisible();
  await page
    .getByRole("button", { name: "Favorite recording", exact: true })
    .click();
  await expect(
    page.getByRole("button", { name: "Unfavorite recording" }),
  ).toBeVisible();
  await page
    .getByRole("button", { name: "Delete recording", exact: true })
    .click();
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(page.getByText("Your words will appear here")).toBeVisible();
  await page.getByRole("button", { name: "Models", exact: true }).click();
  await expect(
    page.getByRole("heading", { name: "Transcriber", exact: true }),
  ).toBeVisible();
  await page
    .getByRole("combobox", { name: "Quantization for Whisper Small" })
    .click();
  await page.getByRole("option", { name: "Q8_0", exact: true }).click();
  await expect(
    page.getByRole("combobox", { name: "Quantization for Whisper Small" }),
  ).toHaveText("Q8_0");
  await page.getByRole("tab", { name: "Cleanup", exact: true }).click();
  await expect(
    page.getByRole("heading", { name: "Cleanup", exact: true }),
  ).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Browse", exact: true }),
  ).toBeVisible();
  await page.screenshot({ path: "test-results/models.png" });
  await page
    .getByRole("button", { name: "View Wispr Broke Cleanup on Hugging Face" })
    .click();
  await expect(page.locator("body")).toHaveAttribute(
    "data-model-source",
    JSON.stringify({ kind: "cleanup", model: 0, id: "test" }),
  );
});

test("keyboard selection, shortcut capture, and theme switching work", async ({
  page,
}) => {
  const behavior = page.getByRole("combobox", { name: "Shortcut behavior" });
  await page.getByRole("button", { name: "Shortcuts", exact: true }).click();
  await behavior.focus();
  await page.keyboard.press("ArrowDown");
  await expect(
    page.getByRole("option", { name: "Auto", exact: true }),
  ).toBeFocused();
  await page.keyboard.press("End");
  await expect(
    page.getByRole("option", { name: "Tap to toggle", exact: true }),
  ).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(behavior).toHaveText("Tap to toggle");
  await page
    .getByRole("button", { name: "Cleanup shortcut", exact: true })
    .click();
  await page.keyboard.press("Control+Alt+k");
  await expect(
    page.getByRole("button", { name: "Cleanup shortcut", exact: true }),
  ).toHaveText("Ctrl + Alt + K");
  await page.getByRole("button", { name: "Appearance", exact: true }).click();
  await page.getByRole("combobox", { name: "Application theme" }).click();
  await page.getByRole("option", { name: "Light", exact: true }).click();
  await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
  await page.getByRole("button", { name: "About", exact: true }).click();
  await expect(
    page.getByRole("button", { name: "Donate", exact: true }),
  ).toBeEnabled();
  await page.screenshot({ path: "test-results/about-light.png" });
});

test("download progress survives navigating away from Models", async ({
  page,
}) => {
  await page.getByRole("button", { name: "Models", exact: true }).click();
  await page
    .getByRole("button", { name: "Download Whisper Small", exact: true })
    .click();
  await expect(
    page.getByRole("button", { name: "Cancel download" }),
  ).toBeVisible();
  await page.getByRole("button", { name: "Preferences", exact: true }).click();
  await page.getByRole("button", { name: "Models", exact: true }).click();
  await expect(
    page.getByRole("button", { name: "Cancel download" }),
  ).toBeVisible();
  await page.getByRole("button", { name: "Cancel download" }).click();
  await expect(
    page.getByRole("button", { name: "Cancel download" }),
  ).toHaveCount(0);
});

test("Cleanup is one click away even at the end of a long transcription catalog", async ({
  page,
}) => {
  await page.setViewportSize({ width: 900, height: 650 });
  await page.evaluate(() => {
    const original = window.__WISPR_BROKE_TEST_API__!;
    window.__WISPR_BROKE_TEST_API__ = async (action, payload) => {
      const result = await original(action, payload);
      if (
        action !== "models" ||
        (payload as { kind: string }).kind !== "speech"
      )
        return result;
      const library = result as {
        catalog: { index: number; model: { name: string } }[];
      };
      return {
        ...library,
        catalog: Array.from({ length: 40 }, (_, index) => ({
          ...library.catalog[0],
          index,
          model: {
            ...library.catalog[0].model,
            name: `Transcription model ${index}`,
          },
        })),
      };
    };
  });
  await page.getByRole("button", { name: "Models", exact: true }).click();
  await expect(
    page.getByText("Transcription model 39", { exact: true }),
  ).toBeAttached();
  await page.getByRole("main").evaluate((node) => {
    node.scrollTop = node.scrollHeight;
  });
  const cleanup = page.getByRole("tab", { name: "Cleanup", exact: true });
  await expect(cleanup).toBeInViewport();
  await cleanup.click();
  await expect(
    page.getByRole("heading", { name: "Cleanup", exact: true }),
  ).toBeInViewport();
  await expect(
    page.getByRole("button", { name: "Browse", exact: true }),
  ).toBeInViewport();
  await expect(
    page.getByRole("heading", { name: "Transcriber", exact: true }),
  ).toBeHidden();
  const search = page.getByRole("textbox", { name: "Search cleanup models" });
  await search.fill("Wispr");
  await cleanup.press("Home");
  await expect(
    page.getByRole("tab", { name: "Transcriber", exact: true }),
  ).toHaveAttribute("aria-selected", "true");
  await page
    .getByRole("tab", { name: "Transcriber", exact: true })
    .press("End");
  await expect(cleanup).toHaveAttribute("aria-selected", "true");
  await expect(search).toHaveValue("Wispr");
  await page.screenshot({ path: "test-results/cleanup-tab.png" });
});

test("holding a captured Space shortcut does not reopen shortcut capture", async ({
  page,
}) => {
  await page.getByRole("button", { name: "Shortcuts", exact: true }).click();
  const shortcut = page.getByRole("button", {
    name: "Cleanup shortcut",
    exact: true,
  });
  await shortcut.click();
  await page.keyboard.down("Control");
  await page.keyboard.down("Shift");
  await page.keyboard.down("Space");
  await expect(shortcut).toHaveText("Ctrl + Shift + Space");
  await page.keyboard.down("Space");
  await page.keyboard.down("Space");
  await page.keyboard.up("Space");
  await page.keyboard.up("Shift");
  await page.keyboard.up("Control");
  await expect(shortcut).toHaveText("Ctrl + Shift + Space");
});

test("autosave shows failures and retries after the next edit", async ({
  page,
}) => {
  await page.evaluate(() => {
    const original = window.__WISPR_BROKE_TEST_API__!;
    let fail = true;
    window.__WISPR_BROKE_TEST_API__ = async (action, payload) => {
      if (action === "save" && fail) {
        fail = false;
        throw new Error("Disk temporarily unavailable");
      }
      return original(action, payload);
    };
  });
  await page.getByRole("switch", { name: "Mute while recording" }).click();
  await expect(page.locator('.footer-message[role="alert"]')).toContainText(
    "Disk temporarily unavailable",
  );
  expect(
    await page.evaluate(() => localStorage.getItem("test-settings")),
  ).toBeNull();
  await page.getByRole("switch", { name: "Audio feedback" }).click();
  await expect(page.locator('.footer-message[role="status"]')).toHaveText(
    "Saved automatically",
  );
  const saved = await page.evaluate(
    () => JSON.parse(localStorage.getItem("test-settings")!).preferences,
  );
  expect(saved.muteWhileRecording).toBe(true);
  expect(saved.audioFeedback).toBe(true);
});

test("editing the history limit never saves an empty field as zero", async ({
  page,
}) => {
  await page.getByRole("button", { name: "Advanced", exact: true }).click();
  const input = page.getByRole("spinbutton", { name: "History limit" });
  await input.fill("");
  await page.waitForTimeout(250);
  expect(
    await page.evaluate(() => localStorage.getItem("test-settings")),
  ).toBeNull();
  await input.fill("10");
  await page.waitForTimeout(250);
  expect(
    await page.evaluate(() => localStorage.getItem("test-settings")),
  ).toBeNull();
  await input.press("Tab");
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          JSON.parse(localStorage.getItem("test-settings") || "null")
            ?.preferences.historyLimit,
      ),
    )
    .toBe(10);
  await input.fill("");
  await input.press("Tab");
  await expect(input).toHaveValue("10");
  expect(
    await page.evaluate(
      () =>
        JSON.parse(localStorage.getItem("test-settings")!).preferences
          .historyLimit,
    ),
  ).toBe(10);
});

test("selection cleanup shortcut can be changed, autosaved, and reset", async ({
  page,
}) => {
  await page.getByRole("button", { name: "Shortcuts", exact: true }).click();
  const shortcut = page.getByRole("button", {
    name: "Selection cleanup shortcut",
    exact: true,
  });
  await expect(shortcut).toHaveText("Ctrl + Alt + Space");
  await shortcut.click();
  await page.keyboard.press("Control+Alt+j");
  await expect(shortcut).toHaveText("Ctrl + Alt + J");
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          JSON.parse(localStorage.getItem("test-settings") || "null")
            ?.preferences.selectionCleanupShortcut,
      ),
    )
    .toEqual({ key: 74, modifiers: 3 });
  await page.reload();
  await page.getByRole("button", { name: "Shortcuts", exact: true }).click();
  await expect(shortcut).toHaveText("Ctrl + Alt + J");
  await page
    .getByRole("button", {
      name: "Reset selection cleanup shortcut",
      exact: true,
    })
    .click();
  await expect(shortcut).toHaveText("Ctrl + Alt + Space");
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          JSON.parse(localStorage.getItem("test-settings") || "null")
            ?.preferences.selectionCleanupShortcut,
      ),
    )
    .toEqual({ key: 32, modifiers: 3 });
});

test("clipboard handling is automatic and restores successful insertions", async ({
  page,
}) => {
  await page.getByRole("button", { name: "Advanced", exact: true }).click();
  await expect(page.getByText("Automatic", { exact: true })).toBeVisible();
  await expect(
    page.getByRole("combobox", { name: "Clipboard handling" }),
  ).toHaveCount(0);
});

test("shortcut capture pauses only until key release, blur, or navigation", async ({
  page,
}) => {
  await page.evaluate(() => {
    const original = window.__WISPR_BROKE_TEST_API__!;
    window.__WISPR_BROKE_TEST_API__ = async (action, payload) => {
      if (action === "shortcut_capture") {
        const states = JSON.parse(
          sessionStorage.getItem("capture-states") || "[]",
        );
        states.push((payload as { active: boolean }).active);
        sessionStorage.setItem("capture-states", JSON.stringify(states));
      }
      return original(action, payload);
    };
  });
  await page.getByRole("button", { name: "Shortcuts", exact: true }).click();
  const shortcut = page.getByRole("button", {
    name: "Selection cleanup shortcut",
    exact: true,
  });
  const states = () =>
    page.evaluate(() =>
      JSON.parse(sessionStorage.getItem("capture-states") || "[]"),
    );
  await shortcut.click();
  await expect(shortcut).toContainText("Press your shortcut");
  await page.keyboard.down("Control");
  await page.keyboard.down("Alt");
  await page.keyboard.down("j");
  await expect(shortcut).toHaveText("Ctrl + Alt + J");
  expect(await states()).toEqual([true]);
  await page.keyboard.up("j");
  await page.keyboard.up("Alt");
  await page.keyboard.up("Control");
  await expect.poll(states).toEqual([true, false]);
  await shortcut.click();
  await expect(shortcut).toContainText("Press your shortcut");
  await page.evaluate(() => window.dispatchEvent(new Event("blur")));
  await expect.poll(states).toEqual([true, false, true, false]);
  await shortcut.click();
  await expect(shortcut).toContainText("Press your shortcut");
  await page.getByRole("button", { name: "Advanced", exact: true }).click();
  await expect.poll(states).toEqual([true, false, true, false, true, false]);
});

test("brand artwork and local typography render in both appearances", async ({
  page,
}) => {
  await page.evaluate(() => document.fonts.ready);
  expect(
    await page.evaluate(() => document.fonts.check('14px "Gabarito"')),
  ).toBe(true);
  for (const theme of ["Light", "Dark"]) {
    await page.getByRole("button", { name: "Appearance", exact: true }).click();
    await page.getByRole("combobox", { name: "Application theme" }).click();
    await page.getByRole("option", { name: theme, exact: true }).click();
    const active = theme === "Light" ? ".brand-light" : ".brand-dark";
    const artwork = page.locator(".topbar .brand " + active);
    await expect(artwork).toBeVisible();
    expect(
      await artwork.evaluate((node) => (node as HTMLImageElement).naturalWidth),
    ).toBeGreaterThan(0);
    await page
      .getByRole("button", { name: "Preferences", exact: true })
      .click();
    await page.setViewportSize({ width: 1280, height: 1080 });
    await page.screenshot({
      path: "test-results/brand-" + theme.toLowerCase() + ".png",
      animations: "disabled",
    });
    await page.setViewportSize({ width: 800, height: 580 });
    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= window.innerWidth,
      ),
    ).toBe(true);
    const controls = page.locator(".content-scroll");
    expect(
      await controls.evaluate((node) => node.scrollWidth <= node.clientWidth),
    ).toBe(true);
    await page.getByRole("combobox", { name: "Shortcut behavior" }).click();
    await expect(
      page.getByRole("option", { name: "Hold to talk" }),
    ).toBeVisible();
    await page.keyboard.press("Escape");
  }
});

test("settings show preferred languages and link the creator in footer and About", async ({
  page,
}) => {
  await expect(
    page.getByText("Preferred languages", { exact: true }),
  ).toHaveCount(1);
  await expect(page.getByText("Your workspace", { exact: true })).toHaveCount(
    0,
  );
  const credit = page
    .locator("footer")
    .getByRole("link", { name: "Made by anmxlr" });
  await expect(credit).toHaveAttribute("href", "https://anmxlr.dev");
  await page.evaluate(() => {
    const original = window.__WISPR_BROKE_TEST_API__!;
    window.__WISPR_BROKE_TEST_API__ = async (action, payload) => {
      if (action === "open")
        sessionStorage.setItem("opened-location", JSON.stringify(payload));
      return original(action, payload);
    };
  });
  await credit.click();
  await expect
    .poll(() => page.evaluate(() => sessionStorage.getItem("opened-location")))
    .toBe(JSON.stringify({ target: "creator" }));
  await page.getByRole("button", { name: "About", exact: true }).click();
  await expect(
    page
      .locator(".about-creator")
      .getByRole("link", { name: "Made by anmxlr" }),
  ).toHaveAttribute("href", "https://anmxlr.dev");
  await page.getByRole("button", { name: "Donate", exact: true }).click();
  await expect
    .poll(() => page.evaluate(() => sessionStorage.getItem("opened-location")))
    .toBe(JSON.stringify({ target: "donate" }));
  await expect(page.getByText(/See THIRD_PARTY_NOTICES/)).toHaveCount(0);
  await page.getByRole("button", { name: "Models", exact: true }).click();
  await expect(
    page.getByRole("button", { name: "Change languages", exact: true }),
  ).toHaveCount(0);
  await expect(
    page.getByRole("checkbox", { name: "My languages" }),
  ).toHaveCount(0);
});

test("navigation and settings fit the minimum window in both themes", async ({
  page,
}) => {
  await page.setViewportSize({ width: 800, height: 580 });
  await page.evaluate(() => document.fonts.ready);
  const nav = page.getByRole("navigation");
  for (const theme of ["Dark", "Light"]) {
    await nav.getByRole("button", { name: "Appearance" }).click();
    await page.getByRole("combobox", { name: "Application theme" }).click();
    await page.getByRole("option", { name: theme, exact: true }).click();
    for (const section of [
      "Preferences",
      "Shortcuts",
      "Appearance",
      "Dictionary",
      "Performance",
      "Snippets",
      "Voice Commands",
      "Advanced",
      "History",
      "Models",
      "About",
    ]) {
      await nav.getByRole("button", { name: section, exact: true }).click();
      await expect(nav.locator('[aria-current="page"]')).toHaveText(section);
      const main = page.getByRole("main");
      await expect(main).toHaveAttribute("aria-label", section + " settings");
      expect(
        await main.evaluate((el) => el.scrollWidth <= el.clientWidth),
      ).toBe(true);
      if (section === "Shortcuts")
        await expect(main.locator(".shortcut")).toHaveCount(4);
      if (section === "Preferences") {
        expect(
          await main.evaluate((el) => el.scrollHeight <= el.clientHeight),
        ).toBe(true);
        await expect(
          page.getByRole("slider", { name: "Feedback volume" }),
        ).toBeInViewport({ ratio: 1 });
        expect(
          await main
            .locator('[aria-label="Input channel"] > span:first-child')
            .evaluate((el) => el.scrollWidth <= el.clientWidth),
        ).toBe(true);
      }
      if (theme === "Dark")
        await page.screenshot({
          path: "test-results/min-" + section + ".png",
          animations: "disabled",
        });
    }
  }
});

test("voice commands autosave, detect conflicts and turn off independently", async ({
  page,
}) => {
  const open = () =>
    page.getByRole("button", { name: "Voice Commands", exact: true }).click();
  await open();
  const master = page.getByRole("switch", { name: "Enable voice commands" });
  await expect(master).toBeChecked();
  await page.getByRole("button", { name: "Add command" }).click();
  await page.getByLabel("Spoken phrase 1").fill("comma");
  await expect(page.getByText("Duplicate trigger").first()).toBeVisible();
  await page.getByLabel("Spoken phrase 1").fill("star symbol");
  await page.getByLabel("Insert text 1").fill("*");
  await page.getByLabel("Search commands").fill("comma");
  await page.getByLabel("Use comma", { exact: true }).click();
  await master.click();
  await expect(page.getByLabel("Search commands")).toBeHidden();
  const saved = () =>
    page.evaluate(
      () =>
        JSON.parse(localStorage.getItem("test-settings") || "{}").preferences
          ?.voiceCommands,
    );
  await expect.poll(saved).toMatchObject({
    enabled: false,
    disabled: ["comma"],
    custom: [{ phrase: "star symbol", replacement: "*" }],
  });
  await page.reload();
  await open();
  await expect(master).not.toBeChecked();
  await master.click();
  await expect(page.getByLabel("Use comma", { exact: true })).not.toBeChecked();
  await expect(page.getByLabel("Spoken phrase 1")).toHaveValue("star symbol");
});
test("snippets autosave, edit and delete", async ({ page }) => {
  const tab = page.getByRole("button", { name: "Snippets", exact: true });
  await tab.click();
  await page.getByRole("button", { name: "Add snippet" }).click();
  await page.getByLabel("When I say").fill("my email");
  await page
    .getByRole("textbox", { name: "Insert", exact: true })
    .fill("me@example.org");
  const saved = () =>
    page.evaluate(
      () =>
        JSON.parse(localStorage.getItem("test-settings") || "{}").preferences
          ?.snippets,
    );
  await expect
    .poll(saved)
    .toEqual([{ phrase: "my email", replacement: "me@example.org" }]);
  await page.getByRole("button", { name: "Preferences", exact: true }).click();
  await tab.click();
  await page
    .getByRole("textbox", { name: "Insert", exact: true })
    .fill("\n  Regards,\n  Alex  Lee\n\n  Engineering  \n");
  await expect.poll(saved).toEqual([
    {
      phrase: "my email",
      replacement: "\n  Regards,\n  Alex  Lee\n\n  Engineering  \n",
    },
  ]);
  await page.getByRole("button", { name: "Delete snippet 1" }).click();
  await expect.poll(saved).toEqual([]);
});

test("notch transparency autosaves and survives reopening Settings", async ({
  page,
}) => {
  const advanced = page.getByRole("button", {
    name: "Appearance",
    exact: true,
  });
  await advanced.click();
  const slider = page.getByRole("slider", { name: "Notch transparency" });
  await expect(slider).toHaveValue("0");
  await slider.press("End");
  await expect(slider).toHaveValue("100");
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          JSON.parse(localStorage.getItem("test-settings") || "{}").preferences
            ?.notchTransparency,
      ),
    )
    .toBe(100);
  await page.reload();
  await advanced.click();
  await expect(slider).toHaveValue("100");
});

test("Hindi models expand, filter, select and stay out of Cleanup", async ({
  page,
}) => {
  await page.evaluate(() => {
    const original = window.__WISPR_BROKE_TEST_API__!;
    window.__WISPR_BROKE_TEST_API__ = async (action, payload) => {
      const value = await original(action, payload);
      if (action !== "models") return value;
      return {
        ...(value as object),
        hindi: {
          hasUv: true,
          items: [
            {
              id: "lite",
              languages: ["hi", "en"],
              name: "AksharSTT Lite V4",
              description: "CPU",
              size: 20363295,
              path: "C:/models/AksharSTT Lite V4.hindi",
            },
            {
              id: "maya",
              languages: ["hi", "en"],
              name: "Maya Transcribe",
              description: "Mixed script",
              size: 1576363263,
              path: null,
            },
          ],
        },
      };
    };
  });
  await page.getByRole("button", { name: "Models", exact: true }).click();
  const group = page.getByRole("button", { name: /^Hindi / });
  await group.click();
  await expect(
    page.getByRole("button", { name: "Install Maya Transcribe" }),
  ).toBeVisible();
  await page.getByRole("button", { name: "Select AksharSTT Lite V4" }).click();
  await expect(page.locator("#hindi-models .selected-label")).toHaveText(
    "Selected",
  );
  await group.click();
  await page
    .getByRole("textbox", { name: "Search transcriber models" })
    .fill("maya");
  await expect(
    page.getByRole("button", { name: "Install Maya Transcribe" }),
  ).toBeVisible();
  await expect(page.locator("#hindi-models")).not.toContainText("AksharSTT");
  await page.getByRole("tab", { name: "Cleanup", exact: true }).click();
  await expect(group).toBeHidden();
});

test("spoken languages autosave, filter by coverage and leave cleanup alone", async ({
  page,
}) => {
  await page.getByRole("button", { name: "Add language" }).click();
  const search = page.getByRole("textbox", { name: "Search languages" });
  await search.fill("\u0939\u093f\u0928\u094d\u0926\u0940");
  await expect(page.getByRole("button", { name: /^Hindi/ })).toBeVisible();
  await search.press("Enter");
  await search.press("Escape");
  await expect(
    page.getByRole("button", { name: "Remove Hindi" }),
  ).toBeVisible();
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          JSON.parse(localStorage.getItem("test-settings") || "{}").preferences
            ?.preferredLanguages,
      ),
    )
    .toEqual(["en", "hi"]);
  await page.reload();
  await page.getByRole("button", { name: "Browse models" }).click();
  await expect(
    page.getByText("No models match these filters.", { exact: false }),
  ).toBeVisible();
  await page
    .getByRole("button", { name: "Match any selected language" })
    .click();
  await expect(page.getByText("Whisper Small", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Remove English" }).click();
  await expect(page.getByText("Whisper Small", { exact: true })).toHaveCount(0);
  await page.getByRole("button", { name: "Show all models" }).click();
  await expect(page.getByText("Whisper Small", { exact: true })).toBeVisible();
  await page.getByRole("tab", { name: "Cleanup", exact: true }).click();
  await expect(
    page.getByText("Wispr Broke Cleanup", { exact: true }),
  ).toBeVisible();
  await expect(page.getByRole("button", { name: "Add language" })).toBeHidden();
});

test("speech and cleanup models use full-width horizontal rows", async ({
  page,
}) => {
  await page.getByRole("button", { name: "Models", exact: true }).click();
  for (const tab of ["Transcriber", "Cleanup"]) {
    await page.getByRole("tab", { name: tab, exact: true }).click();
    const row = page
      .getByRole("tabpanel", { name: tab })
      .locator(".catalog-list .model-row")
      .first();
    await expect(row).toBeVisible();
    for (const width of [800, 1440]) {
      await page.setViewportSize({ width, height: 900 });
      const layout = await row.evaluate((el) => {
        const bounds = el.getBoundingClientRect();
        const description = el
          .querySelector(".model-description")!
          .getBoundingClientRect();
        const controls = [
          ...el.querySelectorAll(
            '[role="combobox"], .model-size, .catalog-action',
          ),
        ];
        return {
          fullWidth: bounds.width >= el.parentElement!.clientWidth - 16,
          aligned:
            controls.length === 3 &&
            controls.every((control) => {
              const rect = control.getBoundingClientRect();
              return (
                rect.left >= description.right &&
                rect.right <= bounds.right &&
                Math.abs(
                  rect.top + rect.height / 2 - bounds.top - bounds.height / 2,
                ) < 2
              );
            }),
        };
      });
      expect(layout).toEqual({ fullWidth: true, aligned: true });
    }
  }
});

test("updates are opt-in and install automatically after download", async ({
  page,
}) => {
  await page.evaluate(() => {
    const original = window.__WISPR_BROKE_TEST_API__!;
    let checks = 0;
    window.__WISPR_BROKE_TEST_API__ = async (action, data) => {
      if (action === "update_check") {
        document.body.dataset.checked = "true";
        if (++checks === 1) throw new Error("Offline");
        if (checks === 2) return null;
        return { version: "0.10.0", size: 450000000 };
      }
      if (action === "update_download") return null;
      if (action === "update_install") {
        document.body.dataset.installed = "true";
        return null;
      }
      return original(action, data);
    };
  });
  const button = (name: string) =>
    page.getByRole("button", { name, exact: true });
  await button("About").click();
  await expect(page.locator("body")).not.toHaveAttribute(
    "data-checked",
    "true",
  );
  await button("Check for updates").click();
  await expect(page.getByText("Error: Offline")).toBeVisible();
  await button("Check for updates").click();
  await expect(page.getByText("Wispr Broke is up to date.")).toBeVisible();
  await button("Check for updates").click();
  await expect(page.getByText(/Wispr Broke v0.10.0/)).toBeVisible();
  await button("Download and install").click();
  await expect(page.locator("body")).toHaveAttribute("data-installed", "true");
});

test("a busy app retries installation without repeating a download", async ({
  page,
}) => {
  await page.evaluate(() => {
    const original = window.__WISPR_BROKE_TEST_API__!;
    let attempts = 0;
    window.__WISPR_BROKE_TEST_API__ = async (action, data) => {
      if (action === "update_check") return { version: "1.0.0", size: 20 };
      if (action === "update_download") {
        if (document.body.dataset.downloaded) throw Error("Repeated download");
        document.body.dataset.downloaded = "yes";
        return null;
      }
      if (action === "update_install") {
        if (++attempts === 1) throw Error("Dictation in progress");
        document.body.dataset.installed = "yes";
        return null;
      }
      return original(action, data);
    };
  });
  await page.getByRole("button", { name: "About" }).click();
  await page.getByRole("button", { name: "Check for updates" }).click();
  await page.getByRole("button", { name: "Download and install" }).click();
  await expect(page.getByText(/Dictation in progress/)).toBeVisible();
  await page.getByRole("button", { name: "Retry installation" }).click();
  await expect(page.locator("body")).toHaveAttribute("data-installed", "yes");
});

test("an update can be cancelled before installation", async ({ page }) => {
  await page.evaluate(() => {
    const original = window.__WISPR_BROKE_TEST_API__!;
    let cancel: () => void;
    window.__WISPR_BROKE_TEST_API__ = async (action, data) => {
      if (action === "update_check")
        return { version: "1.0.0", size: 100000000 };
      if (action === "update_progress") return 23000000;
      if (action === "update_download")
        return new Promise((_, reject) => {
          cancel = () => reject("Download cancelled.");
        });
      if (action === "update_cancel") {
        cancel();
        return null;
      }
      return original(action, data);
    };
  });
  await page.getByRole("button", { name: "About" }).click();
  await page.getByRole("button", { name: "Check for updates" }).click();
  await page.getByRole("button", { name: "Download and install" }).click();
  await expect(page.getByRole("progressbar")).toHaveAttribute("value", "23");
  await page.getByRole("button", { name: "Cancel download" }).click();
  await expect(page.getByText("Download cancelled.")).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Retry installation" }),
  ).toBeHidden();
});

test("Preferences keeps the audio controls visible and shortcut labels clear of reset buttons", async ({
  page,
}) => {
  for (const [width, height] of [
    [800, 580],
    [960, 650],
    [1120, 720],
    [1280, 800],
    [1440, 900],
  ]) {
    await page.setViewportSize({ width, height });
    await page.evaluate(() => document.fonts.ready);
    await expect(
      page.getByRole("slider", { name: "Feedback volume" }),
    ).toBeInViewport({ ratio: 1 });
    await page.getByRole("button", { name: "Shortcuts", exact: true }).click();
    const overlap = await page.locator(".key-card").evaluateAll((cards) =>
      cards.some((card) => {
        const label = card.querySelector("h3 .info")!.getBoundingClientRect();
        const reset = card
          .querySelector(".icon-button")!
          .getBoundingClientRect();
        return (
          label.right > reset.left &&
          label.top < reset.bottom &&
          reset.top < label.bottom
        );
      }),
    );
    await page
      .getByRole("button", { name: "Preferences", exact: true })
      .click();
    expect(overlap, "Shortcut controls at " + width).toBe(false);
  }
});

test("missing cleanup runtime links to both downloads and saves the selected engine", async ({
  page,
}) => {
  await page.getByRole("button", { name: "Set up cleanup" }).click();
  await expect(page.getByRole("tab", { name: "Cleanup" })).toHaveAttribute(
    "aria-selected",
    "true",
  );
  for (const backend of ["CPU", "GPU"]) {
    await page
      .getByRole("button", { name: "Download " + backend, exact: true })
      .click();
    await expect(
      page.getByText(
        "C:\\runtime\\" + backend.toLowerCase() + "\\llama-server.exe",
        { exact: true },
      ),
    ).toBeVisible();
  }
  const mode = page.getByRole("group", { name: "Cleanup processing" });
  await expect(mode.getByRole("button", { name: "Automatic" })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  await mode.getByRole("button", { name: "GPU" }).click();
  await expect(mode.getByRole("button", { name: "GPU" })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  await mode.getByRole("button", { name: "CPU" }).click();
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          JSON.parse(localStorage.getItem("test-settings") || "{}").llamaServer,
      ),
    )
    .toBe("C:\\runtime\\cpu\\llama-server.exe");
  await page.reload();
  await expect(
    page.getByRole("heading", { name: "Preferences", exact: true }).first(),
  ).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Set up cleanup" }),
  ).toHaveCount(0);
});

test("installing a GPU engine preserves explicit CPU until Automatic is chosen", async ({
  page,
}) => {
  await page.getByRole("button", { name: "Set up cleanup" }).click();
  const mode = page.getByRole("group", { name: "Cleanup processing" });
  await expect(mode.getByRole("button", { name: "GPU" })).toBeDisabled();
  await page.getByRole("button", { name: "Download CPU", exact: true }).click();
  await mode.getByRole("button", { name: "CPU" }).click();
  await page.getByRole("button", { name: "Download GPU", exact: true }).click();
  await expect(mode.getByRole("button", { name: "CPU" })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  await expect(page.getByText(/runtime.*cpu.*llama-server/)).toBeVisible();
  await mode.getByRole("button", { name: "Automatic" }).click();
  await expect(page.getByText(/runtime.*gpu.*llama-server/)).toBeVisible();
});
test("refresh replaces only the active catalog, retains it offline and downloads the selected revision", async ({
  page,
}) => {
  await page.evaluate(() => {
    const original = window.__WISPR_BROKE_TEST_API__!;
    let updated = false;
    window.__WISPR_BROKE_TEST_API__ = async (action, data) => {
      if (action === "refresh_catalog") {
        if (updated) throw Error("Offline. Saved list kept.");
        updated = true;
        return { count: 1, speechLanguages: ["en", "hi"] };
      }
      if (action === "download_start")
        document.body.dataset.request = JSON.stringify(data);
      const result = await original(action, data);
      if (action === "models" && data?.kind === "cleanup" && updated) {
        const library = result as {
          catalog: {
            model: { name: string; id: string };
            variants: { sha256: string }[];
          }[];
        };
        const item = library.catalog[0];
        item.model.name = "New cleanup GGUF";
        item.model.id = "new";
        item.variants[0].sha256 = "a".repeat(64);
      }
      return result;
    };
  });
  await page.getByRole("button", { name: "Models", exact: true }).click();
  await page.getByRole("tab", { name: "Cleanup" }).click();
  const refresh = page.getByRole("button", { name: "Refresh list" });
  await refresh.click();
  const download = page.getByRole("button", {
    name: "Download New cleanup GGUF",
  });
  await expect(download).toBeVisible();
  await refresh.click();
  await expect(page.getByText(/Offline. Saved list kept/)).toBeVisible();
  await download.click();
  await expect(page.locator("body")).toHaveAttribute(
    "data-request",
    JSON.stringify({
      kind: "cleanup",
      model: 0,
      variant: 0,
      id: "new",
      sha256: "a".repeat(64),
    }),
  );
  await expect(refresh).toBeDisabled();
});

for (const platform of ["linux", "macos"]) {
  test(
    platform + " shares models and shows supported controls",
    async ({ page }) => {
      await page.goto("/?platform=" + platform);
      await expect(
        page.getByText("Preferred languages", { exact: true }),
      ).toBeVisible();
      await page
        .getByRole("button", { name: "Shortcuts", exact: true })
        .click();
      await expect(page.locator(".key-card")).toHaveCount(2);
      await expect(page.getByText("Mute while recording")).toHaveCount(0);
      await page.getByRole("button", { name: "Models", exact: true }).click();
      await expect(
        page.getByRole("heading", { name: "Transcriber", exact: true }),
      ).toBeVisible();
      await page.getByRole("tab", { name: "Cleanup", exact: true }).click();
      await expect(page.getByText(/built-in CPU engine/)).toBeVisible();
      await expect(page.getByText("Cleanup processing")).toHaveCount(0);
    },
  );
}

test("WAV imports remain readable with history off", async ({ page }) => {
  await page.goto("/?history=off");
  await page.getByRole("button", { name: "History", exact: true }).click();
  const text = page.getByText("Temporary file transcription");
  await page.getByRole("button", { name: "Transcribe file" }).click();
  await expect(text).toBeVisible();
  await page
    .getByRole("button", { name: "Dismiss", exact: true })
    .first()
    .click();
  await expect(text).toHaveCount(0);
});

test("performance profiles autosave and preserve the custom timeout", async ({
  page,
}) => {
  const advanced = () =>
    page.getByRole("button", { name: "Performance", exact: true }).click();
  await advanced();
  const profile = page.getByRole("combobox", { name: "Performance profile" });
  await expect(profile).toHaveText("Balanced");
  await profile.click();
  await page.getByRole("option", { name: "Custom" }).click();
  const timer = page.getByRole("combobox", { name: "Unload models" });
  await expect(timer).toHaveText("After 5 minutes");
  await timer.click();
  await page.getByRole("option", { name: "After 15 minutes" }).click();
  await profile.click();
  await page.getByRole("option", { name: "Efficiency" }).click();
  await expect(timer).toHaveCount(0);
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          JSON.parse(localStorage.getItem("test-settings") || "{}").preferences
            ?.performanceProfile,
      ),
    )
    .toBe("efficiency");
  await page.reload();
  await advanced();
  await expect(profile).toHaveText("Efficiency");
  await profile.click();
  await page.getByRole("option", { name: "Custom" }).click();
  await expect(timer).toHaveText("After 15 minutes");
});

test("sidebar search opens performance and dictionary without resetting preferences", async ({
  page,
}) => {
  await page.keyboard.press("Control+k");
  const search = page.getByRole("searchbox", { name: "Search settings" });
  await expect(search).toBeFocused();
  await search.fill("ram");
  await search.press("Enter");
  await expect(page.getByText("10.0 GiB of 16.0 GiB used")).toBeVisible();
  await expect(page.getByText("Test GPU")).toBeVisible();
  await page.setViewportSize({ width: 800, height: 580 });
  await search.fill("custom words");
  await search.press("Enter");
  await expect(
    page.locator(".row-label").filter({ hasText: "Custom words" }),
  ).toBeVisible();
  const word = page.getByRole("textbox", { name: "Custom word", exact: true });
  await word.fill("Wispr Broke");
  await word.press("Enter");
  await page.getByRole("button", { name: "Remove Wispr Broke" }).click();
});

test("long device menus filter without changing the saved selection until confirmed", async ({
  page,
}) => {
  const mic = page.getByRole("combobox", { name: "Microphone", exact: true });
  await mic.click();
  const filter = page.getByRole("searchbox", { name: "Filter Microphone" });
  await filter.fill("USB Mic 4");
  await expect(page.getByRole("option")).toHaveCount(1);
  await filter.press("Enter");
  await expect(mic).toHaveText("USB Mic 4");
  await mic.click();
  await expect(filter).toHaveValue("");
});

test("Meetings opens the coming soon screen", async ({ page }) => {
  await page.getByRole("button", { name: "Meetings", exact: true }).click();
  await expect(
    page.getByRole("heading", { name: "Coming soon" }),
  ).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Start recording" }),
  ).toHaveCount(0);
});

test("import pasted or saved transcripts and generate notes without a speech model", async ({
  page,
}) => {
  await page.evaluate(() =>
    localStorage.setItem(
      "test-settings",
      JSON.stringify({
        llamaServer: "C:\\Engine\\llama-server.exe",
        speechModel: "",
      }),
    ),
  );
  await page.goto("/?previewMeetings");
  await page.evaluate(() => {
    history.replaceState(null, "", "/?previewMeetings");
    const original = window.__WISPR_BROKE_TEST_API__!;
    const id = "1797909900000";
    const status = {
      phase: "",
      id: "",
      revision: 0,
      seconds: 0,
      error: "",
      models: [
        {
          id: "lfm-transcript",
          kind: "summary",
          name: "Liquid LFM2 2.6B Transcript Q6_K",
          installed: true,
        },
      ],
    };
    let note = {
      id,
      title: "",
      duration: 0,
      complete: true,
      audio: false,
      names: {},
      turns: [],
      transcript: "",
      summary: "",
    };
    window.__WISPR_BROKE_TEST_API__ = async (action, payload) => {
      const data = payload as Record<string, string>;
      if (action === "meeting_status") return structuredClone(status);
      if (action === "meeting_list")
        return note.title
          ? [{ id, title: note.title, complete: true, imported: true }]
          : [];
      if (action === "meeting_import_transcript") {
        if (data.summary !== "lfm-transcript" || data.speaker || data.wav)
          throw Error("Unexpected model or audio");
        note = {
          ...note,
          title: data.title,
          transcript: data.transcript,
          summary: "",
        };
        status.revision++;
        return id;
      }
      if (action === "meeting_read") return structuredClone(note);
      if (action === "meeting_summarize") {
        if (data.id !== id) throw Error("Wrong transcript");
        status.id = id;
        status.phase = "summarizing";
        status.revision++;
        setTimeout(() => {
          note.summary = "## Actions\n- Priya will send the slides.";
          status.phase = "";
          status.revision++;
        }, 450);
        return id;
      }
      if (action === "meeting_delete") {
        note.title = "";
        status.revision++;
        return null;
      }
      return original(action, payload);
    };
  });
  const button = (name: string) =>
    page.getByRole("button", { name, exact: true });
  await button("Meetings").click();
  await button("Import transcript").click();
  const input = page.getByRole("textbox", { name: "Transcript", exact: true });
  await expect(button("Start recording")).toHaveCount(0);
  await expect(page.getByLabel("Speaker model")).toHaveCount(0);
  await input.fill("  \n ");
  await expect(button("Generate notes")).toBeDisabled();
  const text =
    "[00:04] Alex: Friday works.\n\n  Priya: I’ll send the slides on Thursday.";
  await input.fill(text);
  await page.getByLabel("Meeting title").fill("Launch review");
  await page.screenshot({
    path: "test-results/meeting-import.png",
    animations: "disabled",
  });
  await button("Generate notes").click();
  await expect(page.getByText("Writing notes")).toBeVisible();
  await expect(
    page.getByText("Priya will send the slides.", { exact: false }),
  ).toBeVisible();
  await expect(button("Speakers")).toHaveCount(0);
  await expect(button("Remove audio")).toHaveCount(0);
  await page.getByLabel("Check against transcript").fill("THURSDAY priya");
  await expect(page.locator(".meeting-check article")).toContainText("Line 3");
  await button("Transcript").click();
  expect(await page.locator(".meeting-original").textContent()).toBe(text);
  await button("All meetings").click();
  await expect(page.locator(".meeting-item")).toContainText("Transcript");
  await page.locator(".meeting-item").click();
  await expect(button("Regenerate notes")).toBeVisible();
  await button("Delete meeting").click();
  await button("Confirm").click();
  await page.setViewportSize({ width: 820, height: 600 });
  await button("Import transcript").click();
  const file = page.getByLabel("Transcript file");
  await file.setInputFiles({
    name: "oversized.txt",
    mimeType: "text/plain",
    buffer: Buffer.alloc(512 * 1024 + 1),
  });
  await expect(page.getByRole("alert")).toContainText("512 KB");
  await file.setInputFiles({
    name: "Team review.txt",
    mimeType: "text/plain",
    buffer: Buffer.from(text),
  });
  await expect(input).toHaveValue(text);
  await expect(page.getByLabel("Meeting title")).toHaveValue("Team review");
  await page.screenshot({
    path: "test-results/meeting-import-small.png",
    animations: "disabled",
  });
  expect(
    await page
      .locator(".meetings")
      .evaluate((el) => el.scrollWidth - el.clientWidth),
  ).toBeLessThanOrEqual(1);
  await button("Generate notes").click();
  await expect(
    page.getByRole("heading", { name: "Team review" }),
  ).toBeVisible();
  await expect(button("Regenerate notes")).toBeVisible();
});

test("save a transcript for later without the summarizer", async ({ page }) => {
  await page.evaluate(() => {
    history.replaceState(null, "", "/?previewMeetings");
    const original = window.__WISPR_BROKE_TEST_API__!;
    let text = "";
    window.__WISPR_BROKE_TEST_API__ = async (action, payload) => {
      if (action === "meeting_status")
        return {
          id: "",
          phase: "",
          revision: 0,
          models: [
            {
              id: "lfm-transcript",
              kind: "summary",
              name: "Liquid LFM2",
              installed: false,
              size: 2110829312,
            },
          ],
        };
      if (action === "meeting_list") return [];
      if (action === "meeting_import_transcript") {
        text = (payload as { transcript: string }).transcript;
        return "1797909900000";
      }
      if (action === "meeting_read")
        return {
          id: "1797909900000",
          title: "Saved",
          transcript: text,
          complete: true,
          turns: [],
          names: {},
          summary: "",
        };
      if (action === "meeting_summarize") throw Error("No model installed");
      return original(action, payload);
    };
  });
  await page.getByRole("button", { name: "Meetings", exact: true }).click();
  await page.getByRole("button", { name: "Import transcript" }).click();
  await page
    .getByRole("textbox", { name: "Transcript", exact: true })
    .fill("Review the release on Friday.");
  await expect(
    page.getByText("Download the summarizer under Meetings", { exact: false }),
  ).toBeVisible();
  await page.getByRole("button", { name: "Save transcript" }).click();
  await expect(page.locator(".meeting-original")).toHaveText(
    "Review the release on Friday.",
  );
  await expect(page.getByRole("alert")).toHaveCount(0);
  await expect(
    page.getByRole("button", { name: "Generate notes" }),
  ).toBeDisabled();
  await expect(
    page.getByText("Transcript saved.", { exact: false }),
  ).toBeVisible();
});

test("meeting models, floating transcript, recording controls and name review", async ({
  page,
}) => {
  await page.evaluate(() => {
    history.replaceState(null, "", "/?previewMeetings");
    const original = window.__WISPR_BROKE_TEST_API__!;
    const id = "1797909900000";
    const models = [
      {
        id: "wespeaker",
        kind: "speaker",
        name: "WeSpeaker ResNet34 LM",
        installed: false,
        size: 26530589,
      },
      {
        id: "campplus",
        kind: "speaker",
        name: "3D-Speaker CAM++",
        installed: true,
        size: 29596979,
      },
      {
        id: "lfm-transcript",
        kind: "summary",
        name: "Liquid LFM2 2.6B Transcript Q6_K",
        installed: true,
        size: 2110829312,
      },
    ];
    const status = {
      phase: "",
      id: "",
      revision: 0,
      seconds: 0,
      paused: false,
      muted: false,
      error: "",
      models,
    };
    const note = {
      id,
      title: "",
      duration: 16000,
      complete: false,
      names: {} as Record<number, string>,
      audio: true,
      summary: "",
      turns: [
        {
          start: 1000,
          end: 4100,
          text: "Please review the new mockups and send your feedback.",
          speaker: 1,
        },
      ],
    };
    window.__WISPR_BROKE_TEST_API__ = async (action, data) => {
      const d = data as Record<string, string>;
      if (action === "meeting_status") return structuredClone(status);
      if (action === "meeting_list") return note.title ? [note] : [];
      if (action === "meeting_begin") {
        if (d.speaker !== "campplus" || d.summary !== "lfm-transcript")
          throw Error("Wrong model");
        note.title = d.title;
        status.phase = "recording";
        status.id = id;
        status.revision++;
        return id;
      }
      if (action === "meeting_popup") {
        localStorage.setItem("popup", status.id);
        return null;
      }
      if (action === "meeting_control") {
        if (d.id !== id) throw Error("Wrong meeting");
        if (d.op === "mute") status.muted = !status.muted;
        if (d.op === "pause") status.paused = !status.paused;
        if (d.op === "stop") {
          status.phase = "";
          note.complete = true;
          status.revision++;
        }
        return null;
      }
      if (action === "meeting_read") return structuredClone(note);
      if (action === "meeting_rename") {
        note.names[Number(d.speaker)] = d.name;
        status.revision++;
        return null;
      }
      if (action === "meeting_reassign") {
        note.turns[Number(d.index)].speaker = Number(d.speaker);
        note.summary = "";
        status.revision++;
        return null;
      }
      if (action === "meeting_summarize") {
        status.revision++;
        note.summary = "Review mockups with " + note.names[1];
        return null;
      }
      if (action === "meeting_remove_audio") {
        status.revision++;
        note.audio = false;
        return null;
      }
      return original(action, data);
    };
  });
  const button = (name: string) =>
    page.getByRole("button", { name, exact: true });
  await button("Meetings").click();
  await expect(button("Start recording")).toBeDisabled();
  await page.getByRole("combobox", { name: "Speaker model" }).click();
  await page.getByRole("option", { name: "3D-Speaker CAM++" }).click();
  await page.getByRole("combobox", { name: "Summary model" }).click();
  await expect(page.getByRole("option")).toHaveCount(1);
  await page.keyboard.press("Escape");
  await page.getByLabel("Meeting title").fill("Product design");
  await page.getByRole("switch", { name: "Floating transcript" }).click();
  await page.screenshot({
    path: "test-results/meetings.png",
    animations: "disabled",
  });
  await page.setViewportSize({ width: 820, height: 600 });
  await expect
    .poll(() =>
      page
        .locator(".meetings")
        .evaluate((el) => el.scrollWidth - el.clientWidth),
    )
    .toBeLessThanOrEqual(1);
  await button("Start recording").click();
  await expect(
    page.getByText("Please review the new mockups and send your feedback."),
  ).toBeVisible();
  expect(await page.evaluate(() => localStorage.getItem("popup"))).toBe(
    "1797909900000",
  );
  await button("Mute microphone").click();
  await expect(button("Unmute microphone")).toBeVisible();
  await button("Pause").click();
  await button("Resume").click();
  await button("Stop").click();
  await expect(button("All meetings")).toBeVisible();
  await button("Speakers").click();
  await page.getByText("Match names from a transcript").click();
  await page
    .getByLabel("Named transcript")
    .fill("Sam: Please review the new mockups and send your feedback.");
  await button("Suggest names").click();
  await button("Use Sam").click();
  await expect(page.getByLabel("Name for speaker 1")).toHaveValue("Sam");
  await button("Apply").click();
  await button("Transcript").click();
  await expect(page.getByText("Sam", { exact: true })).toBeVisible();
  await button("Generate notes").click();
  await expect(page.getByText("Review mockups with Sam")).toBeVisible();
  await page.getByLabel("Check against transcript").fill("feedback SAM");
  await expect(page.locator(".meeting-check article")).toContainText(
    "Sam00:01",
  );
  await page.getByLabel("Check against transcript").fill("Missing");
  await expect(
    page.getByText("No matching turns.", { exact: false }),
  ).toBeVisible();
  await button("Transcript").click();
  await button("Correct speaker at 00:01").click();
  await page.getByRole("combobox", { name: "Assign this turn" }).click();
  await page.getByRole("option", { name: "New speaker" }).click();
  await expect(page.getByText("Speaker 2", { exact: true })).toBeVisible();
  await expect(button("Generate notes")).toBeVisible();
  await button("Remove audio").click();
  await button("Confirm").click();
  await expect(button("Remove audio")).toHaveCount(0);
  await button("All meetings").click();
  await expect(page.getByText("Product design")).toBeVisible();
});

test("empty model library offers both recommended downloads and selects each result", async ({
  page,
}) => {
  await page.evaluate(() =>
    localStorage.setItem(
      "test-settings",
      JSON.stringify({ needsModels: true, speechModel: "", enhancerModel: "" }),
    ),
  );
  await page.reload();
  await page.getByRole("button", { name: "Download both" }).click();
  await expect(page.getByText("Selected", { exact: true })).toHaveCount(2);
  await page.getByRole("button", { name: "Done" }).click();
  await expect
    .poll(() =>
      page.evaluate(() =>
        JSON.parse(localStorage.getItem("test-settings") || "{}"),
      ),
    )
    .toMatchObject({
      speechModel: "speech.gguf",
      enhancerModel: "cleanup.gguf",
    });
});

test("corrections are opt-in and clear all requires confirmation", async ({
  page,
}) => {
  await page.getByRole("button", { name: "Dictionary", exact: true }).click();
  const master = page.getByRole("switch", { name: "Learn from corrections" });
  await expect(master).not.toBeChecked();
  await master.click();
  await expect(
    page.getByRole("switch", {
      name: "Automatically apply repeated corrections",
    }),
  ).not.toBeChecked();
  await page.getByLabel("Original phrase").fill("get hub");
  await page.getByLabel("Corrected phrase").fill("GitHub");
  await page.getByRole("button", { name: "Add correction" }).click();
  const phrase = page
    .locator(".voice-custom strong")
    .filter({ hasText: "GitHub" });
  await expect(phrase).toBeVisible();
  await page.getByRole("button", { name: "Clear all", exact: true }).click();
  await expect(phrase).toBeVisible();
  await page.getByRole("button", { name: "Confirm clear all" }).click();
  await expect(phrase).toHaveCount(0);
});
