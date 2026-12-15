#!/usr/bin/env node
import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  readFileSync,
  renameSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { dirname, join, posix, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const { version } = JSON.parse(readFileSync(join(root, "package.json"), "utf8"));

const HELP = `trayserve ${version}: a Windows tray icon for your project's local server

  trayserve init <url> [icon]            create tray/tray.toml with an .ico or .png of the project
  trayserve [tray.toml]                  show the icon (default: tray/tray.toml)
  trayserve --autostart on|off [file]    show it, or stop showing it, when Windows starts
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

/**
 * The exe always runs from one shared copy per version. Windows locks a running exe, so running it
 * inside node_modules would break the next install and leave the start-with-Windows entry dangling.
 */
function program() {
  const packed = join(root, "dist", "trayserve.exe");
  const dir = join(process.env.LOCALAPPDATA, "trayserve", version);
  const exe = join(dir, "trayserve.exe");
  const good = () => existsSync(exe) && sha256(exe) === sha256(packed);
  if (good()) return exe;
  mkdirSync(dir, { recursive: true });
  const temp = join(dir, `${process.pid}.tmp`);
  copyFileSync(packed, temp);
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
function check(exe, file) {
  const r = spawnSync(exe, ["--check", file], { encoding: "utf8", windowsHide: true });
  if (r.error) fail(r.error.message);
  return { code: r.status, why: r.stderr.trim() };
}

/** A wide logo is unreadable at 16 pixels. The size of a PNG is at a fixed place in its header. */
function wide(file) {
  const head = readFileSync(file).subarray(0, 24);
  return (
    head.toString("latin1", 12, 16) === "IHDR" && head.readInt32BE(16) !== head.readInt32BE(20)
  );
}

/** The project's own dev command, so that the menu gets Start, Restart and Stop. */
function devCommand() {
  if (!existsSync("package.json")) return;
  const { scripts = {} } = JSON.parse(readFileSync("package.json", "utf8"));
  const script = ["dev", "start"].find((name) => scripts[name]);
  if (!script) return;
  const locks = {
    "bun.lock": "bun",
    "bun.lockb": "bun",
    "pnpm-lock.yaml": "pnpm",
    "yarn.lock": "yarn",
  };
  const lock = Object.keys(locks).find((file) => existsSync(file));
  return [locks[lock] ?? "npm", "run", script];
}

function init(url, chosen) {
  if (!url) fail("init needs the address of your server, for example http://localhost:3000");
  if (!/^http:\/\/(127\.0\.0\.1|localhost)(:\d+)?(\/[^\s"'\\]*)?$/i.test(url))
    fail(`${url} is not an http://localhost or http://127.0.0.1 address`);
  const config = resolve("tray", "tray.toml");
  if (existsSync(config)) fail("tray/tray.toml already exists, nothing was changed");

  const exe = program();
  const readable = (file) => existsSync(file) && check(exe, resolve(file)).code === 0;
  if (chosen && !readable(chosen)) fail(`${chosen} is not an .ico or .png that Windows can read`);
  let icon = chosen ?? ICONS.find((file) => readable(file) && !wide(file));
  mkdirSync("tray", { recursive: true });
  if (!icon) {
    icon = "tray/icon.ico";
    if (existsSync(icon)) fail("Windows cannot read tray/icon.ico, nothing was changed");
    copyFileSync(join(root, "template", "icon.ico"), icon);
    say("found no .ico or .png icon, created a neutral tray/icon.ico: replace it with yours");
  }
  const path = relative("tray", icon).replaceAll("\\", "/");
  const start = devCommand();
  const lines = [`url   = "${url}"`, `icon  = "${path}"`];
  if (start) lines.push(`start = ${JSON.stringify(start).replaceAll(",", ", ")}`);
  writeFileSync(config, `${lines.join("\n")}\n`, { flag: "wx" });
  say(`created tray/tray.toml with the icon ${icon}`);
  if (start) say(`Start in its menu will run: ${start.join(" ")}`);
  say("run trayserve to show it");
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
  if (r.status !== 0) fail("the start-with-Windows entry could not be changed");
  say(`start with Windows is ${mode}`);
}

function show(arg) {
  const file = config(arg);
  const exe = program();
  const { code, why } = check(exe, file);
  if (code === 1) fail(why);
  if (code === 2) return say(why);
  // Its own folder as working directory: otherwise the icon would keep the project folder locked.
  spawn(exe, [file], { cwd: dirname(exe), detached: true, stdio: "ignore" }).unref();
  say("icon shown next to the clock (Windows 11 hides new icons behind the ^ arrow)");
}

const [first, ...rest] = process.argv.slice(2);
if (first === "--help" || first === "-h") process.stdout.write(HELP);
else if (first === "--version" || first === "-v") console.log(version);
else if (process.platform !== "win32") say("the tray icon is only for Windows, nothing to do here");
else if (first === "init") init(...rest);
else if (first === "--autostart") autostart(...rest);
else if (first?.startsWith("-")) fail(`unknown option ${first}\n\n${HELP}`);
else show(first);
