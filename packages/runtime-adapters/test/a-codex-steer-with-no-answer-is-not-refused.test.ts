import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { createAppServerClient, isRequestTimeout } from "../src/app-server.js";
import { startCodexAppServerRun } from "../src/codex-app-server-run.js";
import type { AppServerRunProcess } from "../src/codex-app-server-run.js";
import { createCodexAppServerCommand } from "../src/commands.js";

/**
 * A STEER WITH NO ANSWER IN TIME IS NOT A REFUSAL (review 13 Dec 2026, finding E1).
 *
 * `turn/steer` is a request, and Codex's app-server takes the message at the running turn's next step. A server that
 * has not answered when the client stops waiting may still take it. `steer` read that silence as a no, and a message
 * the turn said no to is queued for the next turn, so one taken late was given twice. `steerOutcome` tells the three
 * apart, as the Rust app's `steer_outcome` does: taken, refused, or asked and not answered in time.
 */
function fakeServer() {
  const written: Array<Record<string, unknown>> = [];
  let emit: (chunk: string) => void = () => undefined;
  const process: AppServerRunProcess = {
    write: (line) => {
      for (const part of line.split("\n")) if (part.trim().length > 0) written.push(JSON.parse(part) as Record<string, unknown>);
    },
    kill: () => undefined,
    onData: (listener) => {
      emit = listener;
    },
    onExit: () => undefined,
  };
  const last = (method: string) => [...written].reverse().find((message) => message.method === method);
  return {
    process,
    answer: (id: number, result: unknown) => emit(`${JSON.stringify({ jsonrpc: "2.0", id, result })}\n`),
    fail: (id: number) => emit(`${JSON.stringify({ jsonrpc: "2.0", id, error: { code: -32600, message: "no active turn" } })}\n`),
    notify: (method: string, params: unknown) => emit(`${JSON.stringify({ jsonrpc: "2.0", method, params })}\n`),
    idOf: (method: string) => last(method)?.id as number | undefined,
    count: (method: string) => written.filter((message) => message.method === method).length,
  };
}
const settle = async (): Promise<void> => {
  for (let turn = 0; turn < 8; turn += 1) await Promise.resolve();
};

/** A run whose turn has started, so a steer is asked of the server. */
async function runningTurn() {
  const server = fakeServer();
  const run = startCodexAppServerRun({
    spawn: () => server.process,
    command: createCodexAppServerCommand({ executablePath: "/usr/bin/codex", prefixArgs: [] }, { workspacePath: "/work", sandbox: "workspace-write" }),
    prompt: "count the files",
    sandbox: "workspace-write",
    approvalPolicy: "never",
  });
  await settle();
  server.answer(server.idOf("initialize")!, { userAgent: "codex" });
  await settle();
  server.answer(server.idOf("thread/start")!, { thread: { id: "thread_9" } });
  await settle();
  server.answer(server.idOf("turn/start")!, { turn: { id: "turn_1" } });
  await settle();
  return { server, run };
}

/** How long the client waits for any answer (app-server.ts, DEFAULT_REQUEST_TIMEOUT_MS). */
const CLIENT_WAIT_MS = 120_000;

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

describe("a Codex steer with no answer in time", () => {
  it("is unanswered, not refused, when the server says nothing before the client stops waiting", async () => {
    const { server, run } = await runningTurn();
    const outcome = run.steerOutcome("Stop editing app.ts: Wren is changing it.");
    await settle();
    expect(server.count("turn/steer")).toBe(1);
    await vi.advanceTimersByTimeAsync(CLIENT_WAIT_MS);
    expect(await outcome).toBe("unanswered");
  });

  it("is still not a yes to steer, which stays a plain yes or no", async () => {
    const { run } = await runningTurn();
    const steered = run.steer("heads up");
    await vi.advanceTimersByTimeAsync(CLIENT_WAIT_MS);
    expect(await steered).toBe(false);
  });

  it("is refused when the server says no", async () => {
    const { server, run } = await runningTurn();
    const outcome = run.steerOutcome("late");
    await settle();
    server.fail(server.idOf("turn/steer")!);
    expect(await outcome).toBe("refused");
  });

  it("is taken when the server says yes", async () => {
    const { server, run } = await runningTurn();
    const outcome = run.steerOutcome("Stop at 100.");
    await settle();
    server.answer(server.idOf("turn/steer")!, { turnId: "turn_1" });
    expect(await outcome).toBe("taken");
  });

  it("is refused when the turn ends while it waits: an ended turn cannot take it, and its server is stopped", async () => {
    const { server, run } = await runningTurn();
    const outcome = run.steerOutcome("too late");
    await settle();
    server.notify("turn/completed", { threadId: "thread_9", turn: { id: "turn_1", status: "completed" } });
    expect(await outcome).toBe("refused");
  });

  it("is refused, without asking, once the turn is over", async () => {
    const { server, run } = await runningTurn();
    server.notify("turn/completed", { threadId: "thread_9", turn: { id: "turn_1", status: "completed" } });
    await settle();
    expect(await run.steerOutcome("after")).toBe("refused");
    expect(server.count("turn/steer")).toBe(0);
  });
});

describe("the app server client's wait for an answer", () => {
  function client() {
    return createAppServerClient({
      transport: { send: () => undefined, close: () => undefined },
      onNotification: () => undefined,
      onRequest: async () => null,
      requestTimeoutMs: 1_000,
    });
  }

  it("ends in an error that says it was not answered in time, told apart by its code", async () => {
    const unanswered = client().request("turn/steer").catch((error: unknown) => error);
    await vi.advanceTimersByTimeAsync(1_000);
    const error = await unanswered;
    expect(isRequestTimeout(error)).toBe(true);
    expect((error as { readonly code?: unknown }).code).toBe("request-timeout");
    expect((error as Error).message).toBe("The app server did not answer turn/steer in time.");
  });

  it("does not call a refusal, or a client closed under it, a timeout", async () => {
    const one = client();
    const refused = one.request("turn/steer").catch((error: unknown) => error);
    one.accept(`${JSON.stringify({ jsonrpc: "2.0", id: 1, error: { code: -32600, message: "no active turn" } })}\n`);
    expect(isRequestTimeout(await refused)).toBe(false);
    const two = client();
    const closed = two.request("turn/steer").catch((error: unknown) => error);
    two.dispose("The turn ended.");
    expect(isRequestTimeout(await closed)).toBe(false);
    expect(isRequestTimeout(new Error("The app server did not answer turn/steer in time."))).toBe(false);
  });
});
