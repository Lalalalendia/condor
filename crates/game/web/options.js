"use strict";

const element = (id) => document.getElementById(id);
const buttons = [...document.querySelectorAll("[data-option-action]")];
const formatter = new Intl.NumberFormat("ru-RU", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const money = (value) => formatter.format(value / 100) + " ₽";
const signed = (value) => (value > 0 ? "+" : "") + value;
const label = (quote) => `${quote.kind} ${quote.strike}`;
let state = null;
let pending = false;

function set(id, text) {
  element(id).textContent = text;
}

function table(id, rows, columns) {
  const body = element(id);
  body.replaceChildren();
  if (!rows.length) {
    const cell = body.insertRow().insertCell();
    cell.colSpan = columns;
    cell.className = "empty";
    cell.textContent = "Нет записей.";
    return;
  }
  for (const values of rows) {
    const row = body.insertRow();
    for (const value of values) row.insertCell().textContent = value;
  }
}

function render() {
  const previous = element("option-series").value || "2";
  set("option-turn", `Шаг ${state.turn} из ${state.turns}`);
  set("option-underlying", state.underlying);
  set("option-days", state.daysLeft);
  set("option-vol", state.volatilityPercent + "%");
  set("option-rate", state.ratePercent + "%");
  const fields = {
    equity: state.equity, pnl: state.pnl, "free-cash": state.freeCash,
    drawdown: state.maxDrawdown, cash: state.cash, value: state.marketValue,
    margin: state.collateral, "free-equity": state.freeEquity, fees: state.fees,
    "short-margin": state.shortMarginPerContract, fee: state.feePerContract,
  };
  for (const [field, value] of Object.entries(fields)) {
    const node = element("option-" + field);
    node.textContent = money(value);
    node.classList.toggle("negative", value < 0);
    node.classList.toggle("positive", field === "pnl" && value > 0);
  }
  const selection = element("option-series");
  selection.replaceChildren();
  for (const quote of state.board) {
    const option = document.createElement("option");
    option.value = quote.id;
    option.textContent = label(quote);
    selection.append(option);
  }
  selection.value = previous;
  table("option-board", state.board.map((quote) => [
    quote.kind, quote.strike, quote.bid ?? "—", quote.ask ?? "—",
    quote.mark, quote.intrinsic, signed(quote.timeValue), signed(quote.position),
  ]), 8);
  const name = (id) => label(state.board.find((quote) => quote.id === id));
  table("option-trades", state.trades.map((trade) => [
    trade.step, name(trade.series), signed(trade.quantity),
    trade.price, money(trade.premiumCash), money(trade.fee),
  ]), 6);
  table("option-samples", state.samples.map((sample, step) => [
    step, sample.price, money(sample.equity),
  ]), 3);
  element("option-finished").hidden = !state.finished;
  table("option-settlements", state.settlements.map((settlement) => [
    name(settlement.series), signed(settlement.quantity),
    settlement.payoff, money(settlement.cashDelta),
  ]), 4);
  try { sessionStorage.setItem("condor-option-round", String(state.id)); } catch {}
}

function controls() {
  const ended = pending || !state || state.finished;
  element("option-new").disabled = pending;
  element("option-series").disabled = ended;
  element("option-quantity").disabled = ended;
  const quote = state?.board.find((row) => row.id === Number(element("option-series").value));
  const quantity = Number(element("option-quantity").value);
  const exposure = state?.board.reduce((sum, row) => sum + Math.abs(row.position), 0) ?? 0;
  const canChange = (change) => quote && exposure - Math.abs(quote.position)
    + Math.abs(quote.position + change) <= state.positionLimit;
  for (const button of buttons) {
    let disabled = ended;
    if (!disabled && button.dataset.optionAction !== "wait") {
      if (!quote) disabled = true;
      else if (button.dataset.optionAction === "buy") disabled = !canChange(quantity);
      else if (button.dataset.optionAction === "sell") disabled = quote.bid === null || !canChange(-quantity);
      else disabled = quote.position === 0 || (quote.position > 0 && quote.bid === null);
    }
    button.disabled = disabled;
  }
}

async function request(path, body) {
  const response = await fetch(path, body === undefined ? {} : {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  const result = await response.json();
  if (!response.ok) {
    const error = new Error(result.message || "Не удалось выполнить команду.");
    error.status = response.status;
    throw error;
  }
  return result;
}

async function run(action) {
  if (pending) return;
  pending = true;
  element("option-error").hidden = true;
  controls();
  try {
    state = await action();
    render();
  } catch (error) {
    set("option-error", error.message);
    element("option-error").hidden = false;
  } finally {
    pending = false;
    controls();
  }
}

const start = () => request("/api/options/round", {});
element("option-new").addEventListener("click", () => run(start));
element("option-series").addEventListener("change", controls);
element("option-quantity").addEventListener("change", controls);
for (const button of buttons) {
  button.addEventListener("click", () => {
    const action = button.dataset.optionAction;
    const command = { turn: state.turn, action };
    if (action !== "wait") command.series = Number(element("option-series").value);
    if (action === "buy" || action === "sell") command.quantity = Number(element("option-quantity").value);
    run(() => request(`/api/options/round/${state.id}/turn`, command));
  });
}

run(async () => {
  let id;
  try { id = sessionStorage.getItem("condor-option-round"); } catch {}
  if (id && /^[0-9]+$/.test(id)) {
    try {
      return await request(`/api/options/round/${id}`);
    } catch (error) {
      if (error.status !== 404) throw error;
    }
  }
  return start();
});
