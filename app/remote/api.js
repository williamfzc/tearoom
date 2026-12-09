// Calls the same-origin phone API and keeps a write key across uncertain retries.
const retryKeys = new Map();
const pending = new Set();
let keyCounter = 0;

export async function request(path, options) {
  const config = Object.assign({
    credentials: "same-origin",
    headers: { "Content-Type": "application/json" },
  }, options || {});
  const response = await fetch(path, config);
  const body = await response.json().catch(() => ({}));
  if (!response.ok) {
    const error = new Error(body.error || `Request failed (${response.status})`);
    error.status = response.status;
    throw error;
  }
  return body;
}

function canonical(value) {
  return JSON.stringify(value, Object.keys(value).sort());
}

function randomPart() {
  try {
    return crypto.randomUUID().replaceAll("-", "").slice(0, 12);
  } catch (_) {
    return Math.random().toString(36).slice(2, 14);
  }
}

export function operationKey(kind, payload) {
  const signature = `${kind}:${canonical(payload)}`;
  let record = retryKeys.get(signature);
  if (!record) {
    keyCounter += 1;
    record = { key: `phone-${Date.now()}-${keyCounter}-${randomPart()}` };
    retryKeys.set(signature, record);
  }
  return { signature, key: record.key };
}

export function beginOperation(signature) {
  if (pending.has(signature)) return false;
  pending.add(signature);
  return true;
}

export function endOperation(signature, success) {
  pending.delete(signature);
  if (success) retryKeys.delete(signature);
}
