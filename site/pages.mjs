import { readFile, writeFile, mkdir } from "node:fs/promises";
import { head, languageLink } from "./language.mjs";
const home = "https://trayserve.gvaste.dev";
const html = await readFile("index.html", "utf8");
const spanish = JSON.parse(await readFile("es.json", "utf8"));

function translate(value) {
  const text = value.trim();
  if (!text || !/[a-z]/i.test(text) || /^(?:[0-9.]+ [KM]B|Vite,|npm |npx |"dev"|\.ico|\.png|\{|\$|[A-Z]+ \/|GET )/.test(text)) return value;
  if (!spanish[text]) throw new Error("Missing Spanish text: " + text);
  return value.replace(text, () => spanish[text]);
}
await mkdir("../docs/es", { recursive: true });
for (const lang of ["en", "es"]) {
  const es = lang === "es";
  let result = html;
  if (es) {
    result = result.replace(/>([^<>]+)</g, (_, text) => ">" + translate(text) + "<")
      .replace(/(aria-label|title|alt)="([^"]+)"/g, (_, attr, text) => attr + '="' + translate(text) + '"')
      .replace('<html lang="en"', '<html lang="es"')
      .replace(/((?:href|src)=")(site\/|llms.txt|states.svg)/g, "$1../$2")
      .replaceAll(home + '/"', home + '/es/"')
      .replace('https://gvaste.dev/"', 'https://gvaste.dev/es/"')
      .replaceAll(home + '/site/og.png', home + '/es/og.png')
      .replace("en_US", "es_AR")
      .replaceAll("trayserve: a tray icon for your local server", spanish["trayserve: a tray icon for your local server"])
      .replace(/name="description" content="[^"]+"/, 'name="description" content="Agregá trayserve a tu proyecto para ver el estado del servidor local junto al reloj. Abrilo con un clic o usá el clic derecho para iniciarlo o detenerlo. Para Windows, con macOS y Linux en prueba."')
      .replace(/property="og:description" content="[^"]+"/, 'property="og:description" content="Un ícono por proyecto. Pasá el mouse para ver el estado, hacé clic para abrir la app o clic derecho para iniciar o detener el servidor. En Windows ocupa 390 KB y no requiere instalar nada más."')
      .replace(/property="og:image:alt" content="[^"]+"/, 'property="og:image:alt" content="Cuatro íconos en la barra de tareas, uno por servidor. El de shop muestra una alerta por dos tareas en espera."');
  }
  result = result.replace("</head>", head(lang,home) + "</head>")
    .replace('<!-- language -->', () => languageLink(lang));
  await writeFile(es ? "../docs/es/index.html" : "../docs/index.html", result);
}
