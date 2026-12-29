import * as vscode from "vscode";
import type { LanguageClient } from "vscode-languageclient/node";
import type { Lsp } from "@rhaiscript/core";

/** The definitions of the standard library are a part of the server. */
export const STANDARD_SCHEME = "rhai-standard";

export function registerStandardLibrary(
  context: vscode.ExtensionContext,
  getClient: () => LanguageClient | undefined
) {
  context.subscriptions.push(
    vscode.workspace.registerTextDocumentContentProvider(STANDARD_SCHEME, {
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
}
