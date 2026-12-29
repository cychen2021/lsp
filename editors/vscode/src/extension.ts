import * as vscode from "vscode";
import { State, type LanguageClient } from "vscode-languageclient/node";
import { SyntaxTreeProvider } from "./syntax-tree";
import { createClient } from "./client";
import { getOutput } from "./util";
import { registerCommands } from "./commands";
import { registerStandardLibrary } from "./standard-library";

let client: LanguageClient | undefined;
let deactivated = false;

// Starts and stops must not overlap, a client can't be stopped while it starts.
let queue = Promise.resolve();

export async function activate(context: vscode.ExtensionContext) {
  context.subscriptions.push(getOutput());

  const syntaxTree = new SyntaxTreeProvider(context, () => client);

  registerCommands(context, () => client);
  const reloadStandardLibrary = registerStandardLibrary(
    context,
    () => client
  );

  deactivated = false;

  const restart = async () => {
    if (deactivated) {
      return;
    }

    try {
      await stop();
      client = createClient(context);
      client.onDidChangeState(({ newState }) => {
        const active = newState === State.Running;
        vscode.commands.executeCommand(
          "setContext",
          "rhai.extensionActive",
          active
        );
        syntaxTree.update();
        if (active) {
          reloadStandardLibrary();
        }
      });
      await client.start();
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      getOutput().appendLine(message);
      vscode.window.showErrorMessage(
        `Failed to start the Rhai language server: ${message}`
      );
    }
  };

  const queueRestart = () => (queue = queue.then(restart));

  context.subscriptions.push(
    vscode.commands.registerCommand("rhai.restartServer", queueRestart),
    vscode.workspace.onDidChangeConfiguration(event => {
      if (event.affectsConfiguration("rhai.executable")) {
        return queueRestart();
      }
    })
  );

  await queueRestart();
}

export function deactivate(): Promise<void> {
  deactivated = true;
  return (queue = queue.then(stop));
}

async function stop() {
  const old = client;
  client = undefined;

  // It throws if it did not start successfully.
  await old?.dispose().catch(() => {});
}
