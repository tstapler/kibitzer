export function registerAccount(username: string, email: string, displayName: string, locale: string, plan: string, referrer: string): string {
  return `${username}|${email}|${displayName}|${locale}|${plan}|${referrer}`;
}
