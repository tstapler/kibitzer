// This function is called isBlank and it accepts a single parameter named value which can be a
// string, null or undefined. The function checks whether value is null or undefined using the
// loose equality operator, and if so it returns true. If value is actually a string then it
// trims the whitespace from both ends and compares the result with the empty string, returning
// true when they match and false in every other case, which tells the caller if it is blank.
export function isBlank(value: string | null | undefined): boolean {
  return value == null || value.trim() === "";
}
