"use strict";

const optionSession = "condor-option-round";
const baseUrl = "/api/options/round";
const actions = [...document.querySelectorAll("[data-option-action]")];
const greekFormat = new Intl.NumberFormat("ru-RU", { maximumFractionDigits: 3 });
const contractName = { call: "Call", put: "Put", straddle: "Стрэддл" };
let optionState = null;
let pending = false;

function controls() {
  const active = !pending && !!optionState && !optionState.finished;
  element("new-option-round").disabled = pending;
  for (const button of actions) {
    const action = button.dataset.optionAction;
    let enabled = active;
    if (active && (action === "buyCall" || action === "buyPut")) {
      const quote = action === "buyCall" ? optionState.market.call : optionState.market.put;
      enabled = !optionState.position && optionState.cash >= quote.ask + optionState.feePerTrade;
    }
    if (active && action === "buyStraddle") {
      enabled = !optionState.position && !!optionState.straddle
        && optionState.cash >= optionState.straddle.cost;
    }
    if (active && action === "close") enabled = !!optionState.position;
    button.disabled = !enabled;
  }
}

async function perform(task) {
  if (pending) return;
  setError();
  pending = true;
  controls();
  try {
    await task();
  } catch (error) {
    setError(error instanceof Error ? error.message : "Не удалось выполнить ход.");
  } finally {
    pending = false;
    controls();
  }
}

function show(round) {
  optionState = round;
  saveRound(optionSession, round);
  if (round.finished) {
    roundHistory.save({
      recordKey: round.recordKey,
      market: "Опционы · Волатильность и премия",
      pnl: round.pnl,
      drawdown: round.maxDrawdown,
    });
  }
  set("future", money(round.market.future * 100));
  set("volatility", round.market.days ? `${round.market.volatilityPercent}%` : "—");
  set("expiry", round.market.days ? `${round.market.days} дн.` : "Сегодня");
  set("turn-label", `Шаг ${round.turn} из ${round.turns}`);
  const timeline = element("timeline");
  timeline.max = round.turns;
  timeline.value = round.turn;
  set("position", round.position ? contractName[round.position] : "Без позиции");
  set("cash", money(round.cash));
  set("fee", money(round.feePerTrade));
  set("equity", money(round.equity));
  set("pnl", money(round.pnl, true), round.pnl);
  set("drawdown", money(round.maxDrawdown));
  set("fees", money(round.fees));
  renderQuotes(round);
  renderStraddle(round);
  renderHistory(round);
  renderTrades(round);
  renderOutcome(round);
  controls();
}

function renderStraddle(round) {
  const terms = round.straddle;
  element("straddle-terms").hidden = !terms;
  if (!terms) return;
  set("straddle-cost-label", round.position === "straddle"
    ? "Уплачено за стрэддл с комиссиями"
    : "Вход в стрэддл с комиссиями");
  set("straddle-cost", money(terms.cost));
  set("straddle-break-evens", `${money(terms.lower)} / ${money(terms.upper)}`);
}

function renderQuotes(round) {
  const cards = element("option-quotes");
  cards.replaceChildren();
  for (const kind of ["call", "put"]) {
    const quote = round.market[kind];
    const card = document.createElement("section");
    const header = document.createElement("h3");
    const premium = document.createElement("strong");
    const rows = document.createElement("dl");
    card.className = "option-quote";
    header.textContent = `${contractName[kind]} · ${round.strike} ₽`;
    premium.textContent = money(quote.mark);
    premium.className = "option-premium";
    premium.id = `${kind}-premium`;
    const greeks = quote.greeks;
    const values = [
      ["Bid", money(quote.bid)], ["Ask", money(quote.ask)],
      ["Внутренняя", money(quote.intrinsic)], ["Временная", money(quote.timeValue, true)],
      ["Дельта", greeks ? greekFormat.format(greeks.delta) : "—"],
      ["Вега · 1 п.п.", greeks ? money(greeks.vegaPerPoint * 100, true) : "—"],
      ["Тета · день", greeks ? money(greeks.thetaPerDay * 100, true) : "—"],
    ];
    for (const [label, value] of values) {
      const line = document.createElement("div");
      const term = document.createElement("dt");
      const detail = document.createElement("dd");
      term.textContent = label;
      detail.textContent = value;
      line.append(term, detail);
      rows.append(line);
    }
    card.append(header, premium, rows);
    cards.append(card);
  }
}

function appendRow(table, values) {
  const row = table.insertRow();
  for (const value of values) row.insertCell().textContent = value;
}

function renderHistory(round) {
  const tape = element("option-history");
  tape.replaceChildren();
  round.history.forEach((frame, step) => {
    appendRow(tape, [
      step, money(frame.future * 100), frame.days ? `${frame.volatilityPercent}%` : "—",
      frame.days, money(frame.call.mark), money(frame.put.mark),
    ]);
  });
}

function renderTrades(round) {
  const rows = element("option-trades");
  rows.replaceChildren();
  if (!round.trades.length) {
    const cell = rows.insertRow().insertCell();
    cell.className = "empty";
    cell.colSpan = 5;
    cell.textContent = "Пока нет операций.";
    return;
  }
  const actionName = { bought: "Покупка", sold: "Продажа", expired: "Экспирация" };
  for (const trade of round.trades) {
    appendRow(rows, [
      trade.step, contractName[trade.contract], actionName[trade.kind],
      money(trade.kind === "bought" ? -trade.price : trade.price, true), money(trade.fee),
    ]);
  }
}

function renderOutcome(round) {
  const outcome = element("option-outcome");
  outcome.hidden = !round.finished;
  outcome.classList.toggle("won", round.pnl >= 0);
  if (!round.finished) return;

  const expired = round.trades.filter((trade) => trade.kind === "expired");
  let result = "К экспирации открытых позиций нет.";
  if (expired.length === 2) {
    const payout = expired.reduce((sum, trade) => sum + trade.price, 0);
    result = `Выплата по стрэддлу ${money(payout)}.`;
  } else if (expired.length === 1) {
    const [trade] = expired;
    result = trade.price > 0
      ? `По ${contractName[trade.contract]} начислено ${money(trade.price)}.`
      : `${contractName[trade.contract]} истёк без выплаты.`;
  }
  set("outcome-detail", `${result} Итог ${money(round.pnl, true)}.`);
}

async function start() {
  show(await api(baseUrl, {}));
}

async function play(action) {
  const path = `${baseUrl}/${optionState.id}`;
  try {
    show(await api(`${path}/turn`, { turn: optionState.turn, action }));
  } catch (error) {
    if (error.code === "staleTurn") show(await api(path));
    throw error;
  }
}

element("new-option-round").addEventListener("click", () => perform(start));
for (const button of actions) {
  button.addEventListener("click", () => perform(() => play(button.dataset.optionAction)));
}
perform(async () => {
  const saved = readSavedRound(optionSession);
  if (saved) {
    try {
      const restored = await api(`${baseUrl}/${saved.id}`);
      if (saved.recordKey === restored.recordKey) {
        show(restored);
        return;
      }
    } catch (error) {
      if (error.code !== "round") throw error;
    }
  }
  await start();
});
