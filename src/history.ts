import { invoke } from "@tauri-apps/api/core";
import { locale, t } from "./i18n";

interface HistoryEvent {
  kind: "mail" | "error" | "restored" | "update";
  /** Unix seconds: when it happened, and when it last did. */
  at: number;
  last: number;
  count: number;
  text: string;
  from: string;
  account: string;
  mail: string | null;
}

const FILTERS = ["all", "mail", "app"] as const;
type Filter = (typeof FILTERS)[number];

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
let filter: Filter = "all";
let events: HistoryEvent[] = [];

/** Text always goes in as text: subjects and senders are written by strangers. */
function element(tag: string, className: string, text = "") {
  const el = document.createElement(tag);
  el.className = className;
  el.textContent = text;
  return el;
}

const clock = (seconds: number) =>
  new Date(seconds * 1000).toLocaleTimeString(locale(), { hour: "2-digit", minute: "2-digit" });

/** When an event ended, with its day when that is not the one it started on. */
function endOf({ at, last }: HistoryEvent) {
  const [from, to] = [at, last].map((s) => new Date(s * 1000));
  if (from.toDateString() === to.toDateString()) return clock(last);
  return to.toLocaleString(locale(), { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
}

/** "Today", "Yesterday", then the date. */
function dayName(date: Date) {
  const midnight = new Date();
  midnight.setHours(0, 0, 0, 0);
  if (date >= midnight) return t("history.today");
  midnight.setDate(midnight.getDate() - 1);
  if (date >= midnight) return t("history.yesterday");
  return date.toLocaleDateString(locale(), { weekday: "long", day: "numeric", month: "long" });
}

function describe(event: HistoryEvent): [title: string, detail: string] {
  switch (event.kind) {
    case "mail":
      return [event.text, [event.from, event.account].filter(Boolean).join(" · ")];
    case "error":
      return [
        t("history.error"),
        event.count > 1
          ? `${event.text} ${t("history.attempts", { n: String(event.count) })}`
          : event.text,
      ];
    case "restored":
      return [t("history.restored"), ""];
    case "update":
      return [t("history.update"), t("history.version", { version: event.text })];
  }
}

function renderEvent(event: HistoryEvent) {
  const [title, detail] = describe(event);
  const [start, end] = [clock(event.at), endOf(event)];
  const row = element("li", `event ${event.kind}`);
  const body = element(event.mail ? "button" : "div", "event-body");
  body.append(element("span", "event-title", title));
  if (detail) body.append(element("span", "event-detail", detail));
  // An outage has a start and an end.
  if (event.last - event.at >= 60) body.append(element("span", "event-detail", `${start} – ${end}`));
  if (event.mail) {
    (body as HTMLButtonElement).type = "button";
    body.addEventListener("click", () => invoke("open_history_mail", { id: event.mail }));
  }
  row.append(element("time", "event-time", start), element("span", "event-dot"), body);
  return row;
}

function render() {
  for (const name of FILTERS) {
    $(`history-${name}`).setAttribute("aria-pressed", String(name === filter));
  }
  const shown = events.filter((e) => filter === "all" || (e.kind === "mail") === (filter === "mail"));
  const list = $("history-list");
  list.replaceChildren();
  let day = "";
  for (const event of shown) {
    const name = dayName(new Date(event.at * 1000));
    if (name !== day) {
      day = name;
      list.append(element("h2", "day", name), element("ol", "events"));
    }
    list.lastElementChild?.append(renderEvent(event));
  }
  $("history-empty").hidden = shown.length > 0;
  $("history-clear").hidden = events.length === 0;
}

export async function loadHistory() {
  events = await invoke<HistoryEvent[]>("get_history");
  render();
}

export function setUpHistory() {
  for (const name of FILTERS) {
    $(`history-${name}`).addEventListener("click", () => {
      filter = name;
      render();
    });
  }
  $("history-clear").addEventListener("click", async () => {
    await invoke("clear_history");
    await loadHistory();
  });
  $("history-close").addEventListener("click", () => invoke("close_dialog"));
}
