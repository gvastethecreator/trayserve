// Language detection runs before the first paint. Keep explicit Spanish URLs stable.
// The end of the page shows the other language the way the Windows taskbar does. footer.js remembers the choice.
export function languageLink(lang) {
  const [code, short, label, href] = lang === 'es' ? ['en', 'ENG', 'View in English', '/'] : ['es', 'ESP', 'Ver en español', '/es/'];
  return `<a class="ts-lang" href="${href}" lang="${code}" hreflang="${code}" aria-label="${label}">${short}</a>`;
}
export function head(lang, home, path = '/', base = '/') {
  const en = home + path;
  const es = home + '/es' + path;
  return `<link rel="alternate" hreflang="en" href="${en}">
<link rel="alternate" hreflang="es" href="${es}">
<link rel="alternate" hreflang="x-default" href="${en}">
${lang === 'en' ? `<script>
{
  let choice;
  try { choice = localStorage.getItem('site.language'); } catch {}
  const preferred = navigator.languages.find(tag => /^(en|es)(-|$)/i.test(tag));
  const robot = navigator.webdriver || /bot|crawler|spider|slurp|facebookexternalhit|preview|lighthouse|headless|whatsapp/i.test(navigator.userAgent);
  if (!robot && (choice === 'es' || (!choice && /^es/i.test(preferred || '')))) {
    document.documentElement.style.visibility = 'hidden';
    location.replace('${base}es${path}' + location.search + location.hash);
  }
}
</script>` : ''}`;
}
