const PBKDF2_SCHEME = "pbkdf2_sha256";
const PBKDF2_ITERATIONS = 100_000;
const SALT_BYTE_LENGTH = 16;
const DERIVED_KEY_BYTE_LENGTH = 32;
const SESSION_TOKEN_BYTE_LENGTH = 32;
const PUBLIC_SESSION_ID_PREFIX = "lumenfin-session-id:";
const PUBLIC_SESSION_ID_HEX_LENGTH = 24;

export const SESSION_TTL_MS = 90 * 24 * 60 * 60 * 1000;

const textEncoder = new TextEncoder();

function bytesToHex(bytes: Uint8Array): string {
  let hex = "";
  for (let i = 0; i < bytes.length; i++) {
    const byte = bytes[i];
    if (byte === undefined) {
      continue;
    }
    hex += byte.toString(16).padStart(2, "0");
  }
  return hex;
}

function hexToBytes(hex: string): Uint8Array | null {
  if (hex.length === 0 || hex.length % 2 !== 0 || !/^[0-9a-f]+$/i.test(hex)) {
    return null;
  }
  const bytes = new Uint8Array(hex.length / 2);
  for (let i = 0; i < bytes.length; i++) {
    bytes[i] = Number.parseInt(hex.slice(i * 2, i * 2 + 2), 16);
  }
  return bytes;
}

function constantTimeEqual(a: Uint8Array, b: Uint8Array): boolean {
  if (a.length !== b.length) {
    return false;
  }
  let diff = 0;
  for (let i = 0; i < a.length; i++) {
    const left = a[i] ?? 0;
    const right = b[i] ?? 0;
    diff |= left ^ right;
  }
  return diff === 0;
}

async function derivePbkdf2(
  password: string,
  salt: Uint8Array,
  iterations: number,
  byteLength: number,
): Promise<Uint8Array> {
  const keyMaterial = await crypto.subtle.importKey(
    "raw",
    textEncoder.encode(password),
    "PBKDF2",
    false,
    ["deriveBits"],
  );
  const saltBuffer = new Uint8Array(salt);
  const bits = await crypto.subtle.deriveBits(
    {
      name: "PBKDF2",
      hash: "SHA-256",
      salt: saltBuffer,
      iterations,
    },
    keyMaterial,
    byteLength * 8,
  );
  return new Uint8Array(bits);
}

export async function hashPassword(password: string): Promise<string> {
  const salt = new Uint8Array(SALT_BYTE_LENGTH);
  crypto.getRandomValues(salt);
  const derived = await derivePbkdf2(
    password,
    salt,
    PBKDF2_ITERATIONS,
    DERIVED_KEY_BYTE_LENGTH,
  );
  return `${PBKDF2_SCHEME}$${PBKDF2_ITERATIONS}$${bytesToHex(salt)}$${bytesToHex(derived)}`;
}

export async function verifyPassword(
  password: string,
  storedHash: string,
): Promise<boolean> {
  const parts = storedHash.split("$");
  if (parts.length !== 4) {
    return false;
  }
  const [scheme, rawIterations, saltHex, expectedHex] = parts;
  if (
    scheme !== PBKDF2_SCHEME ||
    rawIterations === undefined ||
    saltHex === undefined ||
    expectedHex === undefined
  ) {
    return false;
  }
  if (!/^\d+$/.test(rawIterations)) {
    return false;
  }
  const iterations = Number.parseInt(rawIterations, 10);
  if (iterations < 1 || iterations > PBKDF2_ITERATIONS) {
    return false;
  }
  const salt = hexToBytes(saltHex);
  const expected = hexToBytes(expectedHex);
  if (salt === null || expected === null || expected.length === 0) {
    return false;
  }
  const actual = await derivePbkdf2(password, salt, iterations, expected.length);
  return constantTimeEqual(actual, expected);
}

export function generateAccountId(): string {
  return crypto.randomUUID();
}

export function generateSessionToken(): string {
  const bytes = new Uint8Array(SESSION_TOKEN_BYTE_LENGTH);
  crypto.getRandomValues(bytes);
  return bytesToHex(bytes);
}

export async function hashSessionToken(token: string): Promise<string> {
  const digest = await crypto.subtle.digest(
    "SHA-256",
    textEncoder.encode(token),
  );
  return bytesToHex(new Uint8Array(digest));
}

export async function publicSessionId(tokenHash: string): Promise<string> {
  const digest = await crypto.subtle.digest(
    "SHA-256",
    textEncoder.encode(`${PUBLIC_SESSION_ID_PREFIX}${tokenHash}`),
  );
  return bytesToHex(new Uint8Array(digest)).slice(
    0,
    PUBLIC_SESSION_ID_HEX_LENGTH,
  );
}
