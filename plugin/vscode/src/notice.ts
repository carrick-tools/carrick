// What the status bar says about the last check of a file (carrick#5247). No
// `vscode` import: the extension and its test both read this module.

/** What the server sends per file. Every field after `line` is an optional addition; an older server sends none. */
export type FileNotice = {
  file: string;
  state: string;
  line: string;
  breaks?: number;
  checked?: number;
  total?: number;
  routes?: Array<{ label: string; checked: boolean; why?: string; broken?: boolean }>;
};

/** Most files whose notice is kept. */
export const MAX_NOTICE_FILES = 64;

const slashed = (file: string): string => file.split("\\").join("/");

/** Keeps the last notice per file, the newest last; the oldest goes past the cap. */
export function remember(notices: Map<string, FileNotice>, notice: FileNotice): void {
  const key = slashed(notice.file);
  notices.delete(key);
  notices.set(key, notice);
  while (notices.size > MAX_NOTICE_FILES) notices.delete(notices.keys().next().value as string);
}

/** Forgets one file's notice (the server took it back). */
export function forget(notices: Map<string, FileNotice>, file: string): void {
  notices.delete(slashed(file));
}

/** The notice for the file at `relative` (its path under the workspace folder), if the server has spoken about it. */
export function noticeFor(notices: ReadonlyMap<string, FileNotice>, relative: string): FileNotice | undefined {
  const wanted = slashed(relative);
  const exact = notices.get(wanted);
  if (exact) return exact;
  // The server's root can sit above the workspace folder: its path then ends with the folder-relative one.
  for (const [key, notice] of notices) if (key.endsWith(`/${wanted}`) || wanted.endsWith(`/${key}`)) return notice;
  return undefined;
}

/**
 * The icons and numbers after the base text. A notice without `breaks` is
 * from an older server and adds nothing, as before.
 */
export function suffixOf(notice: FileNotice | undefined): string {
  if (!notice || notice.breaks === undefined) return "";
  if (notice.breaks > 0) return ` $(error) ${notice.breaks}`;
  if (notice.state === "cold") return " $(sync~spin)";
  if (notice.state !== "ready" && notice.state !== "none") return " $(warning)";
  const { checked, total } = notice;
  if (!total || checked === undefined) return "";
  return checked < total ? ` $(circle-slash) ${checked}/${total}` : ` $(check) ${total}/${total}`;
}

/** The quick pick's rows: one per route (a broken one first, marked), or the sentence alone when there are none. */
export function routeRows(
  notice: FileNotice | undefined,
  sentence: string,
): Array<{ label: string; description?: string; detail?: string }> {
  const routes = notice?.routes ?? [];
  if (routes.length === 0) return [{ label: sentence }];
  // Routes with the same label, mark and reason are one row with a count (a number only: no new words).
  const seen = new Map<string, { label: string; detail?: string; count: number }>();
  for (const route of routes) {
    const mark = route.broken ? "$(error)" : route.checked ? "$(check)" : "$(circle-slash)";
    const key = `${mark}\0${route.label}\0${route.why ?? ""}`;
    const row = seen.get(key);
    if (row) row.count += 1;
    else seen.set(key, { label: `${mark} ${route.label}`, ...(route.why ? { detail: route.why } : {}), count: 1 });
  }
  return [...seen.values()].map(({ count, label, detail }) => ({ label, ...(count > 1 ? { description: `×${count}` } : {}), ...(detail ? { detail } : {}) }));
}
