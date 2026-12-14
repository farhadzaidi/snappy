import { describe, expect, it } from "vitest";

import { FAKE_UNINSTALL_LINES, FakeUninstaller } from "../bridge/fake/fakeUninstaller";
import { Uninstalling } from "./uninstalling";

describe("uninstalling", () => {
  it("asks first, and cancelling changes nothing", () => {
    const uninstaller = new FakeUninstaller();
    const uninstalling = new Uninstalling(uninstaller);
    uninstalling.ask();
    expect(uninstalling.step.get()).toEqual({ step: "asking" });
    uninstalling.cancel();
    expect(uninstalling.step.get()).toBeNull();
    expect(uninstaller.runs).toEqual([]);
  });

  it("nothing starts without asking first", async () => {
    const uninstaller = new FakeUninstaller();
    await new Uninstalling(uninstaller).start(true);
    expect(uninstaller.runs).toEqual([]);
  });

  it("shows each line as it's said, then that Snappy is uninstalled", async () => {
    const uninstaller = new FakeUninstaller();
    uninstaller.hold();
    const uninstalling = new Uninstalling(uninstaller);
    uninstalling.ask();
    const finished = uninstalling.start(false);
    await Promise.resolve();
    expect(uninstalling.step.get()).toEqual({ step: "running", lines: [FAKE_UNINSTALL_LINES[0]] });
    uninstalling.cancel();
    expect(uninstalling.step.get()?.step).toBe("running");

    uninstaller.release();
    await finished;
    expect(uninstalling.step.get()).toEqual({ step: "uninstalled", lines: FAKE_UNINSTALL_LINES });
    expect(uninstaller.runs).toEqual([false]);
  });

  it("deletes the settings only when asked", async () => {
    const uninstaller = new FakeUninstaller();
    const uninstalling = new Uninstalling(uninstaller);
    uninstalling.ask();
    await uninstalling.start(true);
    expect(uninstaller.runs).toEqual([true]);
  });

  it("a failure stays on screen, and closing goes back to the app while the daemon is there", async () => {
    const uninstaller = new FakeUninstaller();
    uninstaller.lines = ["Snappy didn't quit. Quit it from its menu, then run this again."];
    uninstaller.outcome = { succeeded: false, daemonConnected: true };
    const uninstalling = new Uninstalling(uninstaller);
    uninstalling.ask();
    await uninstalling.start(false);
    expect(uninstalling.step.get()).toEqual({
      step: "failed",
      lines: uninstaller.lines,
      message: null,
      daemonConnected: true,
    });
    uninstalling.close();
    expect(uninstalling.step.get()).toBeNull();
    expect(uninstaller.quitCount).toBe(0);
  });

  it("closing after a failure that quit the daemon closes the app", async () => {
    const uninstaller = new FakeUninstaller();
    uninstaller.outcome = { succeeded: false, daemonConnected: false };
    const uninstalling = new Uninstalling(uninstaller);
    uninstalling.ask();
    await uninstalling.start(false);
    uninstalling.close();
    expect(uninstaller.quitCount).toBe(1);
  });

  it("an uninstall that can't start says why", async () => {
    const uninstaller = new FakeUninstaller();
    uninstaller.refusal = "Snappy couldn't start uninstalling. Run snappy uninstall in a terminal instead.";
    const uninstalling = new Uninstalling(uninstaller);
    uninstalling.ask();
    await uninstalling.start(false);
    expect(uninstalling.step.get()).toEqual({
      step: "failed",
      lines: [],
      message: uninstaller.refusal,
      daemonConnected: true,
    });
  });
  it("OK after a complete uninstall closes the app", async () => {
    const uninstaller = new FakeUninstaller();
    const uninstalling = new Uninstalling(uninstaller);
    uninstalling.finish();
    expect(uninstaller.quitCount).toBe(0);
    uninstalling.ask();
    await uninstalling.start(false);
    uninstalling.finish();
    expect(uninstaller.quitCount).toBe(1);
  });
});
