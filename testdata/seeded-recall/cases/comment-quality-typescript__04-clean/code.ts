// `== null` deliberately covers both null and undefined.
export function isBlank(value: string | null | undefined): boolean {
  return value == null || value.trim() === "";
}
