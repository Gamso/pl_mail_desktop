/** Seconds before each new attempt; the last one repeats for as long as the page is shown. */
const WAITS = [5, 10, 20, 30, 60];

interface Reconnection {
  /** Asks the server: true when it answers, false to give up. Throws the reason when it does not. */
  attempt: () => Promise<boolean>;
  /** The server is back. */
  onBack: () => void;
  onError: (message: string) => void;
  /** Seconds left before the next attempt; 0 while one is under way. */
  onWait: (seconds: number) => void;
}

/** Tries to reach the server again by itself, less and less often, until it answers. */
export function createReconnection({ attempt, onBack, onError, onWait }: Reconnection) {
  let timer = 0;
  // Each start or stop makes the answers still on their way out of date.
  let round = 0;

  function wait(failures: number) {
    const mine = round;
    const due = Date.now() + WAITS[Math.min(failures, WAITS.length - 1)] * 1000;
    const tick = () => {
      if (mine !== round) return;
      // Read off the clock: timers are late after the computer slept.
      const left = Math.ceil((due - Date.now()) / 1000);
      if (left <= 0) return void tryNow(failures + 1);
      onWait(left);
      timer = window.setTimeout(tick, 1000);
    };
    tick();
  }

  async function tryNow(failures: number) {
    window.clearTimeout(timer);
    const mine = ++round;
    onWait(0);
    try {
      const back = await attempt();
      if (mine === round && back) onBack();
    } catch (error) {
      if (mine !== round) return;
      onError(String(error));
      wait(failures);
    }
  }

  function stop() {
    window.clearTimeout(timer);
    round++;
  }

  return {
    start() {
      stop();
      wait(0);
    },
    stop,
    /** Skips the wait, for a click or when the network comes back. */
    now: () => tryNow(0),
  };
}
