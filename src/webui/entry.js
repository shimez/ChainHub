"use strict";

(async () => {
  const fragment = location.hash.slice(1);
  history.replaceState(null, "", "/");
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
  document.title = page.title;
  document.body.replaceWith(page.body);
  await import("/app.js");
})().catch(failed);

function failed() {
  const message = document.createElement("p");
  message.className = "empty";
  message.textContent = "接続できません。タスクトレイの「Open WebUI」から開き直してください。";
  document.body.replaceChildren(message);
}
