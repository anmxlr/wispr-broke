import { test, expect } from "@playwright/test";

test("floating meeting window follows new turns and can hide without stopping", async ({
  page,
}) => {
  await page.setViewportSize({ width: 334, height: 474 });
  await page.addInitScript(() => {
    Object.defineProperty(window, "isTauri", { value: true });
    Object.defineProperty(window, "__TAURI_INTERNALS__", {
      value: { metadata: { currentWindow: { label: "meeting-live" } } },
    });
    const id = "1797909900000";
    window.__WISPR_BROKE_TEST_API__ = async (action) => {
      const revision = Number(sessionStorage.getItem("revision") || "1");
      if (action === "meeting_status")
        return { phase: "recording", id, revision, seconds: 42, models: [] };
      if (action === "meeting_read")
        return {
          id,
          names: { 1: "Sam" },
          turns: Array.from({ length: revision }, (_, i) => ({
            start: i * 1000,
            end: (i + 1) * 1000,
            speaker: i % 2,
            text: "Turn " + i,
          })),
        };
      if (action === "meeting_popup_close")
        sessionStorage.setItem("closed", "true");
      if (action === "meeting_control")
        sessionStorage.setItem("control", "true");
      return null;
    };
  });
  await page.goto("/");
  await expect(page.getByText("Turn 0")).toBeVisible();
  await page.evaluate(() => sessionStorage.setItem("revision", "108"));
  await expect(page.getByText("Turn 107")).toBeInViewport();
  await expect(page.getByRole("article")).toHaveCount(100);
  await expect(page.getByRole("button", { name: "Stop" })).toBeInViewport();
  expect(
    await page.evaluate(() => document.body.scrollWidth),
  ).toBeLessThanOrEqual(334);
  await page.screenshot({ path: "test-results/meeting-live.png" });
  await page.getByRole("button", { name: "Hide transcript" }).click();
  expect(await page.evaluate(() => sessionStorage.getItem("closed"))).toBe(
    "true",
  );
  expect(
    await page.evaluate(() => sessionStorage.getItem("control")),
  ).toBeNull();
});
