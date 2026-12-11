"use strict";

const roundHistory = (() => {
  const prefix = "condor-result-v1:";
  const unsaved = new Map();

  function save(round) {
    if (!round.debrief || !round.recordKey) return false;
    const key = prefix + round.recordKey;
    if (unsaved.has(key)) return false;
    try {
      if (localStorage.getItem(key) !== null) return false;
    } catch {
      // The completed round can still be displayed in this tab.
    }
    const result = {
      market: round.mission.name,
      finishedAt: Date.now(),
      day: round.dailyDay,
      seed: round.replaySeed,
      pnl: round.pnl,
      drawdown: round.maxDrawdown,
    };
    try {
      localStorage.setItem(key, JSON.stringify(result));
    } catch {
      unsaved.set(key, result);
    }
    return true;
  }

  function valid(result) {
    return result && typeof result.market === "string"
      && Number.isSafeInteger(result.finishedAt) && Math.abs(result.finishedAt) <= 8.64e15
      && Number.isSafeInteger(result.pnl) && Number.isSafeInteger(result.drawdown)
      && (result.day === null || (Number.isInteger(result.day) && result.day >= 0 && result.day <= 100000000))
      && (result.seed === null || (Number.isInteger(result.seed) && result.seed >= 0 && result.seed <= 4294967295));
  }

  function read() {
    const results = new Map(unsaved);
    try {
      for (let index = 0; index < localStorage.length; index += 1) {
        const key = localStorage.key(index);
        if (!key?.startsWith(prefix)) continue;
        try {
          const result = JSON.parse(localStorage.getItem(key));
          if (valid(result)) results.set(key, result);
        } catch {
          // A malformed entry should not hide the rest of the history.
        }
      }
    } catch {
      // Use this tab's unpersisted results when storage is disabled.
    }
    return [...results.values()].sort((left, right) => right.finishedAt - left.finishedAt);
  }

  function tracks(event) {
    return event.key === null || event.key.startsWith(prefix);
  }

  return { save, read, tracks };
})();
