"use strict";

const element = (id) => document.getElementById(id);
const moneyFormat = new Intl.NumberFormat("ru-RU", {
  minimumFractionDigits: 2,
  maximumFractionDigits: 2,
});
function money(amount, signed = false) {
  const sign = amount < 0 ? "−" : signed && amount > 0 ? "+" : "";
  return `${sign}${moneyFormat.format(Math.abs(amount) / 100)} ₽`;
}

function set(id, text, direction = 0) {
  const node = element(id);
  node.textContent = text;
  node.classList.toggle("positive", direction > 0);
  node.classList.toggle("negative", direction < 0);
}

function setError(message = "") {
  const node = element("error");
  node.textContent = message;
  node.hidden = !message;
}

async function api(url, data) {
  const response = await fetch(url, data === undefined ? undefined : {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(data),
  });
  const result = await response.json();
  if (!response.ok) {
    const error = new Error(result.message || "Не удалось выполнить команду.");
    error.code = result.code;
    throw error;
  }
  return result;
}

function readSavedRound(sessionKey) {
  try {
    const saved = JSON.parse(sessionStorage.getItem(sessionKey));
    if (Number.isInteger(saved) && saved > 0) return { id: saved, recordKey: null };
    if (Number.isInteger(saved?.id) && saved.id > 0 && typeof saved.recordKey === "string") {
      return saved;
    }
    return null;
  } catch {
    return null;
  }
}

function saveRound(sessionKey, round) {
  try {
    sessionStorage.setItem(sessionKey, JSON.stringify({ id: round.id, recordKey: round.recordKey }));
  } catch {
    // The round is still playable when browser storage is disabled.
  }
}
