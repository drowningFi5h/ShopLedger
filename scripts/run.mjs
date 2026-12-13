import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const local = path.resolve(root, "../../work/toolchain");
const env = { ...process.env };
if (existsSync(path.join(local, "cargo/bin/cargo.exe"))) {
  env.CARGO_HOME = path.join(local, "cargo");
  env.RUSTUP_HOME = path.join(local, "rustup");
  env.PATH = path.join(local, "cargo/bin") + path.delimiter + env.PATH;
}
const cargo = process.platform === "win32" ? "cargo.exe" : "cargo";
const [mode, ...args] = process.argv.slice(2);
const children = [];
function start(command, argv) {
  const child = spawn(command, argv, {
    cwd: root,
    env,
    stdio: "inherit",
    windowsHide: true,
  });
  children.push(child);
  child.on("error", (error) => {
    console.error(error.message);
    process.exitCode = 1;
  });
  return child;
}
function cleanup() {
  for (const child of children) child.kill();
}
process.on("SIGINT", () => {
  cleanup();
  process.exit();
});
process.on("SIGTERM", () => {
  cleanup();
  process.exit();
});
if (mode === "cargo") {
  const result = spawnSync(cargo, args, {
    cwd: root,
    env,
    stdio: "inherit",
    windowsHide: true,
  });
  if (result.error)
    console.error(
      "Install Rust with rustup, then retry.",
      result.error.message,
    );
  process.exit(result.status ?? 1);
} else if (mode === "desktop") {
  start(process.execPath, [
    path.join(root, "node_modules/@tauri-apps/cli/tauri.js"),
    ...args,
  ]).on("exit", (code) => process.exit(code ?? 1));
} else if (mode === "dev") {
  env.SHOPLEDGER_DATA ??= path.resolve(root, "../../work/runtime");
  mkdirSync(env.SHOPLEDGER_DATA, { recursive: true });
  start(cargo, ["run", "-p", "shopledger-dev"]).on("exit", (code) => {
    if (code) {
      cleanup();
      process.exit(code);
    }
  });
  start(process.execPath, [
    path.join(root, "node_modules/vite/bin/vite.js"),
    "--host",
    "127.0.0.1",
  ]).on("exit", (code) => {
    cleanup();
    process.exit(code ?? 0);
  });
} else {
  console.error("Use dev, cargo <args>, or desktop <args>");
  process.exit(1);
}
