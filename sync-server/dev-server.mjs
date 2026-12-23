import { readFileSync } from "node:fs";
import http from "node:http";
import { dirname, join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { fileURLToPath, pathToFileURL } from "node:url";

import { D1SyncDatabase } from "./src/db.ts";
import { CORS_HEADERS, MAX_BODY_BYTES, createRouter } from "./src/index.ts";

const __dirname = dirname(fileURLToPath(import.meta.url));
const SCHEMA_SQL = readFileSync(join(__dirname, "schema.sql"), "utf8");

class PayloadTooLargeError extends Error {
  constructor() {
    super("Payload too large");
  }
}

export function createSqliteD1(dbPath = ":memory:") {
  const sqlite = new DatabaseSync(dbPath);
  sqlite.exec(SCHEMA_SQL);
  if (!sqlite.prepare("SELECT 1 FROM pragma_table_info('progress') WHERE name = 'watch_month_ms'").get()) {
    sqlite.exec(readFileSync(join(__dirname, "migrations/0001_watch_periods.sql"), "utf8"));
  }

  const d1 = {
    prepare(query) {
      const makeStatement = (boundValues) => {
        const capturedValues = [...boundValues];
        const execAllSync = () => {
          const prepared = sqlite.prepare(query);
          const rows = prepared
            .all(...capturedValues)
            .map((row) => ({ ...row }));
          return { results: rows, success: true };
        };
        return {
          bind(...values) {
            return makeStatement(values);
          },
          async first() {
            const prepared = sqlite.prepare(query);
            const row = prepared.get(...capturedValues);
            return row === undefined ? null : { ...row };
          },
          async all() {
            return execAllSync();
          },
          async run() {
            const prepared = sqlite.prepare(query);
            prepared.run(...capturedValues);
            return { results: [], success: true };
          },
          _execInTransaction: execAllSync,
        };
      };
      return makeStatement([]);
    },
    async batch(statements) {
      sqlite.exec("BEGIN IMMEDIATE");
      try {
        const results = [];
        for (const stmt of statements) {
          results.push(stmt._execInTransaction());
        }
        sqlite.exec("COMMIT");
        return results;
      } catch (error) {
        try {
          sqlite.exec("ROLLBACK");
        } catch {}
        throw error;
      }
    },
  };

  return {
    d1,
    close() {
      sqlite.close();
    },
  };
}

async function readNodeRequestBody(req, maxBytes = MAX_BODY_BYTES) {
  const contentLengthHeader = req.headers["content-length"];
  const rawLength = Array.isArray(contentLengthHeader)
    ? contentLengthHeader[0]
    : contentLengthHeader;
  if (rawLength !== undefined) {
    const contentLength = Number(rawLength);
    if (Number.isFinite(contentLength) && contentLength > maxBytes) {
      throw new PayloadTooLargeError();
    }
  }

  const chunks = [];
  let totalBytes = 0;
  for await (const chunk of req) {
    const buffer = typeof chunk === "string" ? Buffer.from(chunk) : chunk;
    totalBytes += buffer.length;
    if (totalBytes > maxBytes) {
      throw new PayloadTooLargeError();
    }
    chunks.push(buffer);
  }
  return Buffer.concat(chunks);
}

export async function startDevServer({
  port = 8787,
  host = "127.0.0.1",
  dbPath = ":memory:",
  clock,
} = {}) {
  const { d1, close: closeDb } = createSqliteD1(dbPath);
  const syncDb = new D1SyncDatabase(d1);
  const router = createRouter(syncDb, clock);

  const server = http.createServer(async (req, res) => {
    try {
      const method = req.method ?? "GET";
      const reqUrl = new URL(req.url ?? "/", `http://${host}:${port}`);
      const headers = new Headers();
      for (const [key, value] of Object.entries(req.headers)) {
        if (typeof value === "string") {
          headers.set(key, value);
        } else if (Array.isArray(value)) {
          headers.set(key, value.join(", "));
        }
      }

      const init = { method, headers };
      if (method !== "GET" && method !== "HEAD" && method !== "OPTIONS") {
        const body = await readNodeRequestBody(req);
        if (body.length > 0) {
          init.body = body;
        }
      }

      const webRequest = new Request(reqUrl.toString(), init);
      const webResponse = await router(webRequest);

      res.statusCode = webResponse.status;
      webResponse.headers.forEach((value, key) => {
        res.setHeader(key, value);
      });
      const responseBuffer = Buffer.from(await webResponse.arrayBuffer());
      res.end(responseBuffer);
    } catch (error) {
      if (error instanceof PayloadTooLargeError) {
        res.statusCode = 413;
        res.setHeader("Content-Type", "application/json");
        res.setHeader("Connection", "close");
        for (const [key, value] of Object.entries(CORS_HEADERS)) {
          res.setHeader(key, value);
        }
        res.end(JSON.stringify({ error: "Payload too large" }));
        return;
      }
      res.statusCode = 500;
      res.setHeader("Content-Type", "application/json");
      res.end(
        JSON.stringify({
          error: error instanceof Error ? error.message : "Internal error",
        }),
      );
    }
  });

  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(port, host, () => {
      server.off("error", reject);
      resolve();
    });
  });

  const address = server.address();
  const actualPort =
    typeof address === "object" && address !== null ? address.port : port;
  const baseUrl = `http://${host}:${actualPort}`;

  return {
    server,
    port: actualPort,
    baseUrl,
    async close() {
      await new Promise((resolve, reject) => {
        server.close((err) => (err ? reject(err) : resolve()));
      });
      closeDb();
    },
  };
}

function parseCliArgs(argv) {
  let port = Number.parseInt(process.env["PORT"] ?? "8787", 10);
  let host = process.env["HOST"] ?? "127.0.0.1";
  let dbPath = process.env["SYNC_DB_PATH"] ?? ":memory:";

  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === "--port" && argv[i + 1]) {
      port = Number.parseInt(argv[++i], 10);
    } else if (arg === "--host" && argv[i + 1]) {
      host = argv[++i];
    } else if (arg === "--db" && argv[i + 1]) {
      dbPath = argv[++i];
    }
  }
  return { port, host, dbPath };
}

if (
  process.argv[1] &&
  import.meta.url === pathToFileURL(process.argv[1]).href
) {
  const args = parseCliArgs(process.argv.slice(2));
  const instance = await startDevServer(args);
  process.stdout.write(
    `lumenfin-sync dev server listening on ${instance.baseUrl} (db: ${args.dbPath})\n`,
  );

  const shutdown = async () => {
    await instance.close();
    process.exit(0);
  };
  process.on("SIGINT", shutdown);
  process.on("SIGTERM", shutdown);
}
