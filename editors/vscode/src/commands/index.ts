import * as vscode from "vscode";
import type { LanguageClient } from "vscode-languageclient/node";
import type { Lsp } from "@rhaiscript/core";

export function registerCommands(
  context: vscode.ExtensionContext,
  getClient: () => LanguageClient | undefined
) {
  context.subscriptions.push(
    vscode.commands.registerCommand("rhai.showHirDump", async () => {
      const uri = vscode.window.activeTextEditor?.document.uri;

      if (!uri) {
        return;
      }

      const params: Lsp.Client.RequestParams<"rhai/hirDump"> = {
        workspaceUri: vscode.workspace.getWorkspaceFolder(uri)?.uri.toString(),
      };

      const res = await getClient()?.sendRequest<
        Lsp.Client.RequestResponse<"rhai/hirDump">
      >("rhai/hirDump", params);

      if (res) {
        const doc = await vscode.workspace.openTextDocument({
          content: res.hir,
        });
        vscode.window.showTextDocument(doc);
      }
    })
  );
}
