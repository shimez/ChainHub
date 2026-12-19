"use strict";

let bootstrap="en";
(async () => {
  const fragment = location.hash.slice(1);
  history.replaceState(null, "", "/");
  try {
    const tag=navigator.languages?.length?navigator.languages[0]:navigator.language;
    if(new Intl.Locale(tag).language==="ja") bootstrap="ja";
  } catch { /* Invalid or inaccessible locale: keep English. */ }
  document.documentElement.lang=bootstrap;
  document.title=entryLabels[bootstrap].title;
  document.querySelector("[role=status]").textContent=entryLabels[bootstrap].connecting;
  const token = fragment || sessionStorage.getItem("chainhub-session");
  if (!token) throw new Error("No session");
  const response = await fetch("/session", {
    method: "POST",
    headers: { Authorization: `Bearer ${token}` },
    redirect: "error",
    credentials: "omit"
  });
  if (!response.ok) throw new Error("Session unavailable");
  sessionStorage.setItem("chainhub-session", token);

  const page = new DOMParser().parseFromString(await response.text(), "text/html");
  const initial=fetch("/api/ui/language",{
    headers:{Authorization:`Bearer ${token}`},credentials:"omit",redirect:"error",
    cache:"no-store",signal:AbortSignal.timeout(1000)
  });
  initial.catch(()=>{}); // The module may finish loading after the preference timeout.
  const language=await import("/language.js");
  await language.initialize(initial);
  page.body.hidden=true;
  document.body.replaceWith(page.body);
  await import("/app.js");
  document.body.hidden=false;
})().catch(failed);

function failed() {
  const message = document.createElement("p");
  message.className = "empty";
  message.textContent = entryLabels[bootstrap].connectionFailed;
  document.body.hidden=false;
  document.body.replaceChildren(message);
}
