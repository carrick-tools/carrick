export type Clean = (file: string) => string;

// A parameter of another file, called.
export function ownerOf(file: string, clean: Clean): string {
  return clean(file);
}
