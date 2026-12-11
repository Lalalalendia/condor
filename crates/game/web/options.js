"use strict";

const optionSession = "condor-option-round";
const baseUrl = "/api/options/round";
const actions = [...document.querySelectorAll("[data-option-action]")];
const scenarioPicker = element("option-scenario");
const scenarioDescription = {
  volatility: "Открой позицию или пропусти ход и посмотри, как меняется премия до экспирации.",
  flat: "Цена фьючерса остаётся у страйка. Проследи, как волатильность и приближение экспирации меняют премии Call и Put.",
};
const greekFormat = new Intl.NumberFormat("ru-RU", { maximumFractionDigits: 3 });
const contractName = { call: "Call", put: "Put", straddle: "Стрэддл" };
let optionState = null;
let pending = false;

function controls() {
  const active = !pending && !!optionState && !optionState.finished;
  element("new-option-round").disabled = pending;
  scenarioPicker.disabled = pending;
  for (const button of actions) {
    const action = button.dataset.optionAction;
    let enabled = active;
    if (active && (action === "buyCall" || action === "buyPut")) {
      const quote = action === "buyCall" ? optionState.market.call : optionState.market.put;
      enabled = !optionState.position && optionState.cash >= quote.ask + optionState.feePerTrade;
    }
    if (active && (action === "sellCall" || action === "sellPut")) {
      const quote = action === "sellCall" ? optionState.market.call : optionState.market.put;
      const cash = optionState.cash + quote.bid - optionState.feePerTrade;
      enabled = !optionState.position && quote.bid > 0
        && cash >= optionState.shortMargin && cash - quote.mark >= optionState.shortMargin;
    }
    if (active && action === "buyStraddle") {
      enabled = !optionState.position && !!optionState.straddle
        && optionState.freeCash >= optionState.straddle.cost;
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
  scenarioPicker.value = round.scenario;
  const scenarioTitle = scenarioPicker.selectedOptions[0].textContent;
  set("mission-title", scenarioTitle);
  set("mission-description", scenarioDescription[round.scenario]);
  if (round.finished) {
    roundHistory.save({
      recordKey: round.recordKey,
      market: `Опционы · ${scenarioTitle}`,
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
  const positionName = round.position ? contractName[round.position] : "Без позиции";
  set("position", round.quantity < 0 ? "Шорт · " + positionName : positionName);
  set("cash", money(round.cash));
  set("fee", money(round.feePerTrade));
  set("option-value", money(round.marketValue, true), round.marketValue);
  set("option-collateral", money(round.collateral));
  set("option-free-cash", money(round.freeCash), round.freeCash < 0 ? -1 : 0);
  set("option-free-equity", money(round.freeEquity), round.freeEquity < 0 ? -1 : 0);
  set("option-short-margin", money(round.shortMargin));
  set("equity", money(round.equity));
  set("pnl", money(round.pnl, true), round.pnl);
  set("drawdown", money(round.maxDrawdown));
  set("fees", money(round.fees));
  renderQuotes(round);
  renderStraddle(round);
  renderHistory(round);
  renderAttribution(round);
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
      ["Гамма", greeks ? greekFormat.format(greeks.gamma) : "—"],
      ["Вега · 1 п.п.", greeks ? money(greeks.vegaPerPoint * 100, true) : "—"],
      ["Тета · день", greeks ? money(greeks.thetaPerDay * 100, true) : "—"],
      ["Ро · 1 п.п.", greeks ? money(greeks.rhoPerPoint * 100, true) : "—"],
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

function renderAttribution(round) {
  element("option-attribution").hidden = !round.attribution;
  const rows = element("option-attribution-rows");
  rows.replaceChildren();
  if (!round.attribution) return;
  for (const kind of ["call", "put"]) {
    const factors = round.attribution[kind];
    const row = rows.insertRow();
    const label = document.createElement("th");
    label.scope = "row";
    label.textContent = contractName[kind];
    row.append(label);
    for (const factor of ["price", "time", "volatility", "total"]) {
      const value = factors[factor];
      const cell = row.insertCell();
      cell.textContent = money(value, true);
      cell.classList.toggle("positive", value > 0);
      cell.classList.toggle("negative", value < 0);
    }
  }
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
  const actionName = {
    bought: "Покупка", sold: "Закрытие лонга", written: "Продажа (шорт)",
    covered: "Выкуп шорта", expired: "Экспирация", expiredShort: "Экспирация шорта",
  };
  for (const trade of round.trades) {
    const debit = ["bought", "covered", "expiredShort"].includes(trade.kind);
    appendRow(rows, [
      trade.step, contractName[trade.contract], actionName[trade.kind],
      money(debit ? -trade.price : trade.price, true), money(trade.fee),
    ]);
  }
}

function renderOutcome(round) {
  const outcome = element("option-outcome");
  outcome.hidden = !round.finished;
  outcome.classList.toggle("won", round.pnl >= 0);
  if (!round.finished) return;

  const trade = round.trades.at(-1);
  const expiredLong = round.trades.filter((trade) => trade.kind === "expired");
  let result = "К экспирации открытых позиций нет.";
  if (expiredLong.length === 2) {
    const payout = expiredLong.reduce((sum, trade) => sum + trade.price, 0);
    result = `Выплата по стрэддлу ${money(payout)}.`;
  } else if (trade?.kind === "expired") {
    result = trade.price > 0
      ? `По ${contractName[trade.contract]} начислено ${money(trade.price)}.`
      : `${contractName[trade.contract]} истёк без выплаты.`;
  } else if (trade?.kind === "expiredShort") {
    result = trade.price > 0
      ? `По короткому ${contractName[trade.contract]} списано ${money(trade.price)}.`
      : `Короткий ${contractName[trade.contract]} истёк без выплаты.`;
  }
  set("outcome-detail", `${result} Итог ${money(round.pnl, true)}.`);
}

async function start() {
  show(await api(baseUrl, { scenario: scenarioPicker.value }));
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

element("start-option-round").addEventListener("submit", (event) => {
  event.preventDefault();
  perform(start);
});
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
