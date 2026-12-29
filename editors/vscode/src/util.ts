import * as vscode from "vscode";

let output: vscode.OutputChannel | undefined;

export function getOutput(): vscode.OutputChannel {
  output ??= vscode.window.createOutputChannel("Rhai");
  return output;
}
