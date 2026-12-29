import nodeFs from "node:fs";
import nodePath from "node:path";
import process from "node:process";
import type { Environment } from "@rhaiscript/core";
import glob from "fast-glob";

/**
 * Everything that the server needs from Node.js.
 *
 * The server expects `/` separators in all paths, even on Windows.
 */
export function createEnvironment(
  platform: string = process.platform,
  fs: typeof nodeFs = nodeFs
): Environment {
  const isWindows = platform === "win32";
  const path = isWindows ? nodePath.win32 : nodePath.posix;

  const toSlashes = (p: string) => (isWindows ? p.replaceAll("\\", "/") : p);

  return {
    cwd: () => toSlashes(process.cwd()),
    envVar: name => process.env[name],
    discoverRhaiConfig: from => {
      const config = path.join(from, "Rhai.toml");
      return fs.existsSync(config) ? toSlashes(config) : undefined;
    },
    glob: pattern =>
      glob
        .sync(pattern, {
          fs,
          dot: true,
          suppressErrors: true,
          followSymbolicLinks: false,
        })
        .map(toSlashes),
    isAbsolute: p => path.isAbsolute(p),
    readFile: p => fs.promises.readFile(p),
    writeFile: (p, data) => fs.promises.writeFile(p, data),
    stderr: process.stderr,
    stdErrAtty: () => process.stderr.isTTY ?? false,
    stdin: process.stdin,
    stdout: process.stdout,
    urlToFilePath: url => urlToFilePath(url, isWindows),
    isDir: p => fs.statSync(p, { throwIfNoEntry: false })?.isDirectory() ?? false,
    sleep: ms => new Promise(resolve => setTimeout(resolve, ms)),
  };
}

function urlToFilePath(url: string, isWindows: boolean): string | undefined {
  let parsed: URL;
  let pathname: string;

  try {
    parsed = new URL(url);
    pathname = decodeURIComponent(parsed.pathname);
  } catch {
    return undefined;
  }

  if (parsed.protocol !== "file:") {
    return undefined;
  }

  if (!isWindows) {
    return pathname;
  }

  if (parsed.host !== "") {
    return `//${parsed.host}${pathname}`;
  }

  // /C:/foo
  return /^\/[a-z]:/i.test(pathname) ? pathname.slice(1) : pathname;
}
