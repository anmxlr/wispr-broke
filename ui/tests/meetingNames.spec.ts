import { expect, test } from "@playwright/test";
import { suggestNames } from "../src/meetingNames";
const text = "I will send the final report to the team on Friday";
const other = "Please book the main conference room after lunch today";
test("name suggestions recognize timestamped lines and WebVTT across punctuation", () => {
  const match = suggestNames(
    [
      { speaker: 1, text },
      { speaker: 2, text: other },
    ],
    "[00:01:06] Priya Singh: I will send the final report to the team, on Friday.\n<v Alex>" +
      other +
      "</v>",
    [],
  );
  expect(Array.from(match)).toEqual([
    [1, "Priya Singh"],
    [2, "Alex"],
  ]);
});
test("name suggestions skip local speech, overlap, brief phrases and ambiguous matches", () => {
  const turns = [{ speaker: 1, text }];
  const labels = "Sam: " + text;
  expect(suggestNames(turns, labels + "\nMax: " + text, []).size).toBe(0);
  expect(suggestNames(turns, labels, ["SAM"]).size).toBe(0);
  expect(
    suggestNames(
      [...turns, { speaker: 2, text: other }],
      labels + "\nSam: " + other,
      [],
    ).size,
  ).toBe(0);
  expect(
    suggestNames(
      [...turns, { speaker: 1, text: other }],
      labels + "\nAlex: " + other,
      [],
    ).size,
  ).toBe(0);
  expect(
    suggestNames(
      [
        { speaker: 0, text },
        { speaker: -1, text },
        { speaker: 3, text: "I will send the" },
      ],
      labels,
      [],
    ).size,
  ).toBe(0);
});
