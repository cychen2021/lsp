import * as vscode from "vscode";
import {
  type Executable,
  LanguageClient,
  type LanguageClientOptions,
  type NodeModule,
  type ServerOptions,
  TransportKind,
} from "vscode-languageclient/node";
import which from "which";
import { getOutput } from "./util";

export function createClient(context: vscode.ExtensionContext): LanguageClient {
  const config = vscode.workspace.getConfiguration("rhai");
  const run: ServerOptions = config.get("executable.bundled", true)
    ? bundledServer(context, config)
    : nativeServer(config);

  return new LanguageClient(
    "rhai",
    "Rhai Language Server",
    run,
    clientOptions()
  );
}

/** The WebAssembly server that is part of the extension. */
function bundledServer(
  context: vscode.ExtensionContext,
  config: vscode.WorkspaceConfiguration
): NodeModule {
  return {
    module: context.asAbsolutePath("dist/server.js"),
    transport: TransportKind.ipc,
    options: { env: environment(config) },
  };
}

function nativeServer(config: vscode.WorkspaceConfiguration): Executable {
  const command =
    config.get<string | null>("executable.path") ||
    which.sync("rhai", { nothrow: true });

  if (!command) {
    throw new Error(
      "the `rhai` executable was not found, install it or set `rhai.executable.path`"
    );
  }

  const args = config.get<string[] | null>("executable.extraArgs") ?? [];

  return {
    command,
    args: ["lsp", "stdio", ...args],
    options: { env: environment(config) },
  };
}

/** The client adds the variables of the editor to these. */
function environment(
  config: vscode.WorkspaceConfiguration
): Record<string, string> | undefined {
  return (
    config.get<Record<string, string> | null>("executable.environment") ??
    undefined
  );
}

function clientOptions(): LanguageClientOptions {
  return {
    documentSelector: [
      { scheme: "file", language: "rhai" },
      { scheme: "untitled", language: "rhai" },
    ],
    outputChannel: getOutput(),
    // The content is provided by `registerStandardLibrary`.
    initializationOptions: { standardDefinitions: true },
    middleware: {
      async provideCompletionItem(document, position, context, token, next) {
        const result = await next(document, position, context, token);
        const items = Array.isArray(result) ? result : result?.items ?? [];

        // It does not open on its own if the parentheses are inserted.
        for (const item of items) {
          if (
            item.insertText instanceof vscode.SnippetString &&
            item.insertText.value.endsWith("($0)")
          ) {
            item.command = {
              title: "Trigger Parameter Hints",
              command: "editor.action.triggerParameterHints",
            };
          }
        }

        return result;
      },
    },
    synchronize: {
      configurationSection: "rhai",
      fileEvents: vscode.workspace.createFileSystemWatcher("**/*.rhai"),
    },
  };
}
