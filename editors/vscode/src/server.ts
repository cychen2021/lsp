import process from "node:process";
import { RpcMessage, RhaiLsp } from "@rhaiscript/lsp";
import { createEnvironment } from "./environment";

const server = RhaiLsp.initialize(createEnvironment(), {
  onMessage: message => {
    process.send!(message);
  },
});

process.on("message", async (message: RpcMessage) => {
  if (message.method === "exit") {
    process.exit(0);
  }

  // The messages are still in order, even if it is not initialized yet.
  (await server).send(message);
});

// The editor is gone.
process.on("disconnect", () => process.exit(0));

// These are panics from Rust, the client restarts the server.
process.on("unhandledRejection", error => {
  throw error;
});
