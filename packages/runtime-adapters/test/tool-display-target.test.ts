import { describe, expect, it } from "vitest";
import { toolDisplayTarget } from "../src/tool-display-target.js";

describe("the display-only target", () => {
  it("keeps the first safe short string, never a body, prompt, secret or long argument", () => {
    expect(toolDisplayTarget({
      messageBody: "Do not show this body",
      taskPrompt: "Do not show this prompt",
      accessToken: "the token value",
      label: "x".repeat(201),
      notes: "not\none line",
      credentialUrl: "https://person:pass@example.test",
      fileName: "  source.ts  ",
      zAlternate: "other.ts",
    })).toBe("source.ts");
  });

  it("keeps credential acronyms, instructions and replacement text out of labels", () => {
    expect(toolDisplayTarget({
      APIKey: "not a title", apikey: "also hidden", instructions: "instruction text",
      replacement: "file content", identifier: "read_file", FileName: "actual.ts",
    }, "read_file")).toBe("actual.ts");
  });

  it("does not inspect nested data, and drops credentials even on unknown keys", () => {
    expect(toolDisplayTarget({ value: "Bearer abcdef012345", nested: { name: "hidden" }, file: "https://person:pass@example.test" })).toBeUndefined();
    expect(toolDisplayTarget({ value: "x".repeat(200) })).toBe("x".repeat(200));
  });
});
