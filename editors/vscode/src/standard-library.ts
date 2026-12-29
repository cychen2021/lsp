import * as vscode from "vscode";
import type { LanguageClient } from "vscode-languageclient/node";
import type { Lsp } from "@rhaiscript/core";

/** The definitions of the standard library are a part of the server. */
export const STANDARD_SCHEME = "rhai-standard";

export function registerStandardLibrary(
  context: vscode.ExtensionContext,
  getClient: () => LanguageClient | undefined
) {
  const changed = new vscode.EventEmitter<vscode.Uri>();

  context.subscriptions.push(
    changed,
    vscode.workspace.registerTextDocumentContentProvider(STANDARD_SCHEME, {
      onDidChange: changed.event,
      async provideTextDocumentContent(uri) {
        const params: Lsp.Client.RequestParams<"rhai/standardDefinitions"> = {
          uri: uri.toString(),
        };

        const res = await getClient()?.sendRequest<
          Lsp.Client.RequestResponse<"rhai/standardDefinitions">
        >("rhai/standardDefinitions", params);

        return res?.text;
      },
    })
  );

  /** Load open files again, the server might not have been available. */
  return () => {
    for (const { uri } of vscode.workspace.textDocuments) {
      if (uri.scheme === STANDARD_SCHEME) {
        changed.fire(uri);
      }
    }
  };
}
