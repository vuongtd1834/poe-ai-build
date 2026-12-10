import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { App } from "../../app";
import { initI18n } from "../../i18n/i18n-init";
import { BridgeProvider } from "../bridge-context";
import { toUiError } from "../ui-error";
import { createFakeBridge, installedStatus } from "./fake-bridge";

initI18n("en");

function renderApp(fake = createFakeBridge()) {
  render(
    <BridgeProvider bridge={fake.bridge}>
      <App />
    </BridgeProvider>,
  );
  return fake;
}

describe("setup shell", () => {
  it("shows the installed engine and saves settings edits", async () => {
    const fake = renderApp();
    expect(await screen.findByText("Engine 0.24.0 ready.")).toBeTruthy();
    const llm = await screen.findByLabelText("Use Claude for shortlists and explanations");
    fireEvent.click(llm);
    await waitFor(() =>
      expect(fake.bridge.saveSettings).toHaveBeenCalledWith(
        expect.objectContaining({ llmEnabled: true, league: "Standard" }),
      ),
    );
  });

  it("installs a missing engine with progress, and shows busy errors", async () => {
    let resolve: (v: typeof installedStatus) => void = () => {};
    const fake = createFakeBridge({
      pobStatus: vi.fn(async () => ({
        ...installedStatus,
        activeVersion: null,
        needsInstall: true,
      })),
      pobInstall: vi
        .fn()
        .mockRejectedValueOnce({ kind: "busy", message: "a job is using the PoB engine" })
        .mockImplementationOnce(() => new Promise((r) => (resolve = r))),
    });
    renderApp(fake);
    fireEvent.click(await screen.findByText("Install engine"));
    expect(await screen.findByText("Busy: another task is using the engine.")).toBeTruthy();
    fireEvent.click(screen.getByText("Install engine"));
    act(() => fake.emitProgress({ stage: "extracting", done: 3, total: 10 }));
    expect(await screen.findByText("Verifying files 3/10")).toBeTruthy();
    await act(async () => resolve(installedStatus));
    expect(await screen.findByText("Engine 0.24.0 ready.")).toBeTruthy();
  });
});

describe("toUiError", () => {
  it("maps every AppError kind and unknown throws", () => {
    expect(toUiError({ kind: "pob", message: "x" })).toEqual({ kind: "pob", message: "x" });
    expect(toUiError({ kind: "llm", reason: "timeout", message: "t" })).toEqual({
      kind: "llm",
      reason: "timeout",
      message: "t",
    });
    expect(toUiError({ kind: "cancelled" })).toEqual({ kind: "cancelled" });
    expect(toUiError({ kind: "busy" })).toEqual({ kind: "busy", message: "" });
    expect(toUiError(new Error("boom"))).toEqual({ kind: "unknown", message: "boom" });
  });
});
