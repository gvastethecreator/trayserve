#!/usr/bin/env node
import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  chmodSync,
  closeSync,
  copyFileSync,
  existsSync,
  mkdirSync,
  openSync,
  readFileSync,
  readSync,
  renameSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { homedir } from "node:os";
import { dirname, join, posix, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const { version } = JSON.parse(readFileSync(join(root, "package.json"), "utf8"));

const HELP = `trayserve ${version}: a tray icon for your project's local server

  trayserve init <url> [icon]            create tray/tray.toml with an .ico or .png of the project
  trayserve [tray.toml]                  show the icon (default: tray/tray.toml)
  trayserve --autostart on|off [file]    show it, or stop showing it, when you sign in
  trayserve --projects [port]            list local project ports or check a reservation
                                         (projects.txt, one absolute config path per line)
  Ports: use digits from 1 to 65535. Change port checks stopped projects on the list.
  The menu shows the listener and PID. --check warns if --port differs from the URL.
  trayserve --check [tray.toml]          check it without showing anything. Exit code 0: fine,
                                         1: not (says why), 2: its icon is already running
`;

// Where projects usually keep an icon, best name first.
const ICONS = [
  "favicon.ico",
  "icon.ico",
  "favicon-32x32.png",
  "favicon.png",
  "icon.png",
  "apple-touch-icon.png",
  "apple-icon.png",
  "logo.png",
].flatMap((name) =>
  ["tray", "public", "static", "app", "src/app", "assets", "src/assets", "."].map((dir) =>
    posix.join(dir, name),
  ),
);

const say = (text) => console.log(`trayserve: ${text}`);

function fail(text) {
  console.error(`trayserve: ${text}`);
  process.exit(1);
}

const sha256 = (file) => createHash("sha256").update(readFileSync(file)).digest("hex");

// The program of each system in dist/. Windows on ARM runs the x64 exe.
const BUILDS = {
  "win32-x64": "trayserve.exe",
  "win32-arm64": "trayserve.exe",
  "darwin-arm64": "trayserve-darwin-arm64",
  "darwin-x64": "trayserve-darwin-x64",
  "linux-x64": "trayserve-linux-x64",
};

/** Where trayserve keeps its shared copy: the same folder the program uses for its records. */
function dataDir() {
  if (process.platform === "win32") return join(process.env.LOCALAPPDATA, "trayserve");
  if (process.platform === "darwin")
    return join(homedir(), "Library", "Application Support", "trayserve");
  const xdg = process.env.XDG_DATA_HOME;
  return join(xdg?.startsWith("/") ? xdg : join(homedir(), ".local", "share"), "trayserve");
}

/**
 * The program always runs from one shared copy per version. Windows locks a running exe, so running
 * it inside node_modules would break the next install, and a start-at-login entry pointing there
 * would break when node_modules is deleted.
 */
function program() {
  const build = BUILDS[`${process.platform}-${process.arch}`];
  if (!build) fail(`there is no build for ${process.platform} ${process.arch} yet`);
  const packed = join(root, "dist", build);
  if (!existsSync(packed)) fail(`this package has no ${build}`);
  const dir = join(dataDir(), version);
  const exe = join(dir, process.platform === "win32" ? "trayserve.exe" : "trayserve");
  const good = () => existsSync(exe) && sha256(exe) === sha256(packed);
  if (good()) return exe;
  mkdirSync(dir, { recursive: true });
  const temp = join(dir, `${process.pid}.tmp`);
  copyFileSync(packed, temp);
  // npm does not keep the executable bit of files that are not the package's own bin.
  if (process.platform !== "win32") chmodSync(temp, 0o755);
  try {
    renameSync(temp, exe);
  } catch {
    rmSync(temp, { force: true });
  }
  // Another project may have put the same file there in between: what counts is what is there now.
  if (!good()) fail(`${exe} is in use and differs from this package. Quit its icon and try again.`);
  return exe;
}

/** Runs the exe without showing an icon. Exit code 0: fine, 1: not, 2: that icon already runs. */
function check(exe, file, ...options) {
  const r = spawnSync(exe, ["--check", file, ...options], { encoding: "utf8", windowsHide: true });
  if (r.error) fail(r.error.message);
  const why = (r.stderr ?? "").trim();
  if (![0, 1, 2].includes(r.status))
    fail(why || `the program could not check ${file} (exit ${r.status ?? r.signal})`);
  if (r.status === 0 && why) console.error(why);
  return { code: r.status, why };
}

/** A wide logo is unreadable at 16 pixels. The size of a PNG is at a fixed place in its header. */
function wide(file) {
  const head = Buffer.alloc(24);
  const fd = openSync(file, "r");
  try {
    if (readSync(fd, head, 0, 24, 0) < 24) return false;
  } finally {
    closeSync(fd);
  }
  return (
    head.toString("latin1", 12, 16) === "IHDR" && head.readInt32BE(16) !== head.readInt32BE(20)
  );
}

/** The project's own dev command, so that the menu gets Start, Restart and Stop. */
function devCommand(port) {
  if (!existsSync("package.json")) return;
  let pkg;
  try {
    pkg = JSON.parse(readFileSync("package.json", "utf8").replace(/^\uFEFF/, ""));
  } catch (e) {
    fail(`package.json is not valid JSON (${e.message}), nothing was changed`);
  }
  const { scripts = {} } = pkg ?? {};
  const script = ["dev", "start"].find((name) => scripts[name]);
  if (!script) return;
  const locks = {
    "bun.lock": "bun",
    "bun.lockb": "bun",
    "pnpm-lock.yaml": "pnpm",
    "yarn.lock": "yarn",
  };
  const lock = Object.keys(locks).find((file) => existsSync(file));
  const manager = locks[lock] ?? "npm";
  const command = [manager, "run", script];
  // Only forward the port to a recognizable Vite server. A wrapper may use its own flags.
  const dev = scripts[script].trim();
  if (/^(?:vite(?:\s+(?:dev|serve))?(?=$|\s+-)|vp\s+dev\b)/.test(dev) && !/[&|;<>\r\n]/.test(dev)) {
    if (manager === "npm") command.push("--");
    command.push("--port", String(port));
    if (!/\s--strictPort\b/.test(dev)) command.push("--strictPort");
  }
  return command;
}

function projects(exe, port) {
  const args = port === undefined ? ["--projects"] : ["--projects", String(port)];
  // Keep the readable rows even when the list is incomplete and the command exits 1.
  const r = spawnSync(exe, args, {
    encoding: "utf8", windowsHide: true, stdio: ["ignore", "inherit", "pipe"],
  });
  if (r.error) fail(r.error.message);
  if (r.status !== 0) fail(r.stderr.trim() || "could not check the project list");
}

function init(url, chosen) {
  if (!url) fail("init needs the address of your server, for example http://localhost:3000");
  const port = /^http:\/\/(?:127\.0\.0\.1|localhost)(?::(\d{1,5}))?(?:[/?#][^\s"'\\]*)?$/i.exec(url);
  if (!port) fail(`${url} is not an http://localhost or http://127.0.0.1 address`);
  const number = Number(port[1] ?? 80);
  if (number < 1 || number > 65535) fail("use a port from 1 to 65535");
  const config = resolve("tray", "tray.toml");
  if (existsSync(config)) fail("tray/tray.toml already exists, nothing was changed");

  // Before anything is written: a broken package.json must leave the project as it was.
  const start = devCommand(number);
  const exe = program();
  projects(exe, number);
  let icon = chosen;
  if (chosen) {
    const { code, why } = existsSync(chosen) ? check(exe, resolve(chosen)) : {};
    if (code !== 0) fail(why || `${chosen} not found`);
  }
  // The first square icon that the program reads wins. Wide ones are named, not used.
  const skipped = [];
  for (const file of chosen ? [] : ICONS) {
    if (!existsSync(file) || !statSync(file).isFile()) continue;
    if (wide(file)) skipped.push(file);
    else if (check(exe, resolve(file)).code === 0) {
      icon = file;
      break;
    }
  }
  mkdirSync("tray", { recursive: true });
  if (!icon) {
    icon = "tray/icon.ico";
    if (existsSync(icon)) fail("trayserve cannot read tray/icon.ico, nothing was changed");
    copyFileSync(join(root, "template", "icon.ico"), icon);
    if (skipped.length) say(`skipped ${skipped.join(", ")}: not square, unreadable at 16 pixels`);
    say("created a neutral tray/icon.ico: replace it with a square .ico or .png of yours");
  }
  const path = relative("tray", icon).replaceAll("\\", "/");
  const lines = [`url   = "${url}"`, `icon  = "${path}"`];
  if (start) lines.push(`start = ${JSON.stringify(start).replaceAll(",", ", ")}`);
  writeFileSync(config, `${lines.join("\n")}\n`, { flag: "wx" });
  say(`created tray/tray.toml with the icon ${icon}`);
  if (start) say(`Start in its menu will run: ${start.join(" ")}`);
  say("run npx trayserve to show it");
}

const configPath = (arg) => resolve(arg ?? join("tray", "tray.toml"));

function config(arg) {
  const file = configPath(arg);
  if (!existsSync(file)) fail(`${file} not found. Create it with: trayserve init <url>`);
  return file;
}

function autostart(mode, arg) {
  if (mode !== "on" && mode !== "off") fail("use --autostart on or --autostart off");
  // Off also works when the file is gone or broken: the program finds the entry by its path.
  const file = mode === "on" ? config(arg) : configPath(arg);
  const exe = program();
  if (mode === "on") {
    const { code, why } = check(exe, file);
    if (code === 1) fail(why);
  }
  const r = spawnSync(exe, ["--autostart", mode, file]);
  if (r.status !== 0) fail("the start-at-login entry could not be changed");
  say(`showing the icon when you sign in is ${mode}`);
}

/** `--check`: for scripts and coding agents, which must not open an icon or a dialog. */
function checkOnly(arg) {
  const file = config(arg);
  const { code, why } = check(program(), file);
  if (code === 1) fail(why || "the program could not check the file");
  if (code === 2 || !why) say(why || `${relative(".", file)} is fine`);
  process.exit(code);
}

function showLinux(exe, file) {
  const child = spawn(exe, [file], {
    cwd: dirname(exe),
    detached: true,
    env: { ...process.env, TRAYSERVE_REPORT_STARTUP: "1" },
    stdio: ["ignore", "pipe", "pipe"],
  });
  const timeout = setTimeout(() => {
    child.kill();
    fail("timed out waiting for the system tray");
  }, 30_000);
  let stdout = "";
  let stderr = "";
  let started = false;
  child.stdout.setEncoding("utf8").on("data", (text) => {
    stdout += text;
    if (stdout !== "ready\n" && stdout !== "already running\n") return;
    started = true;
    clearTimeout(timeout);
    child.stdout.destroy();
    child.stderr.destroy();
    child.unref();
    say(stdout === "ready\n" ? "icon shown in the system tray" : "an icon is already running");
  });
  child.stderr.setEncoding("utf8").on("data", (text) => { stderr += text; });
  child.on("error", (e) => fail(e.message));
  child.on("close", (code, signal) => {
    if (started) return;
    clearTimeout(timeout);
    fail(stderr.trim().replace(/^trayserve: /, "") ||
      `could not start the tray icon (${signal ?? `exit code ${code}`})`);
  });
}

function show(arg) {
  const file = config(arg);
  const exe = program();
  const { code, why } = check(exe, file, "--for-tray");
  if (code === 1) fail(why);
  if (code === 2) return say(why);
  if (process.platform === "linux") return showLinux(exe, file);
  // Its own folder as working directory: otherwise the icon would keep the project folder locked.
  spawn(exe, [file], { cwd: dirname(exe), detached: true, stdio: "ignore" }).unref();
  const where = {
    win32: "next to the clock (Windows 11 hides new icons behind the ^ arrow)",
    darwin: "in the menu bar",
  };
  say(`icon shown ${where[process.platform]}`);
}

const [first, ...rest] = process.argv.slice(2);
if (first === "--help" || first === "-h") process.stdout.write(HELP);
else if (first === "--version" || first === "-v") console.log(version);
else if (first === "init") init(...rest);
else if (first === "--autostart") autostart(...rest);
else if (first === "--projects") projects(program(), rest[0]);
else if (first === "--check") checkOnly(rest[0]);
else if (first?.startsWith("-")) fail(`unknown option ${first}\n\n${HELP}`);
else show(first);
