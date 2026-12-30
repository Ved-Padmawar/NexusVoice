import { describe, it, expect, vi, beforeEach } from "vitest";
import { fireEvent, screen, waitFor } from "@testing-library/react";
import App from "../../app/App";
import { mirror, renderWithQuery, type Send } from "../utils";
import { useAppStore } from "../../app/store/useAppStore";
import { invoke } from "@tauri-apps/api/core";

vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({}),
}));

vi.mock("@tauri-apps/api/webview", () => ({
  getCurrentWebview: () => ({
    onDragDropEvent: () => Promise.resolve(() => {}),
  }),
}));

vi.mock("@tauri-apps/plugin-updater", () => ({
  check: vi.fn(() => Promise.resolve(null)),
}));

describe("App", () => {
  let send: Send;

  beforeEach(async () => {
    vi.mocked(invoke).mockReset();
    vi.mocked(invoke).mockImplementation((cmd: string) => {
      if (cmd === "get_transcripts") return Promise.resolve([]);
      // React Query rejects `undefined` as query data.
      if (cmd === "get_usage_stats")
        return Promise.resolve({
          totalWords: 0,
          speakingTimeSeconds: 0,
          totalSessions: 0,
          avgPaceWpm: 0,
        });
      return Promise.resolve(null);
    });
    useAppStore.setState({
      theme: "steel",
      starting: false,
      // Otherwise the first-run model picker mounts over the app.
      modelChosen: true,
    });
    send = await mirror();
  });

  it("reads the dashboard's totals again while another page is open", async () => {
    const reads = (command: string) => vi.mocked(invoke).mock.calls.filter(([cmd]) => cmd === command).length;
    renderWithQuery(<App />);
    expect(await screen.findByText("Recent dictations")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("link", { name: /dictionary/i }));
    await waitFor(() => expect(screen.queryByText("Recent dictations")).not.toBeInTheDocument());
    const before = [reads("get_usage_stats"), reads("get_daily_words")];
    await send({ slice: "historyTotals", rev: 1, value: 1 });
    await waitFor(() => expect([reads("get_usage_stats"), reads("get_daily_words")]).toEqual(before.map(n => n + 1)));
  });

  it("finds a setting by another word for it and opens its page", async () => {
    renderWithQuery(<App />);
    const search = await screen.findByRole("searchbox", { name: "Find a setting" });
    fireEvent.change(search, { target: { value: "dark" } });
    fireEvent.keyDown(search, { key: "Enter" });
    expect(await screen.findByRole("radiogroup", { name: "Window theme" })).toBeInTheDocument();
    // The results stay, to open another.
    expect(search).toHaveValue("dark");
    fireEvent.click(screen.getByRole("button", { name: "Clear search" }));
    expect(search).toHaveValue("");
  });
});
