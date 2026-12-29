import * as rhai from "../pkg/rhai_wasm";
import { convertEnv, Environment } from "@rhaiscript/core";

export interface RpcMessage {
  jsonrpc: "2.0";
  method?: string;
  id?: string | number;
  params?: any;
  result?: any;
  error?: any;
}

export interface LspInterface {
  /**
   * Handler for RPC messages set from the LSP server.
   */
  onMessage: (message: RpcMessage) => void;
}

export class RhaiLsp {
  private constructor(private lspInner: rhai.RhaiWasmLsp) {}

  public static async initialize(
    env: Environment,
    lspInterface: LspInterface
  ): Promise<RhaiLsp> {
    rhai.initialize();

    return new RhaiLsp(
      rhai.create_lsp(convertEnv(env), {
        js_on_message: lspInterface.onMessage,
      })
    );
  }

  public send(message: RpcMessage) {
    this.lspInner.send(message);
  }

  public dispose() {
    this.lspInner.free();
  }
}
