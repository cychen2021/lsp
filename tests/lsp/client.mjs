// A minimal LSP client for tests.
import { fork, spawn } from "node:child_process";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import fs from "node:fs";
import os from "node:os";

export const root = path.join(fileURLToPath(import.meta.url), "../../..");

const TIMEOUT = 20_000;

/** Start the native server, it communicates over stdio. */
function startStdio(onMessage) {
  const exe = process.platform === "win32" ? "rhai.exe" : "rhai";
  const bin = process.env.RHAI_BIN ?? path.join(root, "target/debug", exe);
  const child = spawn(bin, ["lsp", "stdio"], {
    stdio: ["pipe", "pipe", process.env.RHAI_LOG ? "inherit" : "ignore"],
  });

  let buffer = Buffer.alloc(0);
  child.stdout.on("data", chunk => {
    buffer = Buffer.concat([buffer, chunk]);

    for (;;) {
      const end = buffer.indexOf("\r\n\r\n");
      if (end < 0) {
        return;
      }
      const length = Number(
        /Content-Length: (\d+)/i.exec(buffer.subarray(0, end).toString())[1]
      );
      if (buffer.length < end + 4 + length) {
        return;
      }
      const body = buffer.subarray(end + 4, end + 4 + length).toString();
      buffer = buffer.subarray(end + 4 + length);
      onMessage(JSON.parse(body));
    }
  });

  const exited = new Promise((resolve, reject) => {
    child.on("error", reject);
    child.on("exit", resolve);
  });
  exited.catch(() => {});

  return {
    exited,
    send(message) {
      const body = JSON.stringify(message);
      child.stdin.write(
        `Content-Length: ${Buffer.byteLength(body)}\r\n\r\n${body}`
      );
    },
    stop: () => child.kill(),
  };
}

/** Start the server of the VS Code extension, it uses IPC. */
function startWasm(onMessage) {
  const server = path.join(root, "editors/vscode/dist/server.js");
  const child = fork(server, {
    stdio: ["ignore", "ignore", process.env.RHAI_LOG ? "inherit" : "ignore", "ipc"],
  });
  child.on("message", onMessage);

  const exited = new Promise((resolve, reject) => {
    child.on("error", reject);
    child.on("exit", resolve);
  });
  exited.catch(() => {});

  return {
    exited,
    send: message => child.connected && child.send(message),
    stop: () => child.kill(),
  };
}

const startDefault =
  process.env.RHAI_SERVER === "wasm" ? startWasm : startStdio;

export class Client {
  #id = 0;
  #requests = new Map();
  #listeners = new Set();
  #server;
  #config;
  /** The latest diagnostics of each document. */
  diagnostics = new Map();
  /** Methods of requests from the server. */
  serverRequests = [];
  capabilities;

  /**
   * Start a session, optionally in a folder with the given files.
   *
   * @param {Record<string, string>} files
   */
  static async start(files, options = {}) {
    const client = new Client();
    client.#config = options.config ?? null;
    client.#server = await (options.start ?? startDefault)(m =>
      client.#receive(m)
    );

    let rootUri = options.rootUri;

    if (files && !rootUri) {
      client.dir = fs.mkdtempSync(path.join(os.tmpdir(), "rhai lsp-"));
      const folder = path.join(client.dir, options.folder ?? "");
      for (const [name, content] of Object.entries(files)) {
        const file = path.join(folder, name);
        fs.mkdirSync(path.dirname(file), { recursive: true });
        fs.writeFileSync(file, content);
      }
      rootUri = pathToFileURL(folder).href;
    }

    client.rootUri = rootUri;

    const { capabilities } = await client.request("initialize", {
      processId: null,
      rootUri: rootUri ?? null,
      capabilities: options.capabilities ?? {},
      initializationOptions: options.initializationOptions,
      workspaceFolders: rootUri ? [{ uri: rootUri, name: "test" }] : null,
    });
    client.capabilities = capabilities;
    client.notify("initialized", {});
    return client;
  }

  #receive(message) {
    if (message.method === "workspace/configuration") {
      const result = message.params.items.map(() => this.#config);
      this.#server.send({ jsonrpc: "2.0", id: message.id, result });
    } else if (message.method === "textDocument/publishDiagnostics") {
      this.diagnostics.set(message.params.uri, message.params.diagnostics);
    } else if (message.method && message.id !== undefined) {
      this.serverRequests.push(message.method);
      this.#server.send({ jsonrpc: "2.0", id: message.id, result: null });
    } else if (message.method === undefined) {
      const request = this.#requests.get(message.id);
      this.#requests.delete(message.id);
      if (message.error) {
        request?.reject(new Error(JSON.stringify(message.error)));
      } else {
        request?.resolve(message.result);
      }
    }

    for (const listener of this.#listeners) {
      listener(message);
    }
  }

  request(method, params) {
    const id = ++this.#id;
    return new Promise((resolve, reject) => {
      const timeout = setTimeout(
        () => reject(new Error(`${method} timed out`)),
        TIMEOUT
      );
      const done = f => value => {
        clearTimeout(timeout);
        f(value);
      };
      this.#requests.set(id, { resolve: done(resolve), reject: done(reject) });
      this.#server.exited?.then(code =>
        done(reject)(new Error(`the server exited with ${code}`))
      );
      this.#server.send({ jsonrpc: "2.0", id, method, params });
    });
  }

  notify(method, params) {
    this.#server.send({ jsonrpc: "2.0", method, params });
  }

  uri(name) {
    if (/^[a-z]+:/.test(name)) {
      return name;
    }
    return this.rootUri ? `${this.rootUri}/${name}` : `file:///${name}`;
  }

  /**
   * Open a document, the positions of `$1`, `$2`, etc. are returned.
   */
  open(name, source) {
    const uri = this.uri(name);
    const { text, positions } = extractPositions(source);
    this.notify("textDocument/didOpen", {
      textDocument: { uri, languageId: "rhai", version: 1, text },
    });
    return { uri, positions, text };
  }

  change(name, source) {
    const uri = this.uri(name);
    const { text, positions } = extractPositions(source);
    this.notify("textDocument/didChange", {
      textDocument: { uri, version: 2 },
      contentChanges: [{ text }],
    });
    return { uri, positions, text };
  }

  /** Send a request for a position in a document. */
  at(method, { uri, positions }, index = 1, params = {}) {
    return this.request(`textDocument/${method}`, {
      textDocument: { uri },
      position: positions[index],
      ...params,
    });
  }

  async hover(document, index) {
    return (await this.at("hover", document, index))?.contents.value;
  }

  /** Wait until the last diagnostics of the document match. */
  async waitForDiagnostics(uri, matches) {
    const start = Date.now();
    while (!(this.diagnostics.has(uri) && matches(this.diagnostics.get(uri)))) {
      if (Date.now() - start > TIMEOUT) {
        throw new Error(
          `unexpected diagnostics: ${JSON.stringify(this.diagnostics.get(uri))}`
        );
      }
      await new Promise(resolve => setTimeout(resolve, 10));
    }
    return this.diagnostics.get(uri);
  }

  stop() {
    this.#server.stop();
    if (this.dir) {
      fs.rmSync(this.dir, { recursive: true, force: true, maxRetries: 5 });
    }
  }
}

function extractPositions(source) {
  const positions = {};
  let text = "";

  for (const part of source.split(/(\$\d)/)) {
    if (/^\$\d$/.test(part)) {
      const lines = text.split("\n");
      positions[part[1]] = {
        line: lines.length - 1,
        character: lines.at(-1).length,
      };
    } else {
      text += part;
    }
  }

  return { text, positions };
}
