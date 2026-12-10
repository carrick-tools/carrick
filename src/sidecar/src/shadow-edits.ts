/**
 * The edit map a shadow writes beside itself (`edits.json`): for each vendored
 * file under `v/`, the specifier and reference edits that made its copy differ
 * from the program's text, in the tree text's UTF-16 offsets. A reader that
 * holds a position in the tree's text finds the same position in the shadow's
 * copy through it (`mapSpanToShadow`), exactly, with no line diff.
 */

/** One replacement: `[orig_start, orig_end)` of the tree's text became `new_text`. */
export interface ShadowEdit {
  orig_start: number;
  orig_end: number;
  new_text: string;
}

/** Shadow-relative path of every vendored file (`v/<absolute path>`) to its edits, ascending and non-overlapping; empty when it has none. */
export type ShadowEdits = Record<string, ShadowEdit[]>;

/** The file in the shadow's root. */
export const EDITS_FILE = 'edits.json';

/**
 * The shadow's span for the tree's span `[start, end)` of the vendored file at
 * `key` (`v/<absolute path>`), or `span_unmapped` when the file has no entry
 * (it is not in the shadow) or the span overlaps an edit.
 */
export function mapFileSpan(
  edits: ShadowEdits,
  key: string,
  start: number,
  end: number
): { start: number; end: number } | 'span_unmapped' {
  const list = edits[key];
  return list === undefined ? 'span_unmapped' : mapSpanToShadow(list, start, end);
}

/**
 * The shadow's span for the tree's span `[start, end)` of a file with `edits`,
 * or `span_unmapped` when the span overlaps an edit (its text is not the
 * tree's any more).
 */
export function mapSpanToShadow(
  edits: readonly ShadowEdit[],
  start: number,
  end: number
): { start: number; end: number } | 'span_unmapped' {
  let delta = 0;
  for (const edit of edits) {
    if (edit.orig_end <= start) delta += edit.new_text.length - (edit.orig_end - edit.orig_start);
    else if (edit.orig_start < end) return 'span_unmapped';
  }
  return { start: start + delta, end: end + delta };
}

/**
 * A node's span across the shadow's edits, either way (`to` the shadow, or
 * back `from` it): a node may hold an edit whole (a method whose `import("...")`
 * type was pinned), so only an end that falls inside an edited range cannot
 * be placed (`span_unmapped`).
 */
export function mapNodeSpan(
  edits: readonly ShadowEdit[],
  start: number,
  end: number,
  direction: 'to' | 'from'
): { start: number; end: number } | 'span_unmapped' {
  const place = (pos: number): number | undefined => {
    let delta = 0;
    for (const edit of edits) {
      const editStart = direction === 'to' ? edit.orig_start : edit.orig_start + delta;
      const editEnd = direction === 'to' ? edit.orig_end : editStart + edit.new_text.length;
      if (editEnd <= pos) delta += edit.new_text.length - (edit.orig_end - edit.orig_start);
      else if (editStart < pos) return undefined;
      else break;
    }
    return direction === 'to' ? pos + delta : pos - delta;
  };
  const [s, e] = [place(start), place(end)];
  return s === undefined || e === undefined ? 'span_unmapped' : { start: s, end: e };
}
