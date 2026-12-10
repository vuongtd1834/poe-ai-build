import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { App } from "../../app";
import { initialJob, jobReducer } from "../../features/analysis/use-analysis-job";
import { initI18n } from "../../i18n/i18n-init";
import { BridgeProvider } from "../bridge-context";
import { createFakeBridge, sampleResult } from "./fake-bridge";

initI18n("en");

function renderApp(fake = createFakeBridge()) {
  render(
    <BridgeProvider bridge={fake.bridge}>
      <App />
    </BridgeProvider>,
  );
  return fake;
}

async function startAnalysis() {
  const start = await screen.findByRole("button", { name: "Start analysis" });
  await waitFor(() => expect((start as HTMLButtonElement).disabled).toBe(false));
  fireEvent.click(start);
}

describe("analysis flow", () => {
  it("starts an analysis with the chosen class and profile and shows the ranking", async () => {
    const fake = renderApp();
    await startAnalysis();
    await waitFor(() =>
      expect(fake.bridge.analysisStart).toHaveBeenCalledWith(
        expect.objectContaining({ class: expect.any(String), profile: expect.any(String) }),
      ),
    );
    const board = await screen.findByRole("region", { name: "Ranking" });
    const s = within(board).getByLabelText("Rank S");
    expect(within(s).getByText("Firestorm")).toBeTruthy();
    expect(within(board).getByLabelText("Rank A")).toBeTruthy();
    expect(within(board).getByText(/Shortlist by Claude \(sonnet\)/)).toBeTruthy();
  });

  it("opens build detail with tiers, AI warning and a working copy button", async () => {
    const writeText = vi.fn(async () => {});
    Object.assign(navigator, { clipboard: { writeText } });
    renderApp();
    await startAnalysis();
    fireEvent.click(await screen.findByRole("button", { name: /Firestorm/ }));
    const detail = await screen.findByRole("region", { name: "Build detail" });
    expect(within(detail).getByText("AI-generated, may be wrong.")).toBeTruthy();
    expect(within(detail).getByRole("tab", { name: "Endgame" }).getAttribute("aria-selected")).toBe(
      "true",
    );
    fireEvent.click(within(detail).getByRole("button", { name: "Copy PoB code" }));
    const top = sampleResult.job.combos.find((c) => c.rank === "S")!;
    await waitFor(() => expect(writeText).toHaveBeenCalledWith(top.endgame!.code));
    expect(await within(detail).findByText("Copied")).toBeTruthy();
    fireEvent.click(within(detail).getByRole("tab", { name: "League start" }));
    expect(
      within(detail).getByRole("tab", { name: "League start" }).getAttribute("aria-selected"),
    ).toBe("true");
  });

  it("shows a busy error when another job holds the slot", async () => {
    const fake = createFakeBridge({
      analysisStart: vi.fn(async () => {
        throw { kind: "busy", message: "analysis running" };
      }),
    });
    renderApp(fake);
    await startAnalysis();
    expect(await screen.findByRole("alert")).toBeTruthy();
    expect(screen.queryByRole("region", { name: "Ranking" })).toBeNull();
  });

  it("tracks progress events and lists cached results", async () => {
    let finish: (r: typeof sampleResult) => void = () => {};
    const fake = createFakeBridge({
      analysisStart: vi.fn(() => new Promise<typeof sampleResult>((r) => (finish = r))),
      analysisListCached: vi.fn(async () => [sampleResult]),
    });
    renderApp(fake);
    expect(await screen.findByRole("region", { name: "Earlier analyses" })).toBeTruthy();
    await startAnalysis();
    await act(async () => fake.emitAnalysis({ kind: "stage", stage: "shortlist" }));
    expect(await screen.findByRole("button", { name: "Cancel" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(fake.bridge.analysisCancel).toHaveBeenCalled();
    await act(async () => finish(sampleResult));
    expect(await screen.findByRole("region", { name: "Ranking" })).toBeTruthy();
  });
});

describe("jobReducer", () => {
  it("resets counts on a new stage and stores the finished result", () => {
    let s = jobReducer(initialJob, { type: "start", at: 1 });
    expect(s.running).toBe(true);
    s = jobReducer(s, { type: "event", event: { kind: "stage", stage: "optimize" } });
    expect(s.stage).toBe("optimize");
    s = jobReducer(s, { type: "finished", result: sampleResult });
    expect(s.running).toBe(false);
    expect(s.result).toBe(sampleResult);
    // Events after the job ended are ignored.
    expect(jobReducer(s, { type: "event", event: { kind: "stage", stage: "x" } })).toBe(s);
  });
});

describe("review fixes", () => {
  it("keeps the shown result when a new start is rejected as busy", () => {
    const shown = jobReducer(initialJob, { type: "show", result: sampleResult });
    const started = jobReducer(shown, { type: "start", at: 2 });
    const failed = jobReducer(started, {
      type: "failed",
      error: { kind: "busy", message: "x" } as never,
    });
    expect(failed.result).toBe(sampleResult);
  });

  it("shows the code in a read-only box when the clipboard is blocked", async () => {
    Object.assign(navigator, {
      clipboard: { writeText: vi.fn(async () => Promise.reject(new Error("denied"))) },
    });
    renderApp();
    await startAnalysis();
    fireEvent.click(await screen.findByRole("button", { name: /Firestorm/ }));
    fireEvent.click(await screen.findByRole("button", { name: "Copy PoB code" }));
    const box = await screen.findByLabelText(/Clipboard blocked/);
    expect((box as HTMLTextAreaElement).readOnly).toBe(true);
  });
});
